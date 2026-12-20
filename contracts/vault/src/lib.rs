//! Postern vault: a guarded position manager for Stellar DeFi.
//!
//! Depositors put one underlying asset into the vault and receive shares. The
//! vault supplies that asset through a fixed set of protocol adapters. Anyone
//! can call `poke`: the vault reads every adapter's on-chain danger signals,
//! and when a rule has held for `hold_ledgers` it leaves the protocol, in full
//! or in stages, records an exit receipt and pays the caller a capped bounty.
//! The bounty is held until the rule has lasted another `hold_ledgers`.
//! `reopen` is permissionless once every rule has stayed false for
//! `reopen_ledgers`.
//!
//! There is no admin. The tier rules, the adapter set, the position limits and
//! the depositor allowlist are fixed in the constructor. A change means a new
//! instance.
#![no_std]
#![allow(
    clippy::inconsistent_digit_grouping,
    clippy::zero_prefixed_literal,
    clippy::too_many_arguments
)]

mod storage;
mod types;

#[cfg(test)]
mod test;

use postern_shared::{math, AdapterClient, ExitOut, Signal, SEV_FIRM, SEV_FULL, SEV_SLOW};
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contract, contractevent, contractimpl, panic_with_error, token, Address, Env, IntoVal, Map, Symbol, Vec,
};
use storage as st;
pub use types::*;

/// Shares locked forever on the first deposit (inflation attack guard).
pub const MIN_LOCKED_SHARES: i128 = 1_000;
/// Fixed point scale for share prices and basket indexes.
pub const SCALE: i128 = 1_000_000_000_000;
pub const MAX_ADAPTERS: u32 = 6;

#[contractevent(topics = ["postern", "exit"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExitEvent {
    #[topic]
    pub adapter: Address,
    pub receipt: u32,
    pub severity: u32,
    pub position_out: i128,
    pub bounty: i128,
}

#[contractevent(topics = ["postern", "reopen"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReopenEvent {
    #[topic]
    pub adapter: Address,
    pub ledger: u32,
}

/// A held exit bounty was settled: paid to the caller, or returned to the
/// depositors because the rule no longer held.
#[contractevent(topics = ["postern", "bounty"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BountyEvent {
    #[topic]
    pub receipt: u32,
    pub caller: Address,
    pub paid: bool,
}

#[contractevent(topics = ["postern", "deposit"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepositEvent {
    #[topic]
    pub from: Address,
    pub amount: i128,
    pub shares: i128,
}

#[contractevent(topics = ["postern", "withdraw"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WithdrawEvent {
    #[topic]
    pub owner: Address,
    pub amount: i128,
    pub shares: i128,
}

#[contract]
pub struct PosternVault;

#[contractimpl]
impl PosternVault {
    /// * `underlying` - the asset depositors bring (USDC, or an LP share token
    ///   for AMM instances).
    /// * `tier` - the fixed rule set.
    /// * `adapters` - adapter contracts, in deployment order. Each must name this
    ///   vault as its owner and `underlying` as its underlying.
    /// * `limits` - maximum position value per adapter, same order.
    /// * `maintainer` - receives the fee on yield, in shares.
    /// * `allowlist` - depositors allowed in; empty means anyone.
    pub fn __constructor(
        env: Env,
        underlying: Address,
        tier: Tier,
        adapters: Vec<Address>,
        limits: Vec<i128>,
        maintainer: Address,
        allowlist: Vec<Address>,
    ) {
        if adapters.is_empty()
            || adapters.len() > MAX_ADAPTERS
            || adapters.len() != limits.len()
            || tier.hold_ledgers == 0
            || tier.max_gap_ledgers < tier.hold_ledgers
            || tier.stage_bps == 0
            || tier.stage_bps > 10_000
            || tier.bounty_bps > 1_000
            || tier.bounty_cap < 0
            || tier.fee_bps > 3_000
            || tier.max_share_bps == 0
            || tier.max_share_bps > 10_000
        {
            panic_with_error!(&env, VaultError::BadConfig);
        }
        let me = env.current_contract_address();
        for (i, a) in adapters.iter().enumerate() {
            let c = AdapterClient::new(&env, &a);
            if c.owner() != me || c.underlying() != underlying {
                panic_with_error!(&env, VaultError::BadConfig);
            }
            if limits.get_unchecked(i as u32) <= 0 {
                panic_with_error!(&env, VaultError::BadConfig);
            }
            // No two adapters may be the same contract.
            for j in 0..(i as u32) {
                if adapters.get_unchecked(j) == a {
                    panic_with_error!(&env, VaultError::BadConfig);
                }
            }
            st::set_adapter_state(
                &env,
                i as u32,
                &AdapterState {
                    status: ST_OPEN,
                    first_seen: Map::new(&env),
                    last_obs: 0,
                    clear_since: env.ledger().sequence(),
                    last_stage: 0,
                    shared_hold: false,
                },
            );
        }
        st::set_config(&env, &underlying, &tier, &adapters, &limits, &maintainer);
        for a in allowlist.iter() {
            st::set_allowed(&env, &a);
        }
        st::set_allowlist_on(&env, !allowlist.is_empty());
        st::set_hwm(&env, SCALE);
    }

