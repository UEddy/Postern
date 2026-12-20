#![cfg(test)]
//! The strategy on a Postern vault that holds a real Blend v2 pool (vendored
//! Wasm). With `--features mainnet-wasm`, also under DeFindex's real mainnet
//! vault Wasm.

extern crate std;

use crate::{PosternStrategy, PosternStrategyClient, StrategyError};
use postern_adapter_blend::{BlendAdapter, BlendParams};
use postern_testkit::{self as kit, ONE};
use postern_vault::{PosternVault, PosternVaultClient, Tier, ST_EXITED};
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, IntoVal, Symbol, Val, Vec,
};

pub struct W<'a> {
    pub env: Env,
    pub admin: Address,
    pub usdc: Address,
    pub blend: kit::Blend<'a>,
    pub pool: Address,
    pub vault: PosternVaultClient<'a>,
    pub strategy: PosternStrategyClient<'a>,
}

pub fn world<'a>() -> W<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();
    env.ledger().set_sequence_number(100);
    env.ledger().set_timestamp(1_700_000_000);
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let xlm = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let blend = kit::deploy_blend(&env, &admin, &usdc);
    let oracle = kit::oracle(&env, &admin, &usdc, &xlm);
    let pool = kit::usdc_xlm_pool(&env, &blend, &admin, &oracle.address, &usdc, &xlm);

    let vault = Address::generate(&env);
    let adapter = env.register(
        BlendAdapter,
        (
            vault.clone(),
            pool.clone(),
            usdc.clone(),
            blend.backstop.address.clone(),
            BlendParams {
                q4w_slow_bps: 1_000,
                q4w_full_bps: 2_500,
                util_slow_bps: 9_000,
                price_full_bps: 1_500,
                ref_interval: 3_600,
                ref_max_move_bps: 200,
                watch: vec![&env, xlm.clone()],
                max_oracle_age: 900,
                allow: vec![&env, xlm.clone(), usdc.clone()],
                exposure_bps: 500,
                price_firm_bps: 0,
                cover_bps: 0,
                cover_slow_bps: 0,
                cover_full_bps: 0,
                drain_slow_bps: 0,
                drain_full_bps: 0,
                backstop_min_bps: 0,
                code_allow: Vec::new(&env),
            },
        ),
    );
    env.register_at(
        &vault,
        PosternVault,
        (
            usdc.clone(),
            Tier {
                name: Symbol::new(&env, "conservative"),
                hold_ledgers: 3,
                max_gap_ledgers: 60,
                reopen_ledgers: 100,
                stage_bps: 2_500,
                stage_interval: 10,
                bounty_bps: 10,
                bounty_cap: 25 * ONE,
                fee_bps: 1_000,
                move_on_exit: false,
                max_share_bps: 10_000,
            },
            vec![&env, adapter],
            vec![&env, 1_000_000 * ONE],
            admin.clone(),
            Vec::<Address>::new(&env),
        ),
    );
    let init: Vec<Val> = vec![&env, vault.into_val(&env)];
    let strategy = env.register(PosternStrategy, (usdc.clone(), init));
    // a keeper's regular check: deposits through DeFindex go out on the
    // last recent reading of the rules
    PosternVaultClient::new(&env, &vault).poke(&admin);
    W {
        vault: PosternVaultClient::new(&env, &vault),
        strategy: PosternStrategyClient::new(&env, &strategy),
        admin,
        usdc,
        blend,
        pool,
        env,
    }
}

pub fn mint(w: &W, amount: i128) -> Address {
    let u = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.usdc).mint(&u, &amount);
    u
}

pub fn advance(w: &W, ledgers: u32) {
    let s = w.env.ledger().sequence();
    let t = w.env.ledger().timestamp();
    w.env.ledger().set_sequence_number(s + ledgers);
    w.env.ledger().set_timestamp(t + 5 * ledgers as u64);
}

/// Queue 30% of the pool's backstop, then let a keeper harvest twice: the
/// exit layer leaves Blend.
pub fn backstop_run_and_exit(w: &W, keeper: &Address) {
    w.blend.backstop.queue_withdrawal(&w.admin, &w.pool, &(15_000 * ONE));
    w.strategy.harvest(keeper, &None);
    advance(w, 3);
    w.strategy.harvest(keeper, &None);
    assert_eq!(w.vault.adapters().get_unchecked(0).status, ST_EXITED);
}

#[test]
fn deposit_goes_through_postern_into_blend_and_balance_is_in_underlying() {
    let w = world();
    let d = mint(&w, 1_000 * ONE);
    let bal = w.strategy.deposit(&(1_000 * ONE), &d);
    // Postern locks 1,000 units of the very first deposit
    assert!((bal - 1_000 * ONE).abs() <= 2_000, "balance {}", bal);
    assert_eq!(w.strategy.balance(&d), bal);
    assert!(w.vault.adapters().get_unchecked(0).value > 999 * ONE);
    assert_eq!(w.vault.idle(), 0);
}

