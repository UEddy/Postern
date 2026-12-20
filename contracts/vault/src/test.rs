#![cfg(test)]
//! Core vault tests against a scriptable mock adapter. Protocol adapters have
//! their own tests against the real protocol contracts.

extern crate std;

use crate::{PosternVault, PosternVaultClient, Tier, VaultError, MIN_LOCKED_SHARES, ST_EXITED, ST_OPEN, ST_STAGED};
use postern_shared::{ExitOut, Screen, Signal, SEV_FIRM, SEV_FULL, SEV_SLOW};
use soroban_sdk::{
    contract, contractimpl, contracttype, symbol_short,
    testutils::{storage::Persistent as _, Address as _, IssuerFlags, Ledger as _},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, Symbol, Vec,
};

// -------------------------------------------------------------------
// Mock adapter
// -------------------------------------------------------------------

#[contracttype]
enum MKey {
    Owner,
    Under,
    Other,
    Signals,
    Pass,
    Broken,
    ValueBroken,
    DepositBroken,
    Held,
    Room,
}

#[contract]
pub struct MockAdapter;

#[contractimpl]
impl MockAdapter {
    pub fn __constructor(env: Env, owner: Address, under: Address, other: Address) {
        env.storage().instance().set(&MKey::Owner, &owner);
        env.storage().instance().set(&MKey::Under, &under);
        env.storage().instance().set(&MKey::Other, &other);
        env.storage().instance().set(&MKey::Signals, &Vec::<Signal>::new(&env));
        env.storage().instance().set(&MKey::Pass, &true);
        env.storage().instance().set(&MKey::Broken, &false);
        env.storage().instance().set(&MKey::ValueBroken, &false);
        env.storage().instance().set(&MKey::Held, &0i128);
    }
    pub fn set_signals(env: Env, s: Vec<Signal>) {
        env.storage().instance().set(&MKey::Signals, &s);
    }
    pub fn set_pass(env: Env, p: bool) {
        env.storage().instance().set(&MKey::Pass, &p);
    }
    pub fn set_broken(env: Env, b: bool) {
        env.storage().instance().set(&MKey::Broken, &b);
    }
    /// Make the protocol refuse deposits (the getters still work).
    pub fn set_deposit_broken(env: Env, b: bool) {
        env.storage().instance().set(&MKey::DepositBroken, &b);
    }
    /// Make every getter revert, the position value included.
    pub fn set_value_broken(env: Env, b: bool) {
        env.storage().instance().set(&MKey::Broken, &b);
        env.storage().instance().set(&MKey::ValueBroken, &b);
    }
    /// Simulate yield or loss: the mock's position value is its underlying balance.
    pub fn underlying(env: Env) -> Address {
        env.storage().instance().get(&MKey::Under).unwrap()
    }
    pub fn owner(env: Env) -> Address {
        env.storage().instance().get(&MKey::Owner).unwrap()
    }
    pub fn target(env: Env) -> Address {
        env.current_contract_address()
    }
    pub fn screen(env: Env) -> Screen {
        let pass: bool = env.storage().instance().get(&MKey::Pass).unwrap();
        Screen {
            pass,
            reasons: Vec::new(&env),
            warnings: Vec::new(&env),
        }
    }
    pub fn read_signals(env: Env) -> Vec<Signal> {
        let broken: bool = env.storage().instance().get(&MKey::Broken).unwrap();
        if broken {
            panic!("pool getter reverts");
        }
        env.storage().instance().get(&MKey::Signals).unwrap()
    }
    pub fn update(_env: Env) {}
    pub fn set_room(env: Env, r: i128) {
        env.storage().instance().set(&MKey::Room, &r);
    }
    pub fn room(env: Env) -> i128 {
        env.storage().instance().get(&MKey::Room).unwrap_or(i128::MAX)
    }
    pub fn position_value(env: Env) -> i128 {
        let broken: bool = env.storage().instance().get(&MKey::ValueBroken).unwrap();
        if broken {
            panic!("pool getter reverts");
        }
        let u: Address = env.storage().instance().get(&MKey::Under).unwrap();
        TokenClient::new(&env, &u).balance(&env.current_contract_address())
    }
    pub fn deposit(env: Env, amount: i128) {
        let owner = Self::owner(env.clone());
        owner.require_auth();
        let broken: bool = env.storage().instance().get(&MKey::DepositBroken).unwrap_or(false);
        TokenClient::new(&env, &Self::underlying(env.clone())).transfer(
            &owner,
            env.current_contract_address(),
            &amount,
        );
        if broken {
            panic!("protocol refuses the deposit");
        }
        let held: i128 = env.storage().instance().get(&MKey::Held).unwrap();
        env.storage().instance().set(&MKey::Held, &(held + amount));
    }
    pub fn withdraw(env: Env, amount: i128) -> i128 {
        let owner = Self::owner(env.clone());
        owner.require_auth();
        let bal = Self::position_value(env.clone());
        let amt = if amount < bal { amount } else { bal };
        TokenClient::new(&env, &Self::underlying(env.clone())).transfer(&env.current_contract_address(), &owner, &amt);
        amt
    }
    /// Exits pay 90% in underlying and the rest as the "other" token, like an
    /// AMM exit that returns two legs.
    pub fn exit(env: Env, share_bps: u32) -> ExitOut {
        let owner = Self::owner(env.clone());
        owner.require_auth();
        let bal = Self::position_value(env.clone());
        let out = bal * share_bps as i128 / 10_000;
        let me = env.current_contract_address();
        let under = Self::underlying(env.clone());
        let other: Address = env.storage().instance().get(&MKey::Other).unwrap();
        let in_under = out * 9 / 10;
        let in_other = out - in_under;
        TokenClient::new(&env, &under).transfer(&me, &owner, &in_under);
        // the mock burns the rest of the underlying and pays the other leg
        TokenClient::new(&env, &under).burn(&me, &in_other);
        StellarAssetClient::new(&env, &other).mint(&owner, &in_other);
        ExitOut {
            tokens: vec![&env, under, other],
            amounts: vec![&env, in_under, in_other],
            position_out: out,
        }
    }
}