    // ---------------------------------------------------------------
    // Depositors
    // ---------------------------------------------------------------

    /// Deposit `amount` of underlying. Returns the shares minted. The amount
    /// goes to open adapters that pass their screen and fire no rule when
    /// read now, in this call; the rest waits in the vault.
    pub fn deposit(env: Env, from: Address, amount: i128) -> i128 {
        Self::take_deposit(&env, from, amount, true)
    }

    /// Deposit for callers that run inside another protocol's transaction,
    /// such as the DeFindex strategy, where reading every adapter's rules
    /// again would pass Soroban's per-transaction budget. Money goes only to
    /// adapters whose rules a poke read within `max_gap_ledgers` and found
    /// quiet; otherwise it waits in the vault until `deploy_idle` or the next
    /// `reopen`. Returns the shares minted.
    pub fn deposit_light(env: Env, from: Address, amount: i128) -> i128 {
        Self::take_deposit(&env, from, amount, false)
    }

    /// Put the vault's idle underlying to work, reading every adapter's rules
    /// now. Permissionless; keepers call it after money waited. Returns the
    /// amount that went out.
    pub fn deploy_idle(env: Env) -> i128 {
        st::bump_instance(&env);
        let before = st::idle(&env);
        Self::deploy(&env, before, true);
        before - st::idle(&env)
    }

    fn take_deposit(env: &Env, from: Address, amount: i128, live: bool) -> i128 {
        let env = env.clone();
        from.require_auth();
        st::bump_instance(&env);
        if amount <= 0 {
            panic_with_error!(&env, VaultError::ZeroAmount);
        }
        if st::allowlist_on(&env) && !st::is_allowed(&env, &from) {
            panic_with_error!(&env, VaultError::NotAllowed);
        }
        let nav = Self::nav_or_panic(&env);
        Self::accrue_fee(&env, nav);
        let total = st::total_shares(&env);
        let me = env.current_contract_address();

        let shares = if total == 0 {
            if amount <= MIN_LOCKED_SHARES {
                panic_with_error!(&env, VaultError::FirstDepositTooSmall);
            }
            Self::mint(&env, &me, MIN_LOCKED_SHARES);
            amount - MIN_LOCKED_SHARES
        } else {
            // nav > 0 whenever shares exist, except after a total loss; then
            // nobody can enter at a price.
            if nav <= 0 {
                panic_with_error!(&env, VaultError::NotReady);
            }
            math::mul_div_floor(&env, amount, total, nav)
        };
        if shares <= 0 {
            panic_with_error!(&env, VaultError::ZeroAmount);
        }

        token::Client::new(&env, &st::underlying(&env)).transfer(&from, &me, &amount);
        st::set_idle(&env, st::idle(&env).checked_add(amount).expect("overflow"));
        Self::mint(&env, &from, shares);
        Self::deploy(&env, amount, live);
        DepositEvent { from, amount, shares }.publish(&env);
        shares
    }

    /// Burn `shares` and receive their value in underlying. Exit tokens other
    /// than the underlying stay claimable through `claim`. Reverts while any
    /// adapter cannot be read, because no fair price exists then; see
    /// `withdraw_now`.
    pub fn withdraw(env: Env, owner: Address, shares: i128) -> i128 {
        owner.require_auth();
        st::bump_instance(&env);
        Self::check_shares(&env, &owner, shares);
        let nav = Self::nav_or_panic(&env);
        Self::accrue_fee(&env, nav);
        Self::pay_out(&env, owner, shares, nav)
    }

    /// Leave while one or more adapters cannot be read. Unreadable positions
    /// count as zero: the owner is paid their share of the idle balance and of
    /// every readable position, and gives up their share of the unreadable
    /// ones, which stays with the other holders. Opt-in, and only allowed
    /// while some adapter is unreadable; otherwise use `withdraw`.
    pub fn withdraw_now(env: Env, owner: Address, shares: i128) -> i128 {
        owner.require_auth();
        st::bump_instance(&env);
        Self::check_shares(&env, &owner, shares);
        let (nav, unreadable) = Self::nav_readable(&env);
        if unreadable == 0 {
            panic_with_error!(&env, VaultError::NotReady);
        }
        let total = st::total_shares(&env);
        let paid = Self::pay_out(&env, owner, shares, nav);
        // What the owner left behind raises the price of every other share.
        // That is not yield, so raise the high water mark by the most it can
        // add (all of the vault unreadable): no fee is ever charged on it.
        let after = total - shares;
        if after > 0 {
            st::set_hwm(&env, math::mul_div_ceil(&env, st::hwm(&env), total, after));
        }
        paid
    }

