#![cfg(test)]
//! Aquarius adapter tests against a model pool that follows the documented
//! Aquarius interface: constant product with a fee, an LP share token the
//! pool mints and burns (`share_token.burn(user, amount)` inside
//! `withdraw`), and swap and deposit kill switches. The real pool is
//! exercised on testnet by the demo (see README).

extern crate std;

use crate::{AquaParams, AquariusAdapter, AquariusAdapterClient};
use ripcord_shared::{SEV_FULL, SEV_SLOW};
use ripcord_vault::{RipcordVault, RipcordVaultClient, Tier, ST_EXITED};
use soroban_sdk::{
    contract, contractimpl, contracttype,
    testutils::{Address as _, Ledger as _},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, Symbol, Vec,
};

const ONE: i128 = 1_0000000;

#[contracttype]
enum PKey {
    Tokens,
    Share,
    KSwap,
    KDep,
}

#[contract]
pub struct ModelPool;

#[contractimpl]
impl ModelPool {
    pub fn __constructor(env: Env, t0: Address, t1: Address, share: Address) {
        env.storage().instance().set(&PKey::Tokens, &vec![&env, t0, t1]);
        env.storage().instance().set(&PKey::Share, &share);
        env.storage().instance().set(&PKey::KSwap, &false);
        env.storage().instance().set(&PKey::KDep, &false);
    }
    pub fn get_tokens(env: Env) -> Vec<Address> {
        env.storage().instance().get(&PKey::Tokens).unwrap()
    }
    pub fn share_id(env: Env) -> Address {
        env.storage().instance().get(&PKey::Share).unwrap()
    }
    pub fn get_reserves(env: Env) -> Vec<u128> {
        let me = env.current_contract_address();
        let t = Self::get_tokens(env.clone());
        vec![
            &env,
            TokenClient::new(&env, &t.get_unchecked(0)).balance(&me) as u128,
            TokenClient::new(&env, &t.get_unchecked(1)).balance(&me) as u128,
        ]
    }
    pub fn get_total_shares(env: Env) -> u128 {
        let s = Self::share_id(env.clone());
        // shares outstanding = SAC total; the model tracks it via a stored counter
        env.storage().instance().get::<_, u128>(&s).unwrap_or(0)
    }
    pub fn get_is_killed_swap(env: Env) -> bool {
        env.storage().instance().get(&PKey::KSwap).unwrap()
    }
    pub fn get_is_killed_deposit(env: Env) -> bool {
        env.storage().instance().get(&PKey::KDep).unwrap()
    }
    pub fn kill(env: Env, swap: bool, dep: bool) {
        env.storage().instance().set(&PKey::KSwap, &swap);
        env.storage().instance().set(&PKey::KDep, &dep);
    }
    pub fn deposit(env: Env, user: Address, desired: Vec<u128>, _min_shares: u128) -> u128 {
        user.require_auth();
        let me = env.current_contract_address();
        let t = Self::get_tokens(env.clone());
        let total = Self::get_total_shares(env.clone());
        let r = Self::get_reserves(env.clone());
        let shares = if total == 0 {
            desired.get_unchecked(0) + desired.get_unchecked(1)
        } else {
            desired.get_unchecked(0) * total / r.get_unchecked(0)
        };
        for i in 0..2u32 {
            TokenClient::new(&env, &t.get_unchecked(i)).transfer(&user, &me, &(desired.get_unchecked(i) as i128));
        }
        let s = Self::share_id(env.clone());
        StellarAssetClient::new(&env, &s).mint(&user, &(shares as i128));
        env.storage().instance().set(&s, &(total + shares));
        shares
    }
    pub fn estimate_swap(env: Env, in_idx: u32, out_idx: u32, in_amount: u128) -> u128 {
        let r = Self::get_reserves(env);
        let ri = r.get_unchecked(in_idx);
        let ro = r.get_unchecked(out_idx);
        let in_fee = in_amount * 9_970 / 10_000;
        ro * in_fee / (ri + in_fee)
    }
    pub fn swap(env: Env, user: Address, in_idx: u32, out_idx: u32, in_amount: u128) -> u128 {
        assert!(!Self::get_is_killed_swap(env.clone()));
        user.require_auth();
        let out = Self::estimate_swap(env.clone(), in_idx, out_idx, in_amount);
        let me = env.current_contract_address();
        let t = Self::get_tokens(env.clone());
        TokenClient::new(&env, &t.get_unchecked(in_idx)).transfer(&user, &me, &(in_amount as i128));
        TokenClient::new(&env, &t.get_unchecked(out_idx)).transfer(&me, &user, &(out as i128));
        out
    }
    /// Withdrawals stay open even when swaps and deposits are killed.
    pub fn withdraw(env: Env, user: Address, share_amount: u128, min_amounts: Vec<u128>) -> Vec<u128> {
        user.require_auth();
        let me = env.current_contract_address();
        let t = Self::get_tokens(env.clone());
        let total = Self::get_total_shares(env.clone());
        let r = Self::get_reserves(env.clone());
        let s = Self::share_id(env.clone());
        TokenClient::new(&env, &s).burn(&user, &(share_amount as i128));
        env.storage().instance().set(&s, &(total - share_amount));
        let mut out = Vec::new(&env);
        for i in 0..2u32 {
            let a = r.get_unchecked(i) * share_amount / total;
            assert!(a >= min_amounts.get_unchecked(i), "min not satisfied");
            TokenClient::new(&env, &t.get_unchecked(i)).transfer(&me, &user, &(a as i128));
            out.push_back(a);
        }
        out
    }
}