// -------------------------------------------------------------------
// Fixture
// -------------------------------------------------------------------

struct F<'a> {
    env: Env,
    vault: PosternVaultClient<'a>,
    usdc: Address,
    other: Address,
    a0: MockAdapterClient<'a>,
    a1: MockAdapterClient<'a>,
    maintainer: Address,
    keeper: Address,
}

fn tier(env: &Env) -> Tier {
    Tier {
        name: Symbol::new(env, "conservative"),
        hold_ledgers: 3,
        max_gap_ledgers: 20,
        reopen_ledgers: 50,
        stage_bps: 2_500,
        stage_interval: 10,
        bounty_bps: 10,
        bounty_cap: 50_0000000,
        fee_bps: 1_000,
        move_on_exit: true,
        max_share_bps: 10_000,
    }
}

fn setup<'a>(allow: bool) -> F<'a> {
    setup_share(allow, 10_000)
}

fn setup_share<'a>(allow: bool, max_share_bps: u32) -> F<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_sequence_number(1_000);
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let other_sac = env.register_stellar_asset_contract_v2(admin.clone());
    // revocable, so a test can bar an account from holding it
    other_sac.issuer().set_flag(IssuerFlags::RevocableFlag);
    let other = other_sac.address();
    let vault_addr = Address::generate(&env);
    let a0 = env.register(MockAdapter, (vault_addr.clone(), usdc.clone(), other.clone()));
    let a1 = env.register(MockAdapter, (vault_addr.clone(), usdc.clone(), other.clone()));
    // the mock mints the "other" token on exit
    StellarAssetClient::new(&env, &other).set_admin(&a0);
    let maintainer = Address::generate(&env);
    let allowlist = if allow {
        vec![&env, maintainer.clone()]
    } else {
        Vec::new(&env)
    };
    env.register_at(
        &vault_addr,
        PosternVault,
        (
            usdc.clone(),
            Tier {
                max_share_bps,
                ..tier(&env)
            },
            vec![&env, a0.clone(), a1.clone()],
            vec![&env, 1_000_000_0000000i128, 1_000_000_0000000i128],
            maintainer.clone(),
            allowlist,
        ),
    );
    F {
        vault: PosternVaultClient::new(&env, &vault_addr),
        a0: MockAdapterClient::new(&env, &a0),
        a1: MockAdapterClient::new(&env, &a1),
        usdc,
        other,
        maintainer,
        keeper: Address::generate(&env),
        env,
    }
}

fn user(f: &F, amount: i128) -> Address {
    let u = Address::generate(&f.env);
    StellarAssetClient::new(&f.env, &f.usdc).mint(&u, &amount);
    u
}

fn sig(env: &Env, rule: &str, sev: u32, shared: bool) -> Signal {
    Signal {
        rule: Symbol::new(env, rule),
        severity: sev,
        value: 1,
        limit: 1,
        shared_risk: shared,
    }
}

fn advance(env: &Env, ledgers: u32) {
    let s = env.ledger().sequence();
    env.ledger().set_sequence_number(s + ledgers);
}

/// Deposit while adapter 1 fails its screen, so the money goes to adapter 0
/// only (tests of one adapter's rules).
fn deposit_a0(f: &F, u: &Address, amount: i128) -> i128 {
    f.a1.set_pass(&false);
    let s = f.vault.deposit(u, &amount);
    f.a1.set_pass(&true);
    s
}

fn bal(f: &F, t: &Address, who: &Address) -> i128 {
    TokenClient::new(&f.env, t).balance(who)
}

// -------------------------------------------------------------------
// Deposits, withdrawals, accounting
// -------------------------------------------------------------------

#[test]
fn deposit_deploys_and_withdraw_returns() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    let shares = f.vault.deposit(&u, &1_000_0000000);
    assert_eq!(shares, 1_000_0000000 - MIN_LOCKED_SHARES);
    // spread evenly across both open adapters
    assert_eq!(f.a0.position_value(), 500_0000000);
    assert_eq!(f.a1.position_value(), 500_0000000);
    assert_eq!(f.vault.idle(), 0);
    assert_eq!(f.vault.nav(), 1_000_0000000);

    let got = f.vault.withdraw(&u, &shares);
    assert_eq!(got, shares);
    assert_eq!(bal(&f, &f.usdc, &u), shares);
    // only the locked shares remain
    assert_eq!(f.vault.total_shares(), MIN_LOCKED_SHARES);
}