#[test]
fn withdraw_part_then_all() {
    let w = world();
    let d = mint(&w, 1_000 * ONE);
    w.strategy.deposit(&(1_000 * ONE), &d);
    let to = Address::generate(&w.env);
    let left = w.strategy.withdraw(&(400 * ONE), &d, &to);
    let got = TokenClient::new(&w.env, &w.usdc).balance(&to);
    assert!((400 * ONE - 2..=400 * ONE + 2).contains(&got), "got {}", got);
    assert!((left - 600 * ONE).abs() <= 2_000, "left {}", left);
    let rest = w.strategy.balance(&d);
    assert_eq!(w.strategy.withdraw(&rest, &d, &to), 0);
    assert_eq!(w.strategy.balance(&d), 0);
}

#[test]
fn depositors_are_kept_apart() {
    let w = world();
    let a = mint(&w, 1_000 * ONE);
    let b = mint(&w, 500 * ONE);
    w.strategy.deposit(&(1_000 * ONE), &a);
    w.strategy.deposit(&(500 * ONE), &b);
    assert!((w.strategy.balance(&b) - 500 * ONE).abs() <= 2);
    assert_eq!(
        w.strategy.try_withdraw(&(600 * ONE), &b, &b),
        Err(Ok(StrategyError::InsufficientBalance))
    );
}

#[test]
fn rejects_zero_and_negative() {
    let w = world();
    let d = mint(&w, 10 * ONE);
    assert_eq!(
        w.strategy.try_deposit(&0, &d),
        Err(Ok(StrategyError::OnlyPositiveAmountAllowed))
    );
    assert_eq!(
        w.strategy.try_withdraw(&-1, &d, &d),
        Err(Ok(StrategyError::OnlyPositiveAmountAllowed))
    );
}

#[test]
fn constructor_refuses_a_vault_for_another_asset() {
    let w = world();
    let other = w.env.register_stellar_asset_contract_v2(w.admin.clone()).address();
    let init: Vec<Val> = vec![&w.env, w.vault.address.into_val(&w.env)];
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        w.env.register(PosternStrategy, (other.clone(), init.clone()));
    }));
    assert!(r.is_err());
}

#[test]
fn harvest_triggers_the_exit_and_pays_the_keeper_bounty() {
    let w = world();
    let d = mint(&w, 1_000 * ONE);
    w.strategy.deposit(&(1_000 * ONE), &d);
    let keeper = Address::generate(&w.env);
    backstop_run_and_exit(&w, &keeper);
    // the bounty is held until the rule has lasted a hold period more
    assert_eq!(TokenClient::new(&w.env, &w.usdc).balance(&keeper), 0);
    advance(&w, 3);
    w.strategy.harvest(&keeper, &None);
    let bounty = TokenClient::new(&w.env, &w.usdc).balance(&keeper);
    assert!(bounty > 0 && bounty <= 25 * ONE, "bounty {}", bounty);
    assert_eq!(TokenClient::new(&w.env, &w.usdc).balance(&w.strategy.address), 0);
    assert_eq!(w.vault.receipt_count(), 1);
}

#[test]
fn the_bounty_goes_to_the_harvester_who_made_the_exit() {
    let w = world();
    let d = mint(&w, 1_000 * ONE);
    w.strategy.deposit(&(1_000 * ONE), &d);
    let first = Address::generate(&w.env);
    let later = Address::generate(&w.env);
    backstop_run_and_exit(&w, &first);
    // a different harvester settles it; the one who made the exit is paid
    advance(&w, 3);
    w.strategy.harvest(&later, &None);
    let t = TokenClient::new(&w.env, &w.usdc);
    assert!(t.balance(&first) > 0);
    assert_eq!(t.balance(&later), 0);
    assert_eq!(t.balance(&w.strategy.address), 0);
}

#[test]
fn without_a_recent_reading_a_deposit_waits_in_postern() {
    let w = world();
    advance(&w, 61);
    let d = mint(&w, 1_000 * ONE);
    w.strategy.deposit(&(1_000 * ONE), &d);
    assert_eq!(w.vault.idle(), 1_000 * ONE);
    // a keeper reads the rules and puts it to work
    w.vault.deploy_idle();
    assert_eq!(w.vault.idle(), 0);
}

#[test]
fn while_exited_the_strategy_still_pays_out_in_full() {
    let w = world();
    let d = mint(&w, 1_000 * ONE);
    w.strategy.deposit(&(1_000 * ONE), &d);
    backstop_run_and_exit(&w, &Address::generate(&w.env));
    // money now waits in Postern, out of Blend
    assert!(w.vault.idle() > 990 * ONE);
    let bal = w.strategy.balance(&d);
    let to = Address::generate(&w.env);
    assert_eq!(w.strategy.withdraw(&bal, &d, &to), 0);
    let got = TokenClient::new(&w.env, &w.usdc).balance(&to);
    assert!(got >= bal - 2, "got {} of {}", got, bal);
}

#[test]
fn deposits_after_an_exit_wait_in_postern() {
    let w = world();
    let d = mint(&w, 2_000 * ONE);
    w.strategy.deposit(&(1_000 * ONE), &d);
    backstop_run_and_exit(&w, &Address::generate(&w.env));
    let idle = w.vault.idle();
    w.strategy.deposit(&(500 * ONE), &d);
    assert_eq!(w.vault.idle(), idle + 500 * ONE);
}

#[cfg(feature = "mainnet-wasm")]
mod defindex;