    /// Number of adapters whose position cannot be read right now.
    pub fn unreadable(env: Env) -> u32 {
        Self::nav_readable(&env).1
    }

    fn check_shares(env: &Env, owner: &Address, shares: i128) {
        if shares <= 0 {
            panic_with_error!(env, VaultError::ZeroAmount);
        }
        if st::shares(env, owner) < shares {
            panic_with_error!(env, VaultError::NoShares);
        }
    }

    /// Burn `shares` at `nav` and pay the owner from idle, then from
    /// adapters in order.
    fn pay_out(e: &Env, owner: Address, shares: i128, nav: i128) -> i128 {
        let env = e.clone();
        let total = st::total_shares(&env);
        let assets = math::mul_div_floor(&env, shares, nav, total);
        Self::burn(&env, &owner, shares);

        let mut idle = st::idle(&env);
        if idle < assets {
            let adapters = st::adapters(&env);
            let me = env.current_contract_address();
            let under = token::Client::new(&env, &st::underlying(&env));
            for a in adapters.iter() {
                if idle >= assets {
                    break;
                }
                let need = assets - idle;
                let before = under.balance(&me);
                let _ = AdapterClient::new(&env, &a).try_withdraw(&need);
                let got = under.balance(&me) - before;
                if got > 0 {
                    idle = idle.checked_add(got).expect("overflow");
                }
            }
        }
        if idle < assets {
            panic_with_error!(&env, VaultError::InsufficientLiquidity);
        }
        st::set_idle(&env, idle - assets);
        if assets > 0 {
            token::Client::new(&env, &st::underlying(&env)).transfer(&env.current_contract_address(), &owner, &assets);
        }
        WithdrawEvent {
            owner,
            amount: assets,
            shares,
        }
        .publish(&env);
        assets
    }

    /// Send `user` every exit token (other than the underlying) owed to their
    /// shares. Returns the amounts, same order as `basket()`.
    pub fn claim(env: Env, user: Address) -> Vec<i128> {
        st::bump_instance(&env);
        Self::settle(&env, &user);
        let me = env.current_contract_address();
        let mut out = Vec::new(&env);
        for t in st::basket(&env).iter() {
            let owed = st::owed(&env, &user, &t);
            let bal = st::basket_bal(&env, &t);
            let pay = if owed < bal { owed } else { bal };
            if pay > 0 {
                st::set_owed(&env, &user, &t, owed - pay);
                st::set_basket_bal(&env, &t, bal - pay);
                token::Client::new(&env, &t).transfer(&me, &user, &pay);
            }
            out.push_back(pay);
        }
        out
    }

    // ---------------------------------------------------------------
    // Keepers (permissionless)
    // ---------------------------------------------------------------

    /// Settle held bounties that are due, read every adapter, advance the
    /// hold counters and act on confirmed rules. `caller` earns the capped
    /// bounty for any exit, held for `hold_ledgers` and paid only if the rule
    /// still reads true then. Returns the number of exits made.
    pub fn poke(env: Env, caller: Address) -> u32 {
        caller.require_auth();
        Self::run_poke(&env, &caller)
    }

    /// `poke` for a contract that pokes on someone else's behalf, such as the
    /// DeFindex strategy on a harvest: `caller` authorizes the call and any
    /// bounty is held for, and paid to, `pay_to`.
    pub fn poke_for(env: Env, caller: Address, pay_to: Address) -> u32 {
        caller.require_auth();
        Self::run_poke(&env, &pay_to)
    }

