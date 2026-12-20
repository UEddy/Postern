#![cfg(test)]
//! Soroswap adapter tests against the real Soroswap factory and pair Wasm,
//! fetched from mainnet by scripts/fetch-mainnet-wasm.sh (hashes in
//! vendor/mainnet.lock).

extern crate std;

use crate::{SoroswapAdapter, SoroswapAdapterClient, SoroswapParams};
use postern_shared::{SEV_FULL, SEV_SLOW};
use postern_vault::{PosternVault, PosternVaultClient, Tier, ST_EXITED};
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, Symbol, Vec,
};

mod factory {
    soroban_sdk::contractimport!(file = "../../vendor/mainnet/soroswap_factory.wasm");
}
mod pair {
    soroban_sdk::contractimport!(file = "../../vendor/mainnet/soroswap_pair.wasm");
}

const ONE: i128 = 1_0000000;

struct W<'a> {
    env: Env,
    t0: Address,
    t1: Address,
    pair: pair::Client<'a>,
    vault: PosternVaultClient<'a>,
    adapter: SoroswapAdapterClient<'a>,
    keeper: Address,
}

fn world<'a>() -> W<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();
    env.ledger().set_sequence_number(100);
    env.ledger().set_timestamp(1_700_000_000);
    let admin = Address::generate(&env);
    let a = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let b = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let f = env.register(factory::WASM, ());
    let fc = factory::Client::new(&env, &f);
    let hash = env.deployer().upload_contract_wasm(pair::WASM);
    fc.initialize(&admin, &hash);
    let pair_addr = fc.create_pair(&a, &b);
    let p = pair::Client::new(&env, &pair_addr);
    let (t0, t1) = (p.token_0(), p.token_1());
    // seed: 1,000,000 token 0 against 200,000 token 1 (price 0.2, like XLM/USDC)
    seed(
        &env,
        &p,
        &t0,
        &t1,
        1_000_000 * ONE,
        200_000 * ONE,
        &Address::generate(&env),
    );

    let vault = Address::generate(&env);
    let adapter = env.register(
        SoroswapAdapter,
        (
            vault.clone(),
            pair_addr.clone(),
            SoroswapParams {
                price_full_bps: 1_500,
                window: 3_600,
                ref_max_move_bps: 200,
                drain_slow_bps: 1_500,
                drain_full_bps: 3_000,
                slippage_bps: 100,
            },
        ),
    );
    env.register_at(
        &vault,
        PosternVault,
        (
            pair_addr.clone(),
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
            admin,
            Vec::<Address>::new(&env),
        ),
    );
    W {
        t0,
        t1,
        pair: p,
        vault: PosternVaultClient::new(&env, &vault),
        adapter: SoroswapAdapterClient::new(&env, &adapter),
        keeper: Address::generate(&env),
        env,
    }
}

fn seed(env: &Env, p: &pair::Client, t0: &Address, t1: &Address, a0: i128, a1: i128, to: &Address) -> i128 {
    StellarAssetClient::new(env, t0).mint(&p.address, &a0);
    StellarAssetClient::new(env, t1).mint(&p.address, &a1);
    p.deposit(to)
}

/// Uniswap V2 swap with Soroswap's 0.3% fee.
fn swap0(w: &W, amount_in: i128) {
    let (r0, r1) = w.pair.get_reserves();
    let out = amount_in * 997 * r1 / (r0 * 1000 + amount_in * 997);
    let who = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.t0).mint(&w.pair.address, &amount_in);
    w.pair.swap(&0, &out, &who);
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

fn provider(w: &W) -> (Address, i128) {
    let u = Address::generate(&w.env);
    let lp = seed(&w.env, &w.pair, &w.t0, &w.t1, 50_000 * ONE, 10_000 * ONE, &u);
    let s = w.vault.deposit(&u, &lp);
    (u, s)
}

#[test]
fn lp_in_and_out_of_a_real_pair() {
    let w = world();
    let (u, s) = provider(&w);
    assert!(w.adapter.screen().pass);
    assert!(w.adapter.read_signals().is_empty());
    let back = w.vault.withdraw(&u, &s);
    assert_eq!(TokenClient::new(&w.env, &w.pair.address).balance(&u), back);
}

#[test]
fn price_crash_exits_with_both_tokens() {
    let w = world();
    let (u, _) = provider(&w);
    swap0(&w, 800_000 * ONE);
    assert!(has(&w, "price", SEV_FULL));
    assert_eq!(confirm(&w), 1);
    let r = w.vault.receipt(&0);
    assert_eq!(r.tokens, vec![&w.env, w.t0.clone(), w.t1.clone()]);
    assert!(r.amounts.get_unchecked(0) > 0 && r.amounts.get_unchecked(1) > 0);
    assert_eq!(w.adapter.position_value(), 0);
    assert_eq!(w.vault.adapters().get_unchecked(0).status, ST_EXITED);
    w.vault.claim(&u);
    assert!(TokenClient::new(&w.env, &w.t1).balance(&u) > 0);
}

/// The big LP stays: the stored reading climbs to it a step per window.
fn settle_in(w: &W) {
    for _ in 0..60 {
        w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
        w.adapter.update();
    }
}

#[test]
fn liquidity_parked_for_one_update_cannot_fake_a_drain() {
    let w = world();
    provider(&w);
    let big = Address::generate(&w.env);
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    let lp = seed(&w.env, &w.pair, &w.t0, &w.t1, 300_000 * ONE, 60_000 * ONE, &big);
    w.adapter.update();
    TokenClient::new(&w.env, &w.pair.address).transfer(&big, &w.pair.address, &lp);
    w.pair.withdraw(&big);
    assert!(!has(&w, "drain", SEV_SLOW) && !has(&w, "drain", SEV_FULL));
    assert_eq!(confirm(&w), 0);
}

#[test]
fn liquidity_leaving_is_a_slow_drain() {
    let w = world();
    provider(&w);
    let big = Address::generate(&w.env);
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    let lp = seed(&w.env, &w.pair, &w.t0, &w.t1, 300_000 * ONE, 60_000 * ONE, &big);
    settle_in(&w);
    TokenClient::new(&w.env, &w.pair.address).transfer(&big, &w.pair.address, &lp);
    w.pair.withdraw(&big);
    assert!(has(&w, "drain", SEV_SLOW));
    assert!(!has(&w, "price", SEV_FULL));
}

#[test]
fn update_right_after_a_drain_does_not_hide_it() {
    let w = world();
    provider(&w);
    let big = Address::generate(&w.env);
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    let lp = seed(&w.env, &w.pair, &w.t0, &w.t1, 300_000 * ONE, 60_000 * ONE, &big);
    settle_in(&w);
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    TokenClient::new(&w.env, &w.pair.address).transfer(&big, &w.pair.address, &lp);
    w.pair.withdraw(&big);
    w.adapter.update();
    assert!(has(&w, "drain", SEV_FULL) || has(&w, "drain", SEV_SLOW));
    for _ in 0..30 {
        w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
        w.adapter.update();
    }
    assert!(!has(&w, "drain", SEV_SLOW) && !has(&w, "drain", SEV_FULL));
}

#[test]
fn reference_moves_slowly() {
    let w = world();
    provider(&w);
    let p0 = w.adapter.last_reading().price;
    swap0(&w, 300_000 * ONE);
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    w.adapter.update();
    let p1 = w.adapter.last_reading().price;
    assert_eq!(p1, p0 - p0 * 200 / 10_000);
}