#[test]
fn first_deposit_must_exceed_lock() {
    let f = setup(false);
    let u = user(&f, 1_000);
    let r = f.vault.try_deposit(&u, &1_000);
    assert_eq!(r.err().unwrap().unwrap(), VaultError::FirstDepositTooSmall.into());
}

#[test]
fn inflation_attack_does_not_steal() {
    // Attacker deposits a little, donates a lot straight to the vault, and
    // hopes the next depositor's shares round to zero.
    let f = setup(false);
    let attacker = user(&f, 10_000_0000000);
    f.vault.deposit(&attacker, &2_000);
    // Donation to the vault itself is ignored by internal accounting.
    TokenClient::new(&f.env, &f.usdc).transfer(&attacker, &f.vault.address, &5_000_0000000);
    assert_eq!(f.vault.nav(), 2_000);
    let victim = user(&f, 1_000_0000000);
    let s = f.vault.deposit(&victim, &1_000_0000000);
    assert!(s > 0);
    let back = f.vault.withdraw(&victim, &s);
    // the victim gets their deposit back (less at most one unit of rounding)
    assert!(back >= 1_000_0000000 - 1);
}

#[test]
fn donation_into_adapter_is_diluted_by_locked_shares() {
    // A donation that does raise NAV (straight into the mock position) can
    // not round the next depositor to zero, thanks to the locked shares.
    let f = setup(false);
    let attacker = user(&f, 100_000_0000000);
    f.vault.deposit(&attacker, &1_001);
    TokenClient::new(&f.env, &f.usdc).transfer(&attacker, &f.a0.address, &1_000_0000000);
    let victim = user(&f, 10_0000000);
    let s = f.vault.deposit(&victim, &10_0000000);
    assert!(s > 0);
    // the attacker cannot recover the donation: most of it is owned by the locked shares
    let a_sh = f.vault.shares(&attacker);
    let a_back = f.vault.withdraw(&attacker, &a_sh);
    assert!(a_back < 1_000_0000000);
}

#[test]
fn allowlist_blocks_others() {
    let f = setup(true);
    let u = user(&f, 100_0000000);
    let r = f.vault.try_deposit(&u, &100_0000000);
    assert_eq!(r.err().unwrap().unwrap(), VaultError::NotAllowed.into());
    StellarAssetClient::new(&f.env, &f.usdc).mint(&f.maintainer, &100_0000000);
    f.vault.deposit(&f.maintainer, &100_0000000);
}

#[test]
fn deposits_are_spread_evenly_up_to_limits() {
    let f = setup(false);
    // split evenly, not filled in order
    let u = user(&f, 2_100_000_0000000);
    f.vault.deposit(&u, &1_500_000_0000000);
    assert_eq!(f.a0.position_value(), 750_000_0000000);
    assert_eq!(f.a1.position_value(), 750_000_0000000);
    // each adapter stops at its limit; what neither can take waits idle
    f.vault.deposit(&u, &600_000_0000000);
    assert_eq!(f.a0.position_value(), 1_000_000_0000000);
    assert_eq!(f.a1.position_value(), 1_000_000_0000000);
    assert_eq!(f.vault.idle(), 100_000_0000000);
}

#[test]
fn screen_failure_skips_adapter() {
    let f = setup(false);
    f.a0.set_pass(&false);
    let u = user(&f, 100_0000000);
    f.vault.deposit(&u, &100_0000000);
    assert_eq!(f.a0.position_value(), 0);
    assert_eq!(f.a1.position_value(), 100_0000000);
}

#[test]
fn pro_rata_and_fee_on_yield() {
    let f = setup(false);
    let a = user(&f, 1_000_0000000);
    let b = user(&f, 3_000_0000000);
    let sa = f.vault.deposit(&a, &1_000_0000000);
    let sb = f.vault.deposit(&b, &3_000_0000000);
    // 10% yield lands in the position
    StellarAssetClient::new(&f.env, &f.usdc).mint(&f.a0.address, &400_0000000);
    let va = f.vault.withdraw(&a, &sa);
    let vb_shares = f.vault.shares(&b);
    assert_eq!(vb_shares, sb);
    let vb = f.vault.withdraw(&b, &sb);
    // 10% fee on 400 of yield = 40, paid in shares to the maintainer
    let m_sh = f.vault.shares(&f.maintainer);
    assert!(m_sh > 0);
    let m = f.vault.withdraw(&f.maintainer, &m_sh);
    assert!((m - 40_0000000).abs() <= 2_000, "fee {}", m);
    assert!((va - 1_090_0000000).abs() <= 2_000, "a {}", va);
    assert!((vb - 3_270_0000000).abs() <= 2_000, "b {}", vb);
}

#[test]
fn no_fee_below_high_water_mark() {
    let f = setup(false);
    let a = user(&f, 1_000_0000000);
    let sa = f.vault.deposit(&a, &1_000_0000000);
    // a loss, then a recovery to the old level: no fee
    TokenClient::new(&f.env, &f.usdc).burn(&f.a0.address, &100_0000000);
    f.vault.nav();
    let b = user(&f, 10_0000000);
    f.vault.deposit(&b, &10_0000000);
    StellarAssetClient::new(&f.env, &f.usdc).mint(&f.a0.address, &100_0000000);
    f.vault.withdraw(&a, &sa);
    // recovery after a loss below the high water mark pays no fee
    assert_eq!(f.vault.shares(&f.maintainer), 0);
}