    fn run_poke(env: &Env, caller: &Address) -> u32 {
        let env = env.clone();
        let caller = caller.clone();
        st::bump_instance(&env);
        let tier = st::tier(&env);
        let adapters = st::adapters(&env);
        let now = env.ledger().sequence();
        let mut exits = 0u32;
        Self::settle_bounties(&env, now, None);

        for (i, a) in adapters.iter().enumerate() {
            let i = i as u32;
            let client = AdapterClient::new(&env, &a);
            let mut state = st::adapter_state(&env, i);
            let signals = Self::read_or_unreadable(&env, &client);

            // Hold counters: a rule keeps its first-seen ledger only while it
            // keeps reading true and observations are close enough together.
            let fresh = state.last_obs == 0 || now - state.last_obs > tier.max_gap_ledgers;
            let mut seen: Map<Symbol, u32> = Map::new(&env);
            for s in signals.iter() {
                let first = if fresh {
                    now
                } else {
                    state.first_seen.get(s.rule.clone()).unwrap_or(now)
                };
                seen.set(s.rule.clone(), first);
            }
            state.first_seen = seen.clone();
            state.last_obs = now;
            if signals.is_empty() {
                if state.clear_since == 0 {
                    state.clear_since = now;
                }
            } else {
                state.clear_since = 0;
            }

            // Confirmed rules: held for at least hold_ledgers. A firm rule
            // (one nobody can switch on and off cheaply) is confirmed on its
            // first read; its bounty is still held like any other.
            let mut confirmed: Vec<Signal> = Vec::new(&env);
            let mut sev = 0u32;
            let mut shared = false;
            for s in signals.iter() {
                let first = seen.get(s.rule.clone()).unwrap_or(now);
                let hold = if s.severity >= SEV_FIRM { 0 } else { tier.hold_ledgers };
                if now - first >= hold {
                    if s.severity > sev {
                        sev = s.severity;
                    }
                    shared = shared || s.shared_risk;
                    confirmed.push_back(s);
                }
            }

            if sev >= SEV_SLOW && shared {
                state.shared_hold = true;
            }
            if sev >= SEV_SLOW {
                let share_bps = if sev >= SEV_FULL {
                    10_000
                } else if state.last_stage == 0 || now - state.last_stage >= tier.stage_interval {
                    tier.stage_bps
                } else {
                    0
                };
                let value = client.try_position_value().ok().and_then(|r| r.ok()).unwrap_or(0);
                if sev >= SEV_FULL {
                    state.status = ST_EXITED;
                } else if state.status == ST_OPEN {
                    state.status = ST_STAGED;
                }
                if share_bps > 0 && value > 0 {
                    if sev < SEV_FULL {
                        state.last_stage = now;
                    }
                    st::set_adapter_state(&env, i, &state);
                    if Self::do_exit(&env, i, &a, &client, &caller, &tier, sev, &confirmed, share_bps, shared) {
                        exits += 1;
                    }
                    continue;
                }
            }
            st::set_adapter_state(&env, i, &state);
        }
        exits
    }

    /// Reopen an adapter after every rule has stayed false for
    /// `reopen_ledgers`, then put idle funds back to work on adapters a
    /// recent poke found quiet.
    pub fn reopen(env: Env, index: u32) {
        st::bump_instance(&env);
        let adapters = st::adapters(&env);
        if index >= adapters.len() {
            panic_with_error!(&env, VaultError::BadIndex);
        }
        let tier = st::tier(&env);
        let now = env.ledger().sequence();
        let a = adapters.get_unchecked(index);
        let client = AdapterClient::new(&env, &a);
        let mut state = st::adapter_state(&env, index);
        let signals = Self::read_or_unreadable(&env, &client);
        if state.status == ST_OPEN
            || !signals.is_empty()
            || state.clear_since == 0
            || now - state.clear_since < tier.reopen_ledgers
            || !client.screen().pass
        {
            panic_with_error!(&env, VaultError::NotReady);
        }
        state.status = ST_OPEN;
        state.first_seen = Map::new(&env);
        state.last_stage = 0;
        state.shared_hold = false;
        // its rules were read just now and all read false: that reading lets
        // the idle money go back into it below
        state.last_obs = now;
        st::set_adapter_state(&env, index, &state);
        // the pool stayed quiet: any bounty still held for it goes back
        Self::settle_bounties(&env, u32::MAX, Some(index));
        ReopenEvent {
            adapter: a,
            ledger: now,
        }
        .publish(&env);
        // This adapter was read just now, so idle money goes back into it;
        // the others stand on the keeper's last poke, as reading every
        // adapter again here would pass Soroban's per-transaction budget.
        // `deploy_idle` puts whatever is left to work on a live read.
        let idle = st::idle(&env);
        Self::deploy(&env, idle, false);
    }

    /// Move every adapter's rate limited reference values. Permissionless.
    pub fn update(env: Env) {
        st::bump_instance(&env);
        for a in st::adapters(&env).iter() {
            let _ = AdapterClient::new(&env, &a).try_update();
        }
    }

    /// Anyone can extend the vault's storage lifetime.
    pub fn extend_ttl(env: Env) {
        st::bump_instance(&env);
    }

    // ---------------------------------------------------------------
    // Views
    // ---------------------------------------------------------------

    pub fn underlying(env: Env) -> Address {
        st::underlying(&env)
    }

    pub fn tier(env: Env) -> Tier {
        st::tier(&env)
    }