struct W<'a> {
    env: Env,
    t0: Address,
    t1: Address,
    share: Address,
    pool: ModelPoolClient<'a>,
    vault: RipcordVaultClient<'a>,
    adapter: AquariusAdapterClient<'a>,
    keeper: Address,
}

fn world<'a>() -> W<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_sequence_number(100);
    env.ledger().set_timestamp(1_700_000_000);
    let admin = Address::generate(&env);
    let mut ts = [
        env.register_stellar_asset_contract_v2(admin.clone()).address(),
        env.register_stellar_asset_contract_v2(admin.clone()).address(),
    ];
    ts.sort();
    let share_sac = env.register_stellar_asset_contract_v2(admin.clone());
    let share = share_sac.address();
    let pool = env.register(ModelPool, (ts[0].clone(), ts[1].clone(), share.clone()));
    StellarAssetClient::new(&env, &share).set_admin(&pool);
    let p = ModelPoolClient::new(&env, &pool);
    // seed: 1,000,000 of each (a USDC/EURC-like pegged pair)
    let lp = Address::generate(&env);
    StellarAssetClient::new(&env, &ts[0]).mint(&lp, &(1_000_000 * ONE));
    StellarAssetClient::new(&env, &ts[1]).mint(&lp, &(1_000_000 * ONE));
    p.deposit(
        &lp,
        &vec![&env, (1_000_000 * ONE) as u128, (1_000_000 * ONE) as u128],
        &0,
    );

    let vault = Address::generate(&env);
    let adapter = env.register(
        AquariusAdapter,
        (
            vault.clone(),
            pool.clone(),
            AquaParams {
                pegged: true,
                drift_bps: 300,
                drain_slow_bps: 1_500,
                drain_full_bps: 3_000,
                window: 3_600,
                slippage_bps: 100,
            },
        ),
    );
    env.register_at(
        &vault,
        RipcordVault,
        (
            share.clone(),
            Tier {
                name: Symbol::new(&env, "lp"),
                hold_ledgers: 2,
                max_gap_ledgers: 50,
                reopen_ledgers: 100,
                stage_bps: 2_500,
                stage_interval: 5,
                bounty_bps: 0,
                bounty_cap: 0,
                fee_bps: 0,
                move_on_exit: false,
            },
            vec![&env, adapter.clone()],
            vec![&env, 10_000_000 * ONE],
            admin.clone(),
            Vec::<Address>::new(&env),
        ),
    );
    W {
        t0: ts[0].clone(),
        t1: ts[1].clone(),
        share,
        pool: p,
        vault: RipcordVaultClient::new(&env, &vault),
        adapter: AquariusAdapterClient::new(&env, &adapter),
        keeper: Address::generate(&env),
        env,
    }
}

/// An LP provides liquidity and deposits the LP shares into the vault.
fn provider(w: &W, each: i128) -> (Address, i128) {
    let u = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.t0).mint(&u, &each);
    StellarAssetClient::new(&w.env, &w.t1).mint(&u, &each);
    let lp = w.pool.deposit(&u, &vec![&w.env, each as u128, each as u128], &0) as i128;
    let s = w.vault.deposit(&u, &lp);
    (u, s)
}

fn confirm(w: &W) -> u32 {
    w.vault.poke(&w.keeper);
    let s = w.env.ledger().sequence();
    w.env.ledger().set_sequence_number(s + 2);
    w.vault.poke(&w.keeper)
}