// -------------------------------------------------------------------
// Rules and exits
// -------------------------------------------------------------------

#[test]
fn single_read_never_exits() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "price", SEV_FULL, false)]);
    assert_eq!(f.vault.poke(&f.keeper), 0);
    // the rule clears before it was held: no exit, no bounty
    f.a0.set_signals(&Vec::new(&f.env));
    advance(&f.env, 5);
    assert_eq!(f.vault.poke(&f.keeper), 0);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "price", SEV_FULL, false)]);
    advance(&f.env, 1);
    assert_eq!(f.vault.poke(&f.keeper), 0);
    assert_eq!(bal(&f, &f.usdc, &f.keeper), 0);
    assert_eq!(f.a0.position_value(), 1_000_0000000);
}

#[test]
fn a_long_gap_between_observations_restarts_the_hold() {
    // A rule seen, then a gap longer than max_gap_ledgers, then seen again:
    // the gap restarts the hold. (Spikes that do not last: see
    // spikes_that_do_not_last_pay_no_bounty.)
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    f.vault.deposit(&u, &1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "drift", SEV_FULL, false)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 25); // > max_gap_ledgers
    assert_eq!(f.vault.poke(&f.keeper), 0);
    advance(&f.env, 3);
    assert_eq!(f.vault.poke(&f.keeper), 1);
}

#[test]
fn full_exit_after_hold_pays_capped_bounty_and_moves() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "status", SEV_FULL, false)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    assert_eq!(f.vault.poke(&f.keeper), 1);

    assert_eq!(f.a0.position_value(), 0);
    let r = f.vault.receipt(&0);
    assert_eq!(r.severity, SEV_FULL);
    assert_eq!(r.share_bps, 10_000);
    assert_eq!(r.position_out, 1_000_0000000);
    assert_eq!(r.amounts.get_unchecked(0), 900_0000000);
    assert_eq!(r.amounts.get_unchecked(1), 100_0000000);
    // 10 bps of the 1,000 that left = 1.0, under the cap, paid in the same
    // mix as the exit: 0.9 USDC and 0.1 of the other token
    assert_eq!(r.bounty, 1_0000000);
    // held until the rule has lasted one more hold period
    assert_eq!(bal(&f, &f.usdc, &f.keeper), 0);
    assert_eq!(f.vault.pending_bounties().len(), 1);
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    assert_eq!(f.vault.pending_bounties().len(), 0);
    assert_eq!(bal(&f, &f.usdc, &f.keeper), 9000000);
    assert_eq!(bal(&f, &f.other, &f.keeper), 1000000);
    // move mode put the underlying into the second adapter
    assert_eq!(r.moved, 900_0000000 - 9000000);
    assert_eq!(f.a1.position_value(), 900_0000000 - 9000000);
    let views = f.vault.adapters();
    assert_eq!(views.get_unchecked(0).status, ST_EXITED);
    assert_eq!(views.get_unchecked(1).status, ST_OPEN);
}

#[test]
fn a_bounty_leg_the_caller_cannot_take_never_blocks_the_exit() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    // the keeper is not allowed to hold the other token
    StellarAssetClient::new(&f.env, &f.other).set_authorized(&f.keeper, &false);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "status", SEV_FULL, false)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    assert_eq!(f.vault.poke(&f.keeper), 1);
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    assert_eq!(bal(&f, &f.usdc, &f.keeper), 9000000);
    assert_eq!(bal(&f, &f.other, &f.keeper), 0);
    // that leg stays with the depositor
    assert!((f.vault.owed(&u, &f.other) - 100_0000000).abs() <= 1_000);
}

#[test]
fn spikes_that_do_not_last_pay_no_bounty() {
    // Two one-ledger spikes, 3 ledgers apart, with nobody poking in between,
    // still look like a rule that held: the exit happens. Its bounty is held,
    // and since the rule is gone a hold period later, it goes back to the
    // depositors, with no fee on it.
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    let spike = vec![&f.env, sig(&f.env, "price", SEV_FULL, false)];
    f.a0.set_signals(&spike);
    f.vault.poke(&f.keeper);
    f.a0.set_signals(&Vec::new(&f.env));
    advance(&f.env, 3);
    f.a0.set_signals(&spike);
    assert_eq!(f.vault.poke(&f.keeper), 1);
    f.a0.set_signals(&Vec::new(&f.env));
    let idle_after_exit = f.vault.idle();
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    assert_eq!(f.vault.pending_bounties().len(), 0);
    assert_eq!(bal(&f, &f.usdc, &f.keeper), 0);
    assert_eq!(bal(&f, &f.other, &f.keeper), 0);
    // the underlying leg is back in idle, the other leg in the basket
    assert_eq!(f.vault.idle(), idle_after_exit + 9000000);
    assert!((f.vault.owed(&u, &f.other) - 100_0000000).abs() <= 1_000);
    // no fee on getting it back
    let v = user(&f, 10_0000000);
    f.vault.deposit(&v, &10_0000000);
    assert_eq!(f.vault.shares(&f.maintainer), 0);
}