    pub fn maintainer(env: Env) -> Address {
        st::maintainer(&env)
    }

    pub fn total_shares(env: Env) -> i128 {
        st::total_shares(&env)
    }

    pub fn shares(env: Env, user: Address) -> i128 {
        st::shares(&env, &user)
    }

    pub fn idle(env: Env) -> i128 {
        st::idle(&env)
    }

    /// Net asset value in underlying: idle plus every adapter's position.
    pub fn nav(env: Env) -> i128 {
        Self::nav_or_panic(&env)
    }

    /// Underlying value of `user`'s shares at the current NAV, after the fee
    /// on yield that the next deposit or withdrawal will charge, so it is what
    /// a withdrawal of every share would pay now.
    pub fn value_of(env: Env, user: Address) -> i128 {
        let total = st::total_shares(&env);
        if total == 0 {
            return 0;
        }
        let nav = Self::nav_or_panic(&env);
        let total = total + Self::fee_shares(&env, nav, total);
        math::mul_div_floor(&env, st::shares(&env, &user), nav, total)
    }

    pub fn basket(env: Env) -> Vec<Address> {
        st::basket(&env)
    }

    /// Exit tokens `user` can claim now for `token`.
    pub fn owed(env: Env, user: Address, token: Address) -> i128 {
        let idx = st::acc_idx(&env, &token);
        let paid = st::user_idx(&env, &user, &token);
        let sh = st::shares(&env, &user);
        st::owed(&env, &user, &token) + math::mul_div_floor(&env, sh, idx - paid, SCALE)
    }

    pub fn adapters(env: Env) -> Vec<AdapterView> {
        let mut out = Vec::new(&env);
        let limits = st::limits(&env);
        for (i, a) in st::adapters(&env).iter().enumerate() {
            let i = i as u32;
            let c = AdapterClient::new(&env, &a);
            let state = st::adapter_state(&env, i);
            let value = c.try_position_value().ok().and_then(|r| r.ok());
            let signals = c.try_read_signals().ok().and_then(|r| r.ok());
            out.push_back(AdapterView {
                adapter: a.clone(),
                target: c.try_target().ok().and_then(|r| r.ok()).unwrap_or(a.clone()),
                status: state.status,
                limit: limits.get_unchecked(i),
                value: value.unwrap_or(-1),
                readable: value.is_some() && signals.is_some(),
                signals: signals.unwrap_or(Vec::new(&env)),
                first_seen: state.first_seen,
                clear_since: state.clear_since,
            });
        }
        out
    }

    /// Exit bounties held until the danger has lasted (see `poke`).
    pub fn pending_bounties(env: Env) -> Vec<PendingBounty> {
        st::pending(&env)
    }

    pub fn receipt_count(env: Env) -> u32 {
        st::receipt_count(&env)
    }

    pub fn receipt(env: Env, id: u32) -> Receipt {
        match st::receipt(&env, id) {
            Some(r) => r,
            None => panic_with_error!(&env, VaultError::BadIndex),
        }
    }

    // ---------------------------------------------------------------
    // Internals
    // ---------------------------------------------------------------

    fn read_or_unreadable(env: &Env, client: &AdapterClient) -> Vec<Signal> {
        match client.try_read_signals() {
            Ok(Ok(v)) => v,
            // A protocol whose getters revert is itself a danger signal.
            _ => {
                let mut v = Vec::new(env);
                v.push_back(Signal {
                    rule: Symbol::new(env, "unreadable"),
                    severity: SEV_FULL,
                    value: 0,
                    limit: 0,
                    shared_risk: false,
                });
                v
            }
        }
    }

    /// Settle held exit bounties. In a poke (`only` is None): each one whose
    /// `due` ledger has come is paid to its caller if one of the exit's rules
    /// still reads true on that adapter, and otherwise goes back to the
    /// depositors. On a reopen (`only` names the adapter): every bounty still
    /// held for it goes back, since the pool stayed quiet. A leg the caller
    /// cannot receive also goes back.
    fn settle_bounties(env: &Env, now: u32, only: Option<u32>) {
        let list = st::pending(env);
        if list.is_empty() {
            return;
        }
        let adapters = st::adapters(env);
        let under = st::underlying(env);
        let me = env.current_contract_address();
        let mut keep: Vec<PendingBounty> = Vec::new(env);
        for p in list.iter() {
            let selected = match only {
                Some(i) => i == p.adapter,
                None => now >= p.due,
            };
            if !selected {
                keep.push_back(p);
                continue;
            }
            let lasted = only.is_none() && {
                let c = AdapterClient::new(env, &adapters.get_unchecked(p.adapter));
                let now_firing = Self::read_or_unreadable(env, &c);
                now_firing.iter().any(|s| p.rules.iter().any(|r| r == s.rule))
            };
            let mut paid = false;
            for (k, t) in p.tokens.iter().enumerate() {
                let amt = p.amounts.get_unchecked(k as u32);
                if amt <= 0 {
                    continue;
                }
                if lasted && token::Client::new(env, &t).try_transfer(&me, &p.caller, &amt).is_ok() {
                    paid = true;
                    continue;
                }
                if t == under {
                    Self::return_to_idle(env, amt);
                } else {
                    Self::add_to_basket(env, &t, amt);
                }
            }
            BountyEvent {
                receipt: p.receipt,
                caller: p.caller.clone(),
                paid,
            }
            .publish(env);
        }
        st::set_pending(env, &keep);
    }

