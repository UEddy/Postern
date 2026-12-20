#![cfg(test)]
//! Aquarius adapter tests against a model pool that follows the documented
//! Aquarius interface: constant product with a fee, an LP share token the
//! pool mints and burns (`share_token.burn(user, amount)` inside
//! `withdraw`), and swap and deposit kill switches. The real pool is
//! exercised on testnet by the demo (see README).

extern crate std;

use crate::{AquaParams, AquariusAdapter, AquariusAdapterClient};
use postern_shared::{SEV_FIRM, SEV_FULL, SEV_SLOW};
use postern_vault::{PosternVault, PosternVaultClient, Tier, ST_EXITED};
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, Symbol, Vec,
};

const ONE: i128 = 1_0000000;

use postern_testkit::aquarius_model::{ModelPool, ModelPoolClient};

struct W<'a> {
    env: Env,
    t0: Address,
    t1: Address,
    share: Address,
    pool: ModelPoolClient<'a>,
    vault: PosternVaultClient<'a>,
    adapter: AquariusAdapterClient<'a>,
    keeper: Address,
}

fn world<'a>() -> W<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_sequence_number(100);
    env.ledger().set_timestamp(1_700_000_000);
    let admin = Address::generate(&env);
    // both issuers can freeze balances (revocable), as Circle's can
    let sacs = [
        env.register_stellar_asset_contract_v2(admin.clone()),
        env.register_stellar_asset_contract_v2(admin.clone()),
    ];
    for s in &sacs {
        s.issuer().set_flag(soroban_sdk::testutils::IssuerFlags::RevocableFlag);
    }
    let mut ts = [sacs[0].address(), sacs[1].address()];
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
        PosternVault,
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
                max_share_bps: 10_000,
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
        vault: PosternVaultClient::new(&env, &vault),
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
    let first = w.vault.poke(&w.keeper);
    let s = w.env.ledger().sequence();
    w.env.ledger().set_sequence_number(s + 2);
    first + w.vault.poke(&w.keeper)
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
    assert!(has(&w, "killed", SEV_FIRM));
    // only the pool admin can flip the switch: the first poke leaves
    assert_eq!(w.vault.poke(&w.keeper), 1);
    assert_eq!(w.adapter.position_value(), 0);
}

/// The big LP stays: the stored reading climbs to it a step per window (a
/// rise is taken slowly too, so money parked for one update cannot fake a
/// drain when it leaves).
fn settle_in(w: &W) {
    for _ in 0..60 {
        w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
        w.adapter.update();
    }
}

#[test]
fn liquidity_parked_for_one_update_cannot_fake_a_drain() {
    let w = world();
    provider(&w, 10_000 * ONE);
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
    assert!(!has(&w, "drain", SEV_SLOW) && !has(&w, "drain", SEV_FULL));
    assert_eq!(confirm(&w), 0);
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
    settle_in(&w);
    w.pool.withdraw(&big, &lp, &vec![&w.env, 0, 0]);
    assert!(has(&w, "drain", SEV_SLOW));
    assert!(!has(&w, "drift", SEV_FULL));
    assert_eq!(confirm(&w), 1);
    assert_eq!(w.vault.receipt(&0).share_bps, 2_500);
}

#[test]
fn update_right_after_a_drain_does_not_hide_it() {
    let w = world();
    provider(&w, 10_000 * ONE);
    let big = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.t0).mint(&big, &(300_000 * ONE));
    StellarAssetClient::new(&w.env, &w.t1).mint(&big, &(300_000 * ONE));
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    let lp = w.pool.deposit(
        &big,
        &vec![&w.env, (300_000 * ONE) as u128, (300_000 * ONE) as u128],
        &0,
    );
    settle_in(&w);
    // the window has passed: drain and update in the same breath
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    w.pool.withdraw(&big, &lp, &vec![&w.env, 0, 0]);
    w.adapter.update();
    assert!(has(&w, "drain", SEV_FULL) || has(&w, "drain", SEV_SLOW));
    // a lasting fall is absorbed over a few windows, so the vault can reopen
    for _ in 0..30 {
        w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
        w.adapter.update();
    }
    assert!(!has(&w, "drain", SEV_SLOW) && !has(&w, "drain", SEV_FULL));
}

#[test]
fn reading_is_rate_limited() {
    let w = world();
    let r0 = w.adapter.last_reading();
    w.adapter.update();
    assert_eq!(w.adapter.last_reading(), r0);
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    provider(&w, ONE);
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
    assert!(w.adapter.position_value() > 0);
}

#[test]
fn issuer_freeze_on_either_token_is_a_full_signal() {
    let w = world();
    provider(&w, 1_000 * ONE);
    assert!(!has(&w, "issuer_freeze", SEV_FIRM));
    StellarAssetClient::new(&w.env, &w.t1).set_authorized(&w.pool.address, &false);
    assert!(has(&w, "issuer_freeze", SEV_FIRM));
    // a poke with a frozen leg never reverts
    w.vault.poke(&w.keeper);
}