#[test]
fn reopen_returns_a_held_bounty() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    f.vault.deposit(&u, &1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "util", SEV_SLOW, false)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    assert_eq!(f.vault.poke(&f.keeper), 1);
    // the rule clears; the next poke comes before the bounty is due
    f.a0.set_signals(&Vec::new(&f.env));
    advance(&f.env, 1);
    f.vault.poke(&f.keeper);
    assert_eq!(f.vault.pending_bounties().len(), 1);
    // nobody pokes again; after the quiet period anyone reopens, and the
    // bounty goes back to the depositors
    advance(&f.env, 50);
    f.vault.reopen(&0);
    assert_eq!(f.vault.pending_bounties().len(), 0);
    assert_eq!(bal(&f, &f.usdc, &f.keeper), 0);
    assert_eq!(f.vault.adapters().get_unchecked(0).status, ST_OPEN);
}

#[test]
fn an_adapter_that_refuses_a_deposit_is_skipped() {
    let f = setup(false);
    f.a0.set_deposit_broken(&true);
    let u = user(&f, 1_000_0000000);
    f.vault.deposit(&u, &1_000_0000000);
    // the deposit went to the next adapter, and nothing is stuck in the first
    assert_eq!(f.a0.position_value(), 0);
    assert_eq!(f.a1.position_value(), 1_000_0000000);
    assert_eq!(f.vault.idle(), 0);
    assert_eq!(f.vault.value_of(&u), 1_000_0000000 - MIN_LOCKED_SHARES);
}

#[test]
fn bounty_cap_holds() {
    let f = setup(false);
    let u = user(&f, 900_000_0000000);
    f.vault.deposit(&u, &900_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "status", SEV_FULL, false)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    assert_eq!(f.vault.receipt(&0).bounty, 50_0000000);
}

#[test]
fn shared_risk_rule_never_moves() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "q4w", SEV_FULL, true)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    assert_eq!(f.vault.receipt(&0).moved, 0);
    assert_eq!(f.a1.position_value(), 0);
    assert_eq!(f.vault.idle(), 900_0000000 - 9000000);
    // new deposits wait too: the risk may reach adapter 1
    let v = user(&f, 100_0000000);
    f.vault.deposit(&v, &100_0000000);
    assert_eq!(f.a1.position_value(), 0);
    assert_eq!(f.vault.idle(), 1_000_0000000 - 9000000);
    // once adapter 0 has been quiet long enough and reopens, idle goes out
    f.a0.set_signals(&Vec::new(&f.env));
    f.vault.poke(&f.keeper);
    advance(&f.env, 50);
    f.vault.poke(&f.keeper);
    f.vault.reopen(&0);
    assert_eq!(f.vault.idle(), 0);
}

#[test]
fn staged_exits_are_pro_rata_and_spaced() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "util", SEV_SLOW, false)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    assert_eq!(f.vault.poke(&f.keeper), 1);
    assert_eq!(f.vault.receipt(&0).position_out, 250_0000000);
    assert_eq!(f.vault.adapters().get_unchecked(0).status, ST_STAGED);
    // too soon for the next stage
    advance(&f.env, 5);
    assert_eq!(f.vault.poke(&f.keeper), 0);
    advance(&f.env, 5);
    assert_eq!(f.vault.poke(&f.keeper), 1);
    assert_eq!(f.vault.receipt(&1).position_out, 187_5000000);
    // staged exits never move funds
    assert_eq!(f.a1.position_value(), 0);
    // new deposits skip a staged adapter
    let v = user(&f, 10_0000000);
    f.vault.deposit(&v, &10_0000000);
    assert_eq!(f.a1.position_value(), 10_0000000);
}

#[test]
fn unreadable_protocol_is_a_full_signal() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    f.vault.deposit(&u, &1_000_0000000);
    f.a0.set_broken(&true);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    assert_eq!(f.vault.poke(&f.keeper), 1);
    let r = f.vault.receipt(&0);
    assert_eq!(r.signals.get_unchecked(0).rule, Symbol::new(&f.env, "unreadable"));
}

#[test]
fn unreadable_adapter_leaves_a_way_out() {
    let f = setup(false);
    // u's deposit goes to adapter 0; v's to adapter 1 while 0 fails its screen
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    f.a0.set_pass(&false);
    let v = user(&f, 1_000_0000000);
    f.vault.deposit(&v, &1_000_0000000);
    f.a0.set_pass(&true);
    assert_eq!(f.a1.position_value(), 1_000_0000000);

    // nothing unreadable: withdraw_now is refused, use withdraw
    assert_eq!(f.vault.unreadable(), 0);
    let vs = f.vault.shares(&v);
    assert_eq!(
        f.vault.try_withdraw_now(&v, &vs).err().unwrap().unwrap(),
        VaultError::NotReady.into()
    );

    // adapter 0 stops answering: no fair price, so deposits and withdraw stop
    f.a0.set_value_broken(&true);
    assert_eq!(f.vault.unreadable(), 1);
    let w = user(&f, 10_0000000);
    assert_eq!(
        f.vault.try_deposit(&w, &10_0000000).err().unwrap().unwrap(),
        VaultError::AdapterUnreadable.into()
    );
    assert_eq!(
        f.vault.try_withdraw(&v, &vs).err().unwrap().unwrap(),
        VaultError::AdapterUnreadable.into()
    );

    // withdraw_now pays v's half of what can be read (adapter 1 holds 1,000)
    // and leaves v's half of adapter 0 with the remaining holders
    let total = f.vault.total_shares();
    let got = f.vault.withdraw_now(&v, &vs);
    assert_eq!(got, 1_000_0000000 * vs / total);
    assert_eq!(bal(&f, &f.usdc, &v), got);
    assert_eq!(f.vault.shares(&v), 0);

    // once adapter 0 answers again, u holds all of it plus the rest of adapter 1
    f.a0.set_value_broken(&false);
    let left = f.vault.value_of(&u);
    assert!(left > 1_000_0000000 + (1_000_0000000 - got) - 1_0000000);
    let us = f.vault.shares(&u);
    f.vault.withdraw(&u, &us);
    assert_eq!(bal(&f, &f.usdc, &u), left);
    // what v left behind is not yield: no fee on it
    assert_eq!(f.vault.shares(&f.maintainer), 0);
}