    /// A returned bounty is the depositors' own money coming back, not
    /// yield: raise the high water mark by exactly what it adds per share.
    fn return_to_idle(env: &Env, amt: i128) {
        st::set_idle(env, st::idle(env).checked_add(amt).expect("overflow"));
        let total = st::total_shares(env);
        if total > 0 {
            let add = math::mul_div_ceil(env, amt, SCALE, total);
            st::set_hwm(env, st::hwm(env).checked_add(add).expect("overflow"));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn do_exit(
        env: &Env,
        index: u32,
        adapter: &Address,
        client: &AdapterClient,
        caller: &Address,
        tier: &Tier,
        sev: u32,
        confirmed: &Vec<Signal>,
        share_bps: u32,
        shared: bool,
    ) -> bool {
        let under = st::underlying(env);
        let out: ExitOut = match client.try_exit(&share_bps) {
            Ok(Ok(o)) => o,
            _ => return false,
        };
        if out.position_out <= 0 {
            return false;
        }

        // Capped bounty, sized on the position that left (in underlying
        // units) and paid in the same mix of tokens that came back, so LP
        // vaults, whose exits return the pool's two tokens, pay one too.
        let mut bounty = math::mul_div_floor(env, out.position_out, tier.bounty_bps as i128, 10_000);
        if bounty > tier.bounty_cap {
            bounty = tier.bounty_cap;
        }

        // Book what came back, less the caller's slice of each token, which
        // is held until the danger has lasted (see `settle_bounties`).
        let mut got_under: i128 = 0;
        let mut held_amounts: Vec<i128> = Vec::new(env);
        for (k, t) in out.tokens.iter().enumerate() {
            let amt = out.amounts.get_unchecked(k as u32);
            if amt <= 0 {
                held_amounts.push_back(0);
                continue;
            }
            let held = math::mul_div_floor(env, amt, bounty, out.position_out);
            held_amounts.push_back(held);
            let keep = amt - held;
            if t == under {
                got_under = got_under.checked_add(keep).expect("overflow");
            } else {
                Self::add_to_basket(env, &t, keep);
            }
        }
        let idle = st::idle(env).checked_add(got_under).expect("overflow");
        st::set_idle(env, idle);

        // Move mode: only after a full exit that no shared-risk rule drove.
        let mut moved = 0;
        if sev >= SEV_FULL && tier.move_on_exit && !shared {
            // The poke has just read this adapter and the ones before it;
            // the rest stand on the last poke's reading. Reading them all
            // again inside a poke would pass the per-transaction budget.
            let before = st::idle(env);
            Self::deploy(env, got_under, false);
            moved = before - st::idle(env);
        }

        let left = client.try_position_value().ok().and_then(|r| r.ok()).unwrap_or(0);
        let id = st::receipt_count(env);
        let r = Receipt {
            id,
            adapter: adapter.clone(),
            target: client.try_target().ok().and_then(|r| r.ok()).unwrap_or(adapter.clone()),
            ledger: env.ledger().sequence(),
            timestamp: env.ledger().timestamp(),
            severity: if sev > SEV_FULL { SEV_FULL } else { sev },
            signals: confirmed.clone(),
            share_bps,
            tokens: out.tokens,
            amounts: out.amounts,
            position_out: out.position_out,
            position_left: left,
            bounty,
            caller: caller.clone(),
            moved,
        };
        st::push_receipt(env, &r);
        if bounty > 0 {
            let mut rules: Vec<Symbol> = Vec::new(env);
            for c in confirmed.iter() {
                rules.push_back(c.rule);
            }
            let mut p = st::pending(env);
            p.push_back(PendingBounty {
                receipt: id,
                adapter: index,
                caller: caller.clone(),
                tokens: r.tokens.clone(),
                amounts: held_amounts,
                rules,
                due: env.ledger().sequence() + tier.hold_ledgers,
            });
            st::set_pending(env, &p);
        }
        ExitEvent {
            adapter: adapter.clone(),
            receipt: id,
            severity: r.severity,
            position_out: r.position_out,
            bounty,
        }
        .publish(env);
        true
    }

    /// Spread up to `amount` of idle underlying across the open adapters that
    /// pass their screen and fire no rule, unless a shared-risk hold is on.
    /// Each adapter takes at most the least of: its position limit, the
    /// tier's share of the vault's value (`max_share_bps`) and the adapter's
    /// own `room` (for example a cap sized to the pool's free liquidity).
    /// The amount is split evenly among adapters with room, and what one
    /// cannot take goes to the others, so no pool is filled first.
    ///
    /// With `live`, each adapter's rules are read now and any rule that reads
    /// true keeps money out. Without it (`deposit_light`), the rules a poke
    /// read within `max_gap_ledgers` stand in, and an adapter with no such
    /// reading gets nothing.
    fn deploy(env: &Env, amount: i128, live: bool) {
        if amount <= 0 {
            return;
        }
        // A shared-risk rule confirmed on one adapter may reach the others,
        // so nothing new goes out until that adapter reopens.
        let n = st::adapters(env).len();
        for i in 0..n {
            if st::adapter_state(env, i).shared_hold {
                return;
            }
        }
        let tier = st::tier(env);
        let limits = st::limits(env);
        let adapters = st::adapters(env);
        // One read of every position, used for the vault's value and below.
        let mut values: Vec<Option<i128>> = Vec::new(env);
        let mut nav = st::idle(env);
        for a in adapters.iter() {
            let v = AdapterClient::new(env, &a)
                .try_position_value()
                .ok()
                .and_then(|r| r.ok());
            if let Some(x) = v {
                nav = nav.checked_add(x).expect("overflow");
            }
            values.push_back(v);
        }
        let nav_cap = math::mul_div_floor(env, nav, tier.max_share_bps as i128, 10_000);

        // Room per eligible adapter: open, no rule on hold since the last
        // poke, no rule reading true now (or, without `live`, a quiet poke
        // reading recent enough), and passing its entry screen now.
        let now = env.ledger().sequence();
        let mut eligible: Vec<(Address, i128)> = Vec::new(env);
        for (i, a) in adapters.iter().enumerate() {
            let i = i as u32;
            let state = st::adapter_state(env, i);
            if state.status != ST_OPEN || !state.first_seen.is_empty() {
                continue;
            }
            let value = match values.get_unchecked(i) {
                Some(v) => v,
                None => continue,
            };
            let c = AdapterClient::new(env, &a);
            let quiet = if live {
                matches!(c.try_read_signals(), Ok(Ok(v)) if v.is_empty())
            } else {
                state.last_obs != 0 && now - state.last_obs <= tier.max_gap_ledgers
            };
            if !quiet {
                continue;
            }
            let screen_ok = c
                .try_screen()
                .ok()
                .and_then(|r| r.ok())
                .map(|s| s.pass)
                .unwrap_or(false);
            if !screen_ok {
                continue;
            }
            let mut room = limits.get_unchecked(i) - value;
            let by_nav = nav_cap - value;
            if by_nav < room {
                room = by_nav;
            }
            // An adapter without `room` sets no limit of its own.
            if let Ok(Ok(own)) = c.try_room() {
                if own < room {
                    room = own;
                }
            }
            if room > 0 {
                eligible.push_back((a, room));
            }
        }

        // Even split; whatever an adapter cannot take is offered to the
        // others in the next round. Each round fills or drops at least one
        // adapter, so this ends within `eligible.len()` rounds.
        let mut left = amount;
        while left > 0 && !eligible.is_empty() {
            let count = eligible.len() as i128;
            let even = left / count;
            let mut next: Vec<(Address, i128)> = Vec::new(env);
            for (k, (a, room)) in eligible.iter().enumerate() {
                if left <= 0 {
                    break;
                }
                // the last adapter of a round also takes the rounding dust
                let mut put = if k as i128 == count - 1 || even == 0 {
                    left
                } else {
                    even
                };
                if put > room {
                    put = room;
                }
                if put > left {
                    put = left;
                }
                if put <= 0 {
                    continue;
                }
                if Self::supply(env, &a, put) {
                    left -= put;
                    if room - put > 0 {
                        next.push_back((a, room - put));
                    }
                }
                // a refusing protocol drops out of later rounds
            }
            eligible = next;
        }
    }

    /// Supply `put` of idle underlying to one adapter. The adapter pulls
    /// `put` from the vault: authorize that one transfer. If its deposit
    /// fails (the protocol refuses it), the call rolls back and the money
    /// stays idle, so one failing protocol never blocks a deposit.
    fn supply(env: &Env, a: &Address, put: i128) -> bool {
        let me = env.current_contract_address();
        let under = token::Client::new(env, &st::underlying(env));
        env.authorize_as_current_contract(Vec::from_array(
            env,
            [InvokerContractAuthEntry::Contract(SubContractInvocation {
                context: ContractContext {
                    contract: under.address.clone(),
                    fn_name: Symbol::new(env, "transfer"),
                    args: (me.clone(), a.clone(), put).into_val(env),
                },
                sub_invocations: Vec::new(env),
            })],
        ));
        if !matches!(AdapterClient::new(env, a).try_deposit(&put), Ok(Ok(()))) {
            return false;
        }
        st::set_idle(env, st::idle(env) - put);
        true
    }

    /// NAV counting only readable positions, and how many adapters were
    /// unreadable.
    fn nav_readable(env: &Env) -> (i128, u32) {
        let mut nav = st::idle(env);
        let mut unreadable = 0u32;
        for a in st::adapters(env).iter() {
            match AdapterClient::new(env, &a).try_position_value() {
                Ok(Ok(v)) => nav = nav.checked_add(v).expect("overflow"),
                _ => unreadable += 1,
            }
        }
        (nav, unreadable)
    }

    fn nav_or_panic(env: &Env) -> i128 {
        let mut nav = st::idle(env);
        for a in st::adapters(env).iter() {
            match AdapterClient::new(env, &a).try_position_value() {
                Ok(Ok(v)) => nav = nav.checked_add(v).expect("overflow"),
                _ => panic_with_error!(env, VaultError::AdapterUnreadable),
            }
        }
        nav
    }

    /// Mint fee shares to the maintainer on gains above the high water mark.
    fn accrue_fee(env: &Env, nav: i128) {
        let total = st::total_shares(env);
        if total == 0 || nav <= 0 {
            return;
        }
        let pps = math::mul_div_floor(env, nav, SCALE, total);
        if pps <= st::hwm(env) {
            return;
        }
        let fee_shares = Self::fee_shares(env, nav, total);
        if fee_shares > 0 {
            Self::mint(env, &st::maintainer(env), fee_shares);
        }
        let new_total = st::total_shares(env);
        st::set_hwm(env, math::mul_div_floor(env, nav, SCALE, new_total));
    }

    /// Shares the maintainer is owed for yield above the high water mark at
    /// `nav`, not yet minted.
    fn fee_shares(env: &Env, nav: i128, total: i128) -> i128 {
        if total == 0 || nav <= 0 {
            return 0;
        }
        let pps = math::mul_div_floor(env, nav, SCALE, total);
        let hwm = st::hwm(env);
        if pps <= hwm {
            return 0;
        }
        let tier = st::tier(env);
        let gain = math::mul_div_floor(env, pps - hwm, total, SCALE);
        let fee = math::mul_div_floor(env, gain, tier.fee_bps as i128, 10_000);
        if fee > 0 && fee < nav {
            math::mul_div_floor(env, fee, total, nav - fee)
        } else {
            0
        }
    }

    fn mint(env: &Env, to: &Address, shares: i128) {
        Self::settle(env, to);
        st::set_shares(env, to, st::shares(env, to).checked_add(shares).expect("overflow"));
        st::set_total_shares(env, st::total_shares(env).checked_add(shares).expect("overflow"));
    }

    fn burn(env: &Env, from: &Address, shares: i128) {
        Self::settle(env, from);
        st::set_shares(env, from, st::shares(env, from) - shares);
        st::set_total_shares(env, st::total_shares(env) - shares);
    }

    /// Book a non-underlying exit token as a per-share claim of the holders
    /// at the moment of the exit.
    fn add_to_basket(env: &Env, t: &Address, amount: i128) {
        let total = st::total_shares(env);
        if total <= 0 {
            return;
        }
        st::add_basket_token(env, t);
        let idx = st::acc_idx(env, t) + math::mul_div_floor(env, amount, SCALE, total);
        st::set_acc_idx(env, t, idx);
        st::set_basket_bal(env, t, st::basket_bal(env, t).checked_add(amount).expect("overflow"));
    }

    /// Move a user's accrued basket claims into `owed` before their share
    /// balance changes.
    fn settle(env: &Env, user: &Address) {
        let sh = st::shares(env, user);
        for t in st::basket(env).iter() {
            let idx = st::acc_idx(env, &t);
            let paid = st::user_idx(env, user, &t);
            if idx != paid {
                let add = math::mul_div_floor(env, sh, idx - paid, SCALE);
                if add > 0 {
                    st::set_owed(env, user, &t, st::owed(env, user, &t) + add);
                }
                st::set_user_idx(env, user, &t, idx);
            }
        }
    }
}