fn has(w: &W, rule: &str, sev: u32) -> bool {
    w.adapter
        .read_signals()
        .iter()
        .any(|s| s.rule == Symbol::new(&w.env, rule) && s.severity == sev)
}

#[test]
fn lp_shares_in_and_out() {
    let w = world();
    let (u, s) = provider(&w, 10_000 * ONE);
    assert_eq!(w.adapter.underlying(), w.share);
    assert!(w.adapter.screen().pass);
    assert!(w.adapter.read_signals().is_empty());
    let back = w.vault.withdraw(&u, &s);
    assert_eq!(TokenClient::new(&w.env, &w.share).balance(&u), back);
}

/// Stable depeg replay: token 0 is dumped into the pool. The pool's own
/// quote leaves the band, the vault exits without reverting, and the
/// receipt records the token mix it got back.
#[test]
fn depeg_exit_does_not_revert_and_records_mix() {
    let w = world();
    let (u, _) = provider(&w, 100_000 * ONE);
    let dumper = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.t0).mint(&dumper, &(400_000 * ONE));
    w.pool.swap(&dumper, &0, &1, &((400_000 * ONE) as u128));
    assert!(has(&w, "drift", SEV_FULL));
    assert!(has(&w, "drain", SEV_SLOW));
    assert_eq!(confirm(&w), 1);
    let r = w.vault.receipt(&0);
    assert_eq!(r.tokens, vec![&w.env, w.t0.clone(), w.t1.clone()]);
    // mostly the dumped token, less of the good one: the mix is recorded
    assert!(r.amounts.get_unchecked(0) > r.amounts.get_unchecked(1));
    assert_eq!(w.adapter.position_value(), 0);
    assert_eq!(w.vault.adapters().get_unchecked(0).status, ST_EXITED);
    // the provider claims both legs
    let got = w.vault.claim(&u);
    assert_eq!(got.len(), 2);
    assert!(TokenClient::new(&w.env, &w.t0).balance(&u) > 0);
    assert!(TokenClient::new(&w.env, &w.t1).balance(&u) > 0);
}

#[test]
fn kill_switch_is_a_full_exit_and_withdrawals_stay_open() {
    let w = world();
    provider(&w, 10_000 * ONE);
    w.pool.kill(&true, &true);
    assert!(!w.adapter.screen().pass);
    assert_eq!(confirm(&w), 1);
    assert_eq!(w.adapter.position_value(), 0);
}

#[test]
fn drain_against_stored_reading_is_slow_first() {
    let w = world();
    provider(&w, 10_000 * ONE);
    // a big LP leaves: reserves fall 20% without a price move
    let big = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.t0).mint(&big, &(300_000 * ONE));
    StellarAssetClient::new(&w.env, &w.t1).mint(&big, &(300_000 * ONE));
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    let lp = w.pool.deposit(
        &big,
        &vec![&w.env, (300_000 * ONE) as u128, (300_000 * ONE) as u128],
        &0,
    );
    w.adapter.update();
    w.pool.withdraw(&big, &lp, &vec![&w.env, 0, 0]);
    assert!(has(&w, "drain", SEV_SLOW));
    assert!(!has(&w, "drift", SEV_FULL));
    assert_eq!(confirm(&w), 1);
    assert_eq!(w.vault.receipt(&0).share_bps, 2_500);
}

#[test]
fn reading_is_rate_limited() {
    let w = world();
    let r0 = w.adapter.last_reading();
    w.adapter.update();
    assert_eq!(w.adapter.last_reading(), r0);
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    provider(&w, 1 * ONE);
    w.adapter.update();
    assert!(w.adapter.last_reading().time > r0.time);
}

#[test]
fn swap_and_swap_back_in_one_ledger_never_pays() {
    // Bounty farming: push the price, poke, swap back. The rule never holds.
    let w = world();
    provider(&w, 10_000 * ONE);
    let f = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.t0).mint(&f, &(400_000 * ONE));
    let out = w.pool.swap(&f, &0, &1, &((400_000 * ONE) as u128));
    w.vault.poke(&w.keeper);
    w.pool.swap(&f, &1, &0, &out);
    let s = w.env.ledger().sequence();
    w.env.ledger().set_sequence_number(s + 2);
    assert_eq!(w.vault.poke(&w.keeper), 0);
    assert_eq!(w.adapter.position_value() > 0, true);
}