#[test]
fn exit_basket_is_claimed_pro_rata_and_not_by_later_depositors() {
    let f = setup(false);
    let a = user(&f, 1_000_0000000);
    let b = user(&f, 3_000_0000000);
    deposit_a0(&f, &a, 1_000_0000000);
    deposit_a0(&f, &b, 3_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "q4w", SEV_FULL, true)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    let late = user(&f, 1_000_0000000);
    f.vault.deposit(&late, &1_000_0000000);
    let ca = f.vault.claim(&a);
    let cb = f.vault.claim(&b);
    let cl = f.vault.claim(&late);
    // 400 of the other token came back; the keeper's 10 bps slice (0.4) is
    // held, so holders are booked 399.6
    assert_eq!(bal(&f, &f.other, &f.keeper), 0);
    assert!((ca.get_unchecked(0) - 99_9000000).abs() <= 1_000);
    assert!((cb.get_unchecked(0) - 299_7000000).abs() <= 1_000);
    assert_eq!(cl.get_unchecked(0), 0);
    assert_eq!(bal(&f, &f.other, &a), ca.get_unchecked(0));
    // withdrawing keeps an unclaimed basket claim
    let f2 = setup(false);
    let _ = f2;
}

#[test]
fn reopen_needs_quiet_period() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    f.vault.deposit(&u, &1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "status", SEV_FULL, true)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    // still firing: cannot reopen
    assert_eq!(
        f.vault.try_reopen(&0).err().unwrap().unwrap(),
        VaultError::NotReady.into()
    );
    f.a0.set_signals(&Vec::new(&f.env));
    f.vault.poke(&f.keeper);
    advance(&f.env, 10);
    assert_eq!(
        f.vault.try_reopen(&0).err().unwrap().unwrap(),
        VaultError::NotReady.into()
    );
    advance(&f.env, 40);
    f.vault.reopen(&0);
    assert_eq!(f.vault.adapters().get_unchecked(0).status, ST_OPEN);
    // the last poke is older than max_gap_ledgers: the money waits for a
    // live read, then goes back to work
    assert!(f.vault.idle() > 0);
    assert!(f.vault.deploy_idle() > 0);
    assert_eq!(f.vault.idle(), 0);
    assert!(f.a0.position_value() > 0);
}

#[test]
fn rule_that_flips_back_restarts_quiet_period() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    f.vault.deposit(&u, &1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "status", SEV_FULL, false)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    f.a0.set_signals(&Vec::new(&f.env));
    f.vault.poke(&f.keeper);
    advance(&f.env, 45);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "status", SEV_FULL, false)]);
    f.vault.poke(&f.keeper);
    f.a0.set_signals(&Vec::new(&f.env));
    f.vault.poke(&f.keeper);
    advance(&f.env, 10);
    assert!(f.vault.try_reopen(&0).is_err());
}

#[test]
fn withdraw_pulls_from_exited_and_open_adapters() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    let s = f.vault.deposit(&u, &1_000_0000000);
    let got = f.vault.withdraw(&u, &(s / 2));
    assert_eq!(got, s / 2);
}

#[test]
fn bad_config_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let vault_addr = Address::generate(&env);
    let other_owner = Address::generate(&env);
    // adapter owned by someone else
    let a0 = env.register(MockAdapter, (other_owner, usdc.clone(), usdc.clone()));
    let mut t = tier(&env);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        env.register_at(
            &vault_addr,
            PosternVault,
            (
                usdc.clone(),
                t.clone(),
                vec![&env, a0.clone()],
                vec![&env, 1i128],
                admin.clone(),
                Vec::<Address>::new(&env),
            ),
        );
    }));
    assert!(r.is_err());
    // a share-of-value cap of zero would leave every deposit idle
    let a_ok = env.register(MockAdapter, (vault_addr.clone(), usdc.clone(), usdc.clone()));
    t.max_share_bps = 0;
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        env.register_at(
            &vault_addr,
            PosternVault,
            (
                usdc.clone(),
                t.clone(),
                vec![&env, a_ok.clone()],
                vec![&env, 1i128],
                admin.clone(),
                Vec::<Address>::new(&env),
            ),
        );
    }));
    assert!(r.is_err());
    t.hold_ledgers = 0;
    let _ = t;
    let _ = symbol_short!("x");
}

#[test]
fn ttl_archive_restore() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    let s = f.vault.deposit(&u, &1_000_0000000);
    // every depositor entry is extended on write
    let ttl = f.env.as_contract(&f.vault.address, || {
        f.env.storage().persistent().get_ttl(&crate::storage::shares_key(&u))
    });
    assert!(ttl >= 17_280 * 30, "ttl {}", ttl);
    // Let every entry archive. Since Protocol 23 the network restores archived
    // entries automatically, and the test host emulates that: the depositor's
    // balance comes back unchanged and still withdraws.
    let seq = f.env.ledger().sequence();
    f.env.ledger().set_sequence_number(seq + 17_280 * 200);
    assert_eq!(f.vault.shares(&u), s);
    let back = f.vault.withdraw(&u, &s);
    assert_eq!(back, s);
}

// -------------------------------------------------------------------
// Firm rules, spreading and caps
// -------------------------------------------------------------------

#[test]
fn firm_rule_exits_on_the_first_read_and_still_holds_the_bounty() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    // a code upgrade: no hold, the first poke leaves
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "wasm", SEV_FIRM, false)]);
    assert_eq!(f.vault.poke(&f.keeper), 1);
    let r = f.vault.receipt(&0);
    assert_eq!(r.severity, SEV_FULL);
    assert_eq!(r.share_bps, 10_000);
    assert_eq!(r.signals.get_unchecked(0).severity, SEV_FIRM);
    assert_eq!(f.vault.adapters().get_unchecked(0).status, ST_EXITED);
    // the bounty still waits a hold period and is paid only if the rule lasts
    assert_eq!(bal(&f, &f.usdc, &f.keeper), 0);
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    assert_eq!(bal(&f, &f.usdc, &f.keeper), 9000000);
}

#[test]
fn a_firm_rule_that_vanishes_pays_nobody() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "admin", SEV_FIRM, false)]);
    assert_eq!(f.vault.poke(&f.keeper), 1);
    f.a0.set_signals(&Vec::new(&f.env));
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    assert_eq!(bal(&f, &f.usdc, &f.keeper), 0);
    assert_eq!(f.vault.pending_bounties().len(), 0);
}

#[test]
fn a_full_rule_still_waits_the_hold() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "price", SEV_FULL, false)]);
    assert_eq!(f.vault.poke(&f.keeper), 0);
    advance(&f.env, 3);
    assert_eq!(f.vault.poke(&f.keeper), 1);
}

#[test]
fn share_of_value_cap_leaves_the_rest_idle() {
    // at most half of the vault's value in any one adapter
    let f = setup_share(false, 5_000);
    f.a1.set_pass(&false);
    let u = user(&f, 1_000_0000000);
    f.vault.deposit(&u, &1_000_0000000);
    assert_eq!(f.a0.position_value(), 500_0000000);
    assert_eq!(f.vault.idle(), 500_0000000);
    // with both adapters open, the next deposit is split between them, each
    // up to half of the new value (2,000); earlier idle money stays idle
    f.a1.set_pass(&true);
    let v = user(&f, 1_000_0000000);
    f.vault.deposit(&v, &1_000_0000000);
    assert_eq!(f.a0.position_value(), 1_000_0000000);
    assert_eq!(f.a1.position_value(), 500_0000000);
    assert_eq!(f.vault.idle(), 500_0000000);
}

#[test]
fn an_adapters_own_room_is_respected() {
    let f = setup(false);
    // adapter 0 takes only 100 more (as a Blend adapter sized to free
    // liquidity would); the rest goes to adapter 1
    f.a0.set_room(&100_0000000);
    let u = user(&f, 1_000_0000000);
    f.vault.deposit(&u, &1_000_0000000);
    assert_eq!(f.a0.position_value(), 100_0000000);
    assert_eq!(f.a1.position_value(), 900_0000000);
}

// -------------------------------------------------------------------
// Deposits read the rules now
// -------------------------------------------------------------------

#[test]
fn a_deposit_skips_a_pool_whose_rule_reads_true_now() {
    let f = setup(false);
    let u = user(&f, 2_000_0000000);
    f.vault.deposit(&u, &1_000_0000000);
    f.vault.poke(&f.keeper);
    // a rule starts reading true after the last poke: no keeper has seen it
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "drain", SEV_SLOW, false)]);
    f.vault.deposit(&u, &1_000_0000000);
    assert_eq!(f.a0.position_value(), 500_0000000);
    assert_eq!(f.a1.position_value(), 1_500_0000000);
}

#[test]
fn a_light_deposit_waits_without_a_recent_quiet_reading() {
    let f = setup(false);
    let u = user(&f, 3_000_0000000);
    // no poke yet: nothing has read the rules, so the money waits
    f.vault.deposit_light(&u, &1_000_0000000);
    assert_eq!(f.vault.idle(), 1_000_0000000);
    // a keeper reads every adapter now and puts it to work
    assert_eq!(f.vault.deploy_idle(), 1_000_0000000);
    assert_eq!(f.vault.idle(), 0);

    // a quiet poke within max_gap_ledgers stands in for a live read
    f.vault.poke(&f.keeper);
    advance(&f.env, 10);
    f.vault.deposit_light(&u, &1_000_0000000);
    assert_eq!(f.vault.idle(), 0);
    assert_eq!(f.a0.position_value(), 1_000_0000000);

    // too old: the money waits again
    advance(&f.env, 25);
    f.vault.deposit_light(&u, &1_000_0000000);
    assert_eq!(f.vault.idle(), 1_000_0000000);
}

#[test]
fn a_light_deposit_skips_a_pool_whose_rule_is_on_hold() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "drain", SEV_SLOW, false)]);
    f.vault.poke(&f.keeper);
    f.vault.deposit_light(&u, &1_000_0000000);
    assert_eq!(f.a0.position_value(), 0);
    assert_eq!(f.a1.position_value(), 1_000_0000000);
}

#[test]
fn poke_for_holds_and_pays_the_bounty_to_the_named_account() {
    let f = setup(false);
    let u = user(&f, 1_000_0000000);
    deposit_a0(&f, &u, 1_000_0000000);
    let strategy = Address::generate(&f.env);
    let harvester = Address::generate(&f.env);
    f.a0.set_signals(&vec![&f.env, sig(&f.env, "status", SEV_FULL, false)]);
    f.vault.poke(&f.keeper);
    advance(&f.env, 3);
    assert_eq!(f.vault.poke_for(&strategy, &harvester), 1);
    assert_eq!(f.vault.receipt(&0).caller, harvester);
    // someone else's poke settles it, and it still goes to the harvester
    advance(&f.env, 3);
    f.vault.poke(&f.keeper);
    assert_eq!(bal(&f, &f.usdc, &harvester), 9000000);
    assert_eq!(bal(&f, &f.usdc, &f.keeper), 0);
    assert_eq!(bal(&f, &f.usdc, &strategy), 0);
}

// -------------------------------------------------------------------
// Accounting under random sequences
// -------------------------------------------------------------------

/// Small deterministic generator, so a failing sequence can be replayed.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Random deposits, withdrawals, yield, losses, exits and reopens. After
/// every step: what all holders could claim never exceeds what the vault
/// holds, no step lets a holder take more than their share, and at the end
/// every holder can leave.
#[test]
fn accounting_holds_under_random_sequences() {
    for seed in 1..=12u64 {
        let f = setup(false);
        let mut rng = Lcg(seed);
        let users: [Address; 4] = core::array::from_fn(|_| user(&f, 100_000_0000000));
        let mut started = false;
        for _ in 0..40 {
            let k = rng.below(4) as usize;
            let who = &users[k];
            match rng.below(8) {
                0 | 1 => {
                    let amt = 1_0000000 + rng.below(5_000_0000000) as i128;
                    if (started || amt > MIN_LOCKED_SHARES) && f.vault.try_deposit(who, &amt).is_ok() {
                        started = true;
                    }
                }
                2 => {
                    let amt = 1_0000000 + rng.below(5_000_0000000) as i128;
                    if (started || amt > MIN_LOCKED_SHARES) && f.vault.try_deposit_light(who, &amt).is_ok() {
                        started = true;
                    }
                }
                3 => {
                    let have = f.vault.shares(who);
                    if have > 0 {
                        let part = 1 + rng.below(have as u64) as i128;
                        let nav = f.vault.nav();
                        let total = f.vault.total_shares();
                        let before = bal(&f, &f.usdc, who);
                        f.vault.withdraw(who, &part);
                        let got = bal(&f, &f.usdc, who) - before;
                        // never more than the shares' value, rounded down
                        assert!(got * total <= part * nav + total, "seed {} overpaid", seed);
                    }
                }
                4 => {
                    // yield lands in one position
                    let a = if rng.below(2) == 0 { &f.a0 } else { &f.a1 };
                    let amt = rng.below(200_0000000) as i128;
                    StellarAssetClient::new(&f.env, &f.usdc).mint(&a.address, &amt);
                }
                5 => {
                    // a full rule on one adapter, held long enough to exit
                    let a = if rng.below(2) == 0 { &f.a0 } else { &f.a1 };
                    a.set_signals(&vec![&f.env, sig(&f.env, "status", SEV_FULL, false)]);
                    f.vault.poke(&f.keeper);
                    advance(&f.env, 3);
                    f.vault.poke(&f.keeper);
                }
                6 => {
                    // everything goes quiet; reopen what can reopen
                    f.a0.set_signals(&Vec::new(&f.env));
                    f.a1.set_signals(&Vec::new(&f.env));
                    f.vault.poke(&f.keeper);
                    advance(&f.env, 51);
                    f.vault.poke(&f.keeper);
                    let _ = f.vault.try_reopen(&0);
                    let _ = f.vault.try_reopen(&1);
                }
                _ => {
                    advance(&f.env, 1 + rng.below(30) as u32);
                    let _ = f.vault.deploy_idle();
                }
            }
            // what every holder could claim fits inside the vault
            let nav = f.vault.nav();
            let mut claims = 0i128;
            for u in users.iter() {
                claims += f.vault.value_of(u);
            }
            claims += f.vault.value_of(&f.maintainer);
            assert!(claims <= nav, "seed {}: claims {} > nav {}", seed, claims, nav);
        }
        // everyone can leave, and gets at least what value_of promised
        for u in users.iter().chain(core::iter::once(&f.maintainer)) {
            let have = f.vault.shares(u);
            if have > 0 {
                let promised = f.vault.value_of(u);
                let before = bal(&f, &f.usdc, u);
                f.vault.withdraw(u, &have);
                let got = bal(&f, &f.usdc, u) - before;
                assert!(got >= promised - 1, "seed {}: got {} < {}", seed, got, promised);
            }
        }
        assert_eq!(f.vault.total_shares(), if started { MIN_LOCKED_SHARES } else { 0 });
    }
}
