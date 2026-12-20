#![cfg(test)]
//! Blend adapter tests against the real Blend v2 contracts. The pool Wasm in
//! vendor/blend has the same SHA-256 as mainnet's Fixed v2.1 pool
//! (a41fc53d...4ec1350e).

extern crate std;

use crate::{pool, BlendAdapter, BlendAdapterClient, BlendParams};
use postern_demo_oracle::{DemoOracle, DemoOracleClient};
use postern_shared::{SEV_FIRM, SEV_FULL, SEV_SLOW};
use postern_vault::{PosternVault, PosternVaultClient, Tier, ST_EXITED, ST_OPEN, ST_STAGED};
use soroban_sdk::{
    contract, contractimpl, symbol_short,
    testutils::{Address as _, BytesN as _, Ledger as _},
    token::{StellarAssetClient, TokenClient},
    vec, Address, BytesN, Env, IntoVal, Map, String, Symbol, Val, Vec,
};

mod backstop {
    soroban_sdk::contractimport!(file = "../../vendor/blend/backstop.wasm");
}
mod emitter {
    soroban_sdk::contractimport!(file = "../../vendor/blend/emitter.wasm");
}
mod pool_factory {
    soroban_sdk::contractimport!(file = "../../vendor/blend/pool_factory.wasm");
}
mod comet {
    soroban_sdk::contractimport!(file = "../../vendor/blend/comet.wasm");
}

const ONE: i128 = 1_0000000;

/// Port of blend-contract-sdk 2.25.0's BlendFixture to soroban-sdk 30.
struct Blend<'a> {
    backstop: backstop::Client<'a>,
    factory: pool_factory::Client<'a>,
    comet: comet::Client<'a>,
}

fn deploy_blend<'a>(env: &Env, deployer: &Address, blnd: &Address, usdc: &Address) -> Blend<'a> {
    env.cost_estimate().budget().reset_unlimited();
    let emitter = env.register(emitter::WASM, ());
    let backstop = Address::generate(env);
    let factory = Address::generate(env);
    let comet = env.register(comet::WASM, ());
    StellarAssetClient::new(env, blnd).mint(deployer, &(1_000 * ONE * 2001));
    StellarAssetClient::new(env, usdc).mint(deployer, &(25 * ONE * 2001));
    let cc = comet::Client::new(env, &comet);
    cc.init(
        deployer,
        &vec![env, blnd.clone(), usdc.clone()],
        &vec![env, 0_8000000, 0_2000000],
        &vec![env, 1_000 * ONE, 25 * ONE],
        &0_0030000,
    );
    cc.join_pool(
        &(199_900 * ONE),
        &vec![env, 1_000 * ONE * 2000, 25 * ONE * 2000],
        deployer,
    );
    StellarAssetClient::new(env, blnd).set_admin(&emitter);
    emitter::Client::new(env, &emitter).initialize(blnd, &backstop, &comet);
    env.register_at(
        &backstop,
        backstop::WASM,
        (
            comet.clone(),
            emitter,
            blnd.clone(),
            usdc.clone(),
            factory.clone(),
            Vec::<(Address, i128)>::new(env),
        ),
    );
    let pool_hash = env.deployer().upload_contract_wasm(pool::WASM);
    env.register_at(
        &factory,
        pool_factory::WASM,
        (pool_factory::PoolInitMeta {
            backstop: backstop.clone(),
            blnd_id: blnd.clone(),
            pool_hash,
        },),
    );
    Blend {
        backstop: backstop::Client::new(env, &backstop),
        factory: pool_factory::Client::new(env, &factory),
        comet: cc,
    }
}

fn reserve_cfg(index: u32, c_factor: u32, l_factor: u32) -> pool::ReserveConfig {
    pool::ReserveConfig {
        decimals: 7,
        c_factor,
        l_factor,
        util: 0_7500000,
        max_util: 0_9500000,
        r_base: 0_0100000,
        r_one: 0_0500000,
        r_two: 0_5000000,
        r_three: 1_5000000,
        reactivity: 0_0000020,
        index,
        supply_cap: 1_000_000_000 * ONE,
        enabled: true,
    }
}

struct World<'a> {
    env: Env,
    admin: Address,
    usdc: Address,
    xlm: Address,
    thin: Address,
    blend: Blend<'a>,
    oracle: DemoOracleClient<'a>,
    bad_oracle: DemoOracleClient<'a>,
}

fn world<'a>() -> World<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_sequence_number(100);
    env.ledger().set_timestamp(1_700_000_000);
    let admin = Address::generate(&env);
    let blnd = env.register_stellar_asset_contract_v2(admin.clone()).address();
    // USDC's issuer can freeze balances (revocable), as Circle's can
    let usdc_sac = env.register_stellar_asset_contract_v2(admin.clone());
    usdc_sac
        .issuer()
        .set_flag(soroban_sdk::testutils::IssuerFlags::RevocableFlag);
    let usdc = usdc_sac.address();
    let xlm = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let thin = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let blend = deploy_blend(&env, &admin, &blnd, &usdc);
    // Oracle that enforces a 900 s max age (like the aggregator in front of
    // Fixed v2.1), and one that does not.
    let oracle = env.register(DemoOracle, (admin.clone(), 7u32, 900u64));
    let bad_oracle = env.register(DemoOracle, (admin.clone(), 7u32, 0u64));
    let w = World {
        oracle: DemoOracleClient::new(&env, &oracle),
        bad_oracle: DemoOracleClient::new(&env, &bad_oracle),
        env,
        admin,
        usdc,
        xlm,
        thin,
        blend,
    };
    for o in [&w.oracle, &w.bad_oracle] {
        o.set_price(&w.usdc, &ONE);
        o.set_price(&w.xlm, &0_3000000);
        o.set_price(&w.thin, &1_0000000);
    }
    w
}

/// A pool with USDC and XLM reserves, and optionally a thin collateral asset.
fn new_pool(w: &World, oracle: &Address, with_thin: bool) -> Address {
    let env = &w.env;
    let pool = w.blend.factory.deploy(
        &w.admin,
        &String::from_str(env, "pool"),
        &BytesN::<32>::random(env),
        oracle,
        &0_1000000,
        &4,
        &ONE,
    );
    let p = pool::Client::new(env, &pool);
    p.queue_set_reserve(&w.usdc, &reserve_cfg(0, 0_9500000, 0_9500000));
    p.set_reserve(&w.usdc);
    p.queue_set_reserve(&w.xlm, &reserve_cfg(1, 0_7500000, 0_7500000));
    p.set_reserve(&w.xlm);
    if with_thin {
        p.queue_set_reserve(&w.thin, &reserve_cfg(2, 0_9000000, 0));
        p.set_reserve(&w.thin);
    }
    w.blend.backstop.deposit(&w.admin, &pool, &(50_000 * ONE));
    p.set_status(&3);
    p.update_status();
    assert_eq!(p.get_config().status, 1);
    // Seed liquidity from a market maker: USDC and XLM supply.
    let mm = Address::generate(env);
    StellarAssetClient::new(env, &w.usdc).mint(&mm, &(100_000 * ONE));
    StellarAssetClient::new(env, &w.xlm).mint(&mm, &(1_000_000 * ONE));
    p.submit(
        &mm,
        &mm,
        &mm,
        &vec![
            env,
            pool::Request {
                address: w.usdc.clone(),
                amount: 100_000 * ONE,
                request_type: 0,
            },
            pool::Request {
                address: w.xlm.clone(),
                amount: 1_000_000 * ONE,
                request_type: 2,
            },
        ],
    );
    pool
}

fn params(w: &World) -> BlendParams {
    BlendParams {
        q4w_slow_bps: 1_000,
        q4w_full_bps: 2_500,
        util_slow_bps: 9_000,
        price_full_bps: 1_500,
        ref_interval: 3_600,
        ref_max_move_bps: 200,
        watch: vec![&w.env, w.xlm.clone()],
        max_oracle_age: 900,
        allow: vec![&w.env, w.xlm.clone(), w.usdc.clone()],
        exposure_bps: 500,
        price_firm_bps: 0,
        cover_bps: 0,
        cover_slow_bps: 0,
        cover_full_bps: 0,
        drain_slow_bps: 0,
        drain_full_bps: 0,
        backstop_min_bps: 0,
        code_allow: Vec::new(&w.env),
    }
}

fn tier(env: &Env, move_on_exit: bool) -> Tier {
    Tier {
        name: Symbol::new(env, "conservative"),
        hold_ledgers: 3,
        max_gap_ledgers: 60,
        reopen_ledgers: 100,
        stage_bps: 2_500,
        stage_interval: 10,
        bounty_bps: 10,
        bounty_cap: 25 * ONE,
        fee_bps: 1_000,
        move_on_exit,
        max_share_bps: 10_000,
    }
}

struct Guarded<'a> {
    vault: PosternVaultClient<'a>,
}

fn guarded<'a>(w: &World, pools: &[Address], move_on_exit: bool) -> Guarded<'a> {
    let env = &w.env;
    let vault = Address::generate(env);
    let mut list = Vec::new(env);
    let mut limits = Vec::new(env);
    for p in pools {
        let a = env.register(
            BlendAdapter,
            (
                vault.clone(),
                p.clone(),
                w.usdc.clone(),
                w.blend.backstop.address.clone(),
                params(w),
            ),
        );
        list.push_back(a);
        limits.push_back(1_000_000 * ONE);
    }
    env.register_at(
        &vault,
        PosternVault,
        (
            w.usdc.clone(),
            tier(env, move_on_exit),
            list,
            limits,
            w.admin.clone(),
            Vec::<Address>::new(env),
        ),
    );
    Guarded {
        vault: PosternVaultClient::new(env, &vault),
    }
}

// Adapter clients are rebuilt from the vault's own list.
fn adapter<'a>(w: &World, g: &Guarded, i: u32) -> BlendAdapterClient<'a> {
    let a = g.vault.adapters().get_unchecked(i).adapter;
    BlendAdapterClient::new(&w.env, &a)
}

fn user(w: &World, amount: i128) -> Address {
    let u = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.usdc).mint(&u, &amount);
    u
}

fn advance(w: &World, ledgers: u32) {
    let s = w.env.ledger().sequence();
    let t = w.env.ledger().timestamp();
    w.env.ledger().set_sequence_number(s + ledgers);
    w.env.ledger().set_timestamp(t + 5 * ledgers as u64);
}

/// Poke, wait out the hold, poke again.
fn confirm(w: &World, g: &Guarded, keeper: &Address) -> u32 {
    let first = g.vault.poke(keeper);
    advance(w, 3);
    first + g.vault.poke(keeper)
}

// -------------------------------------------------------------------

#[test]
fn deposit_supplies_to_blend_and_withdraw_returns_with_interest() {
    let w = world();
    let pool = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, core::slice::from_ref(&pool), true);
    let u = user(&w, 10_000 * ONE);
    let s = g.vault.deposit(&u, &(10_000 * ONE));
    let a = adapter(&w, &g, 0);
    assert!(a.b_tokens() > 0);
    assert!((a.position_value() - 10_000 * ONE).abs() <= 1);
    assert_eq!(g.vault.idle(), 0);
    // a borrower pays interest for a while
    let b = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.xlm).mint(&b, &(500_000 * ONE));
    let p = pool::Client::new(&w.env, &pool);
    p.submit(
        &b,
        &b,
        &b,
        &vec![
            &w.env,
            pool::Request {
                address: w.xlm.clone(),
                amount: 500_000 * ONE,
                request_type: 2,
            },
            pool::Request {
                address: w.usdc.clone(),
                amount: 50_000 * ONE,
                request_type: 4,
            },
        ],
    );
    advance(&w, 17_280 * 30);
    w.oracle.set_price(&w.usdc, &ONE);
    w.oracle.set_price(&w.xlm, &0_3000000);
    p.submit(
        &b,
        &b,
        &b,
        &vec![
            &w.env,
            pool::Request {
                address: w.usdc.clone(),
                amount: 1,
                request_type: 4,
            },
        ],
    );
    let back = g.vault.withdraw(&u, &s);
    assert!(back > 10_000 * ONE - 1_000, "back {}", back);
    assert!(back > s, "interest earned: {}", back - s);
}

#[test]
fn screen_passes_fixed_like_pool() {
    let w = world();
    let pool = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, &[pool], true);
    let s = adapter(&w, &g, 0).screen();
    assert!(s.pass, "{:?}", s.reasons);
}

#[test]
fn screen_fails_oracle_without_max_age() {
    let w = world();
    let pool = new_pool(&w, &w.bad_oracle.address, false);
    let g = guarded(&w, &[pool], true);
    let s = adapter(&w, &g, 0).screen();
    assert!(!s.pass);
    assert!(s.reasons.contains(Symbol::new(&w.env, "oracle_no_max_age")));
}

#[test]
fn screen_fails_thin_collateral_by_measured_exposure() {
    let w = world();
    let pool = new_pool(&w, &w.oracle.address, true);
    let g = guarded(&w, core::slice::from_ref(&pool), true);
    // A little thin collateral is fine...
    let whale = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.thin).mint(&whale, &(1_000_000 * ONE));
    let p = pool::Client::new(&w.env, &pool);
    p.submit(
        &whale,
        &whale,
        &whale,
        &vec![
            &w.env,
            pool::Request {
                address: w.thin.clone(),
                amount: 1_000 * ONE,
                request_type: 2,
            },
        ],
    );
    assert!(adapter(&w, &g, 0).screen().pass);
    // ...a lot of it fails the screen.
    p.submit(
        &whale,
        &whale,
        &whale,
        &vec![
            &w.env,
            pool::Request {
                address: w.thin.clone(),
                amount: 100_000 * ONE,
                request_type: 2,
            },
        ],
    );
    let s = adapter(&w, &g, 0).screen();
    assert!(!s.pass);
    assert!(s.reasons.contains(Symbol::new(&w.env, "thin_collateral")));
}

/// YieldBlox-style replay: an unscreened pool reads a thin asset through an
/// oracle with no max age. The attacker posts a poisoned price for the thin
/// asset and borrows the pool's USDC. The guarded vault never entered that
/// pool, and the attack leaves that pool unable to pay out a withdrawal.
#[test]
fn poisoned_rounds_screen_keeps_funds_out() {
    let w = world();
    let safe = new_pool(&w, &w.oracle.address, false);
    let risky = new_pool(&w, &w.bad_oracle.address, true);
    // risky first, so the vault would use it if the screen let it
    let g = guarded(&w, &[risky.clone(), safe.clone()], true);
    let u = user(&w, 10_000 * ONE);
    g.vault.deposit(&u, &(10_000 * ONE));
    assert_eq!(adapter(&w, &g, 0).position_value(), 0);
    assert!(adapter(&w, &g, 1).position_value() > 0);

    // a supplier in the risky pool, used to test whether it can still pay out
    let probe = user(&w, 10_000 * ONE);
    let rp = pool::Client::new(&w.env, &risky);
    rp.submit(
        &probe,
        &probe,
        &probe,
        &vec![
            &w.env,
            pool::Request {
                address: w.usdc.clone(),
                amount: 10_000 * ONE,
                request_type: 0,
            },
        ],
    );

    // attacker: 1,000 thin tokens, price poisoned 1,000x, borrow everything
    let atk = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.thin).mint(&atk, &(1_000 * ONE));
    w.bad_oracle.set_price(&w.thin, &(1_000 * ONE));
    rp.submit(
        &atk,
        &atk,
        &atk,
        &vec![
            &w.env,
            pool::Request {
                address: w.thin.clone(),
                amount: 1_000 * ONE,
                request_type: 2,
            },
        ],
    );
    let r = rp.get_reserve(&w.usdc);
    let supply = r.data.b_supply * r.data.b_rate / 1_000_000_000_000;
    let liab = r.data.d_supply * r.data.d_rate / 1_000_000_000_000;
    let drain = (supply - liab) * 94 / 100;
    rp.submit(
        &atk,
        &atk,
        &atk,
        &vec![
            &w.env,
            pool::Request {
                address: w.usdc.clone(),
                amount: drain,
                request_type: 4,
            },
        ],
    );
    assert!(TokenClient::new(&w.env, &w.usdc).balance(&atk) >= drain);

    // the pool can no longer pay out 10,000
    let res = rp.try_submit(
        &probe,
        &probe,
        &probe,
        &vec![
            &w.env,
            pool::Request {
                address: w.usdc.clone(),
                amount: 10_000 * ONE,
                request_type: 1,
            },
        ],
    );
    assert!(res.is_err());
    // the guarded depositor gets everything back
    let sh = g.vault.shares(&u);
    let back = g.vault.withdraw(&u, &sh);
    assert!(back >= 10_000 * ONE - 2_000);
}

/// Comet-style backstop run: backstop depositors queue withdrawals. The vault
/// leaves in stages while the queue is above the slow line, then in full, and
/// never moves into another Blend pool (backstops share the Comet LP token).
#[test]
fn backstop_queue_staged_then_full_exit_without_move() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let p2 = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, &[p1.clone(), p2.clone()], true);
    let keeper = Address::generate(&w.env);
    let u = user(&w, 10_000 * ONE);
    g.vault.deposit(&u, &(10_000 * ONE));
    // new money is spread across both screened pools
    let in_p2 = adapter(&w, &g, 1).position_value();
    assert!((in_p2 - 5_000 * ONE).abs() <= 1, "{}", in_p2);

    // queue 15% of the backstop: slow
    w.blend.backstop.queue_withdrawal(&w.admin, &p1, &(7_500 * ONE));
    assert_eq!(confirm(&w, &g, &keeper), 1);
    let r0 = g.vault.receipt(&0);
    assert_eq!(r0.severity, SEV_SLOW);
    assert_eq!(r0.share_bps, 2_500);
    assert!(r0.signals.get_unchecked(0).shared_risk);
    assert_eq!(g.vault.adapters().get_unchecked(0).status, ST_STAGED);

    // queue to 30%: full
    w.blend.backstop.queue_withdrawal(&w.admin, &p1, &(7_500 * ONE));
    advance(&w, 10);
    let mut n = 0;
    for _ in 0..3 {
        n += g.vault.poke(&keeper);
        advance(&w, 3);
    }
    assert!(n >= 1);
    let last = g.vault.receipt(&(g.vault.receipt_count() - 1));
    assert_eq!(last.severity, SEV_FULL);
    assert_eq!(g.vault.adapters().get_unchecked(0).status, ST_EXITED);
    assert!(adapter(&w, &g, 0).position_value() <= 1);
    // shared risk: nothing moved to the second Blend pool
    assert!(adapter(&w, &g, 1).position_value() <= in_p2 + 1);
    assert!(g.vault.idle() > 4_900 * ONE);
    assert!(TokenClient::new(&w.env, &w.usdc).balance(&keeper) > 0);
}

#[test]
fn pool_leaving_active_is_a_full_exit_and_moves() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let p2 = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, &[p1.clone(), p2.clone()], true);
    let keeper = Address::generate(&w.env);
    let u = user(&w, 10_000 * ONE);
    g.vault.deposit(&u, &(10_000 * ONE));
    // a keeper's regular check, all quiet
    g.vault.poke(&keeper);
    // the pool admin puts the pool on ice: only the admin can undo that, so
    // the next poke leaves, with no hold
    pool::Client::new(&w.env, &p1).set_status(&2);
    assert_eq!(g.vault.poke(&keeper), 1);
    let r = g.vault.receipt(&0);
    let s0 = r.signals.get_unchecked(0);
    assert_eq!(s0.rule, Symbol::new(&w.env, "status"));
    assert_eq!(s0.severity, SEV_FIRM);
    assert_eq!(r.severity, SEV_FULL);
    // not a shared-risk rule, and p2 passes the screen: funds moved
    assert!(r.moved > 4_900 * ONE);
    assert!(adapter(&w, &g, 1).position_value() > 9_900 * ONE);
}

#[test]
fn price_jump_beyond_band_exits() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, &[p1], false);
    let keeper = Address::generate(&w.env);
    let u = user(&w, 5_000 * ONE);
    g.vault.deposit(&u, &(5_000 * ONE));
    // a one-ledger spike that is reverted does nothing
    w.oracle.set_price(&w.xlm, &0_4000000);
    g.vault.poke(&keeper);
    w.oracle.set_price(&w.xlm, &0_3000000);
    advance(&w, 3);
    assert_eq!(g.vault.poke(&keeper), 0);
    // a jump that holds does
    w.oracle.set_price(&w.xlm, &0_4000000);
    g.vault.poke(&keeper);
    advance(&w, 3);
    w.oracle.set_price(&w.xlm, &0_4000000);
    assert_eq!(g.vault.poke(&keeper), 1);
    assert_eq!(
        g.vault.receipt(&0).signals.get_unchecked(0).rule,
        Symbol::new(&w.env, "price")
    );
}

#[test]
fn reference_is_rate_limited_and_caller_supplies_nothing() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, &[p1], false);
    let a = adapter(&w, &g, 0);
    let r0 = a.reference(&w.xlm).unwrap();
    // too soon: no move
    w.oracle.set_price(&w.xlm, &0_6000000);
    a.update();
    assert_eq!(a.reference(&w.xlm).unwrap().price, r0.price);
    // after the interval, at most 2% per update
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    w.oracle.set_price(&w.xlm, &0_6000000);
    a.update();
    assert_eq!(a.reference(&w.xlm).unwrap().price, r0.price * 102 / 100);
    // so a doubled price still reads as a jump
    assert!(a.read_signals().iter().any(|s| s.rule == Symbol::new(&w.env, "price")));
}

#[test]
fn slow_drag_is_followed_within_the_band() {
    // A price that walks 1% per hour moves the reference with it and never
    // fires: the rule targets jumps, the screen and the status rules cover
    // the rest. This documents the limit.
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, &[p1], false);
    let a = adapter(&w, &g, 0);
    let mut price = 0_3000000i128;
    for _ in 0..30 {
        price = price * 101 / 100;
        w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
        w.oracle.set_price(&w.xlm, &price);
        w.oracle.set_price(&w.usdc, &ONE);
        a.update();
        assert!(!a.read_signals().iter().any(|s| s.rule == Symbol::new(&w.env, "price")));
    }
}

#[test]
fn high_utilization_is_a_slow_warning() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, core::slice::from_ref(&p1), false);
    let u = user(&w, 5_000 * ONE);
    g.vault.deposit(&u, &(5_000 * ONE));
    let b = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.xlm).mint(&b, &(5_000_000 * ONE));
    let p = pool::Client::new(&w.env, &p1);
    p.submit(
        &b,
        &b,
        &b,
        &vec![
            &w.env,
            pool::Request {
                address: w.xlm.clone(),
                amount: 5_000_000 * ONE,
                request_type: 2,
            },
            pool::Request {
                address: w.usdc.clone(),
                amount: 96_000 * ONE,
                request_type: 4,
            },
        ],
    );
    let sigs = adapter(&w, &g, 0).read_signals();
    let s = sigs.iter().find(|s| s.rule == Symbol::new(&w.env, "util")).unwrap();
    assert_eq!(s.severity, SEV_SLOW);
    assert!(!s.shared_risk);
    // the exit is capped by what the pool can release and still succeeds
    let keeper = Address::generate(&w.env);
    assert_eq!(confirm(&w, &g, &keeper), 1);
    assert!(g.vault.receipt(&0).position_out > 0);
}

#[test]
fn reopen_after_backstop_recovers() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, core::slice::from_ref(&p1), false);
    let keeper = Address::generate(&w.env);
    let u = user(&w, 5_000 * ONE);
    g.vault.deposit(&u, &(5_000 * ONE));
    pool::Client::new(&w.env, &p1).set_status(&2);
    confirm(&w, &g, &keeper);
    assert_eq!(g.vault.adapters().get_unchecked(0).status, ST_EXITED);
    // admin returns the pool to active
    pool::Client::new(&w.env, &p1).set_status(&0);
    w.oracle.set_price(&w.xlm, &0_3000000);
    w.oracle.set_price(&w.usdc, &ONE);
    g.vault.poke(&keeper);
    advance(&w, 100);
    w.oracle.set_price(&w.xlm, &0_3000000);
    w.oracle.set_price(&w.usdc, &ONE);
    g.vault.reopen(&0);
    assert_eq!(g.vault.adapters().get_unchecked(0).status, ST_OPEN);
    assert!(adapter(&w, &g, 0).position_value() > 4_900 * ONE);
}

#[test]
fn only_owner_moves_funds() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, &[p1], false);
    let u = user(&w, 1_000 * ONE);
    g.vault.deposit(&u, &(1_000 * ONE));
    let a = adapter(&w, &g, 0);
    w.env.set_auths(&[]);
    assert!(a.try_exit(&10_000).is_err());
    assert!(a.try_withdraw(&1).is_err());
    let _ = w.blend.comet.address.clone();
}

#[test]
fn issuer_freeze_is_a_full_signal_and_a_stuck_exit_does_not_block_poke() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, std::slice::from_ref(&p1), false);
    let keeper = Address::generate(&w.env);
    let u = user(&w, 1_000 * ONE);
    g.vault.deposit(&u, &(1_000 * ONE));
    assert!(adapter(&w, &g, 0).read_signals().is_empty());

    // the issuer freezes the pool's USDC balance
    StellarAssetClient::new(&w.env, &w.usdc).set_authorized(&p1, &false);
    let s = adapter(&w, &g, 0).read_signals();
    let f = s
        .iter()
        .find(|x| x.rule == Symbol::new(&w.env, "issuer_freeze"))
        .expect("signal");
    assert_eq!(f.severity, SEV_FIRM);
    // the pool cannot pay out the frozen asset: the exit fails, poke does not
    assert_eq!(confirm(&w, &g, &keeper), 0);
    assert_eq!(g.vault.receipt_count(), 0);

    // once the issuer lifts the freeze, the confirmed rule is gone too
    StellarAssetClient::new(&w.env, &w.usdc).set_authorized(&p1, &true);
    assert!(adapter(&w, &g, 0).read_signals().is_empty());
}

// -------------------------------------------------------------------
// Run detectors, free-liquidity sizing, firm price jumps, screen checks
// -------------------------------------------------------------------

/// Params with the run detectors on: deposits sized to 20% of free
/// liquidity, `cover` slow at 35% and full at 60%, `drain` slow at 15% and
/// full at 30%, a firm price jump at 50%.
fn run_params(w: &World) -> BlendParams {
    BlendParams {
        price_firm_bps: 5_000,
        cover_bps: 2_000,
        cover_slow_bps: 3_500,
        cover_full_bps: 6_000,
        drain_slow_bps: 1_500,
        drain_full_bps: 3_000,
        ..params(w)
    }
}

fn guarded_with<'a>(w: &World, pool: &Address, p: BlendParams) -> Guarded<'a> {
    let env = &w.env;
    let vault = Address::generate(env);
    let a = env.register(
        BlendAdapter,
        (
            vault.clone(),
            pool.clone(),
            w.usdc.clone(),
            w.blend.backstop.address.clone(),
            p,
        ),
    );
    env.register_at(
        &vault,
        PosternVault,
        (
            w.usdc.clone(),
            tier(env, false),
            vec![env, a],
            vec![env, 1_000_000 * ONE],
            w.admin.clone(),
            Vec::<Address>::new(env),
        ),
    );
    Guarded {
        vault: PosternVaultClient::new(env, &vault),
    }
}

fn has(sigs: &Vec<postern_shared::Signal>, env: &Env, rule: &str, sev: u32) -> bool {
    sigs.iter()
        .any(|s| s.rule == Symbol::new(env, rule) && s.severity == sev)
}

/// A borrower with plenty of XLM collateral takes `usdc` of USDC.
fn borrow(w: &World, pool: &Address, usdc: i128) -> Address {
    let b = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.xlm).mint(&b, &(5_000_000 * ONE));
    pool::Client::new(&w.env, pool).submit(
        &b,
        &b,
        &b,
        &vec![
            &w.env,
            pool::Request {
                address: w.xlm.clone(),
                amount: 5_000_000 * ONE,
                request_type: 2,
            },
            pool::Request {
                address: w.usdc.clone(),
                amount: usdc,
                request_type: 4,
            },
        ],
    );
    b
}

/// Another supplier withdraws `amount` of USDC (the seed market maker in
/// `new_pool` is not reachable, so this one supplies first).
fn other_supplier(w: &World, pool: &Address, amount: i128) -> Address {
    let s = user(w, amount);
    pool::Client::new(&w.env, pool).submit(
        &s,
        &s,
        &s,
        &vec![
            &w.env,
            pool::Request {
                address: w.usdc.clone(),
                amount,
                request_type: 0,
            },
        ],
    );
    s
}

fn withdraw_from(w: &World, pool: &Address, who: &Address, amount: i128) {
    pool::Client::new(&w.env, pool).submit(
        who,
        who,
        who,
        &vec![
            &w.env,
            pool::Request {
                address: w.usdc.clone(),
                amount,
                request_type: 1,
            },
        ],
    );
}

#[test]
fn deposits_are_sized_to_a_share_of_free_liquidity() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded_with(&w, &p1, run_params(&w));
    // 100,000 USDC free in the pool: at 20% of free liquidity (counting the
    // deposit itself) the adapter takes 25,000 and the rest waits idle
    let u = user(&w, 50_000 * ONE);
    g.vault.deposit(&u, &(50_000 * ONE));
    let a = adapter(&w, &g, 0);
    assert!((a.position_value() - 25_000 * ONE).abs() <= 2, "{}", a.position_value());
    assert!((g.vault.idle() - 25_000 * ONE).abs() <= 2);
    assert!(a.room() <= 2);
    assert!(a.read_signals().is_empty());
}

#[test]
fn cover_rule_fires_as_free_liquidity_shrinks() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded_with(&w, &p1, run_params(&w));
    let keeper = Address::generate(&w.env);
    let u = user(&w, 10_000 * ONE);
    g.vault.deposit(&u, &(10_000 * ONE));
    let a = adapter(&w, &g, 0);
    assert!(a.read_signals().is_empty());
    // borrowers take 85,000 of 110,000: 10,000 is 40% of the 25,000 left
    borrow(&w, &p1, 85_000 * ONE);
    assert!(has(&a.read_signals(), &w.env, "cover", SEV_SLOW));
    // 10,000 more: 10,000 is 67% of the 15,000 left, so leave in full while
    // the whole position still fits
    borrow(&w, &p1, 10_000 * ONE);
    assert!(has(&a.read_signals(), &w.env, "cover", SEV_FULL));
    assert_eq!(confirm(&w, &g, &keeper), 1);
    let r = g.vault.receipt(&0);
    assert_eq!(r.severity, SEV_FULL);
    assert!(r.position_out > 9_900 * ONE, "{}", r.position_out);
    assert!(a.position_value() <= 1);
}

#[test]
fn drain_counts_other_suppliers_not_this_adapter() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let other = other_supplier(&w, &p1, 100_000 * ONE);
    let g = guarded_with(&w, &p1, run_params(&w));
    let u = user(&w, 20_000 * ONE);
    let s = g.vault.deposit(&u, &(20_000 * ONE));
    let a = adapter(&w, &g, 0);
    // our own withdrawal is not a drain
    g.vault.withdraw(&u, &(s / 2));
    assert!(!a.read_signals().iter().any(|x| x.rule == Symbol::new(&w.env, "drain")));
    // another supplier takes 40,000 of 210,000: 19% gone, slow
    withdraw_from(&w, &p1, &other, 40_000 * ONE);
    assert!(has(&a.read_signals(), &w.env, "drain", SEV_SLOW));
    // 30,000 more: a third gone since the stored reading, full
    withdraw_from(&w, &p1, &other, 30_000 * ONE);
    assert!(has(&a.read_signals(), &w.env, "drain", SEV_FULL));
    // an update right after lowers the stored reading by at most 7.5%, so
    // the drain keeps showing
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    a.update();
    assert!(has(&a.read_signals(), &w.env, "drain", SEV_SLOW));
}

#[test]
fn utilization_above_max_util_means_suppliers_are_leaving() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let other = other_supplier(&w, &p1, 10_000 * ONE);
    let g = guarded(&w, core::slice::from_ref(&p1), false);
    let u = user(&w, 5_000 * ONE);
    g.vault.deposit(&u, &(5_000 * ONE));
    let a = adapter(&w, &g, 0);
    // borrowers stop at max_util (95%): 109,000 of 115,000 is 94.8%
    borrow(&w, &p1, 109_000 * ONE);
    assert!(!a
        .read_signals()
        .iter()
        .any(|x| x.rule == Symbol::new(&w.env, "over_max_util")));
    // a supplier leaving pushes it above
    withdraw_from(&w, &p1, &other, 3_000 * ONE);
    assert!(has(&a.read_signals(), &w.env, "over_max_util", SEV_SLOW));
}

#[test]
fn bad_debt_parked_on_the_backstop_is_seen_before_suppliers_lose() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded(&w, core::slice::from_ref(&p1), false);
    let u = user(&w, 5_000 * ONE);
    g.vault.deposit(&u, &(5_000 * ONE));
    let a = adapter(&w, &g, 0);
    let p = pool::Client::new(&w.env, &p1);
    // a borrower with 10,000 XLM (3,000 USDC at 0.30) takes 2,000 USDC
    let b = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.xlm).mint(&b, &(10_000 * ONE));
    p.submit(
        &b,
        &b,
        &b,
        &vec![
            &w.env,
            pool::Request {
                address: w.xlm.clone(),
                amount: 10_000 * ONE,
                request_type: 2,
            },
            pool::Request {
                address: w.usdc.clone(),
                amount: 2_000 * ONE,
                request_type: 4,
            },
        ],
    );
    // XLM falls to 0.05: the collateral is worth 500 against 2,000 of debt
    w.oracle.set_price(&w.xlm, &0_0500000);
    p.new_auction(
        &0,
        &b,
        &vec![&w.env, w.usdc.clone()],
        &vec![&w.env, w.xlm.clone()],
        &100,
    );
    // a liquidator fills late, when it takes on only part of the debt for
    // all of the collateral (a filler takes both into its own position, so
    // it brings collateral of its own)
    advance(&w, 350);
    w.oracle.set_price(&w.xlm, &0_0500000);
    w.oracle.set_price(&w.usdc, &ONE);
    let liq = user(&w, 10_000 * ONE);
    p.submit(
        &liq,
        &liq,
        &liq,
        &vec![
            &w.env,
            pool::Request {
                address: w.usdc.clone(),
                amount: 10_000 * ONE,
                request_type: 2,
            },
            pool::Request {
                address: b.clone(),
                amount: 100,
                request_type: 6,
            },
        ],
    );
    // whatever debt is left with no collateral goes to the backstop
    let left = p.get_positions(&b);
    if !left.liabilities.is_empty() {
        p.bad_debt(&b);
    }
    let sigs = a.read_signals();
    assert!(has(&sigs, &w.env, "bad_debt", SEV_FULL), "{:?}", sigs);
    // suppliers have lost nothing yet
    assert!(!sigs.iter().any(|x| x.rule == Symbol::new(&w.env, "brate")));
}

#[test]
fn a_sharp_price_jump_exits_on_the_first_poke() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let g = guarded_with(&w, &p1, run_params(&w));
    let keeper = Address::generate(&w.env);
    let u = user(&w, 5_000 * ONE);
    g.vault.deposit(&u, &(5_000 * ONE));
    // a 33% move still waits out the hold
    w.oracle.set_price(&w.xlm, &0_4000000);
    assert_eq!(g.vault.poke(&keeper), 0);
    // a doubled price, as in a poisoned round, does not
    w.oracle.set_price(&w.xlm, &0_6000000);
    assert_eq!(g.vault.poke(&keeper), 1);
    let s0 = g.vault.receipt(&0).signals.get_unchecked(0);
    assert_eq!(s0.rule, Symbol::new(&w.env, "price"));
    assert_eq!(s0.severity, SEV_FIRM);
}

#[test]
fn screen_checks_backstop_against_pool_debt() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    borrow(&w, &p1, 50_000 * ONE);
    // a backstop worth at least 5% of the debt: passes
    let ok = guarded_with(
        &w,
        &p1,
        BlendParams {
            backstop_min_bps: 500,
            ..params(&w)
        },
    );
    let s = adapter(&w, &ok, 0).screen();
    assert!(s.pass, "{:?}", s.reasons);
    // a backstop worth 100x the debt: fails
    let strict = guarded_with(
        &w,
        &p1,
        BlendParams {
            backstop_min_bps: 1_000_000,
            ..params(&w)
        },
    );
    let s = adapter(&w, &strict, 0).screen();
    // a thin backstop is a warning: the pool still passes
    assert!(s.pass, "{:?}", s.reasons);
    assert!(
        s.warnings.contains(Symbol::new(&w.env, "backstop_thin")),
        "{:?}",
        s.warnings
    );
}

/// A backstop with BLNT V3's `pool_data` shape (read from mainnet backstop
/// CAHCUKBP...): `{active_value, q4w_pct, tiers}`.
#[contract]
pub struct BlntShapeBackstop;

#[contractimpl]
impl BlntShapeBackstop {
    pub fn set(env: Env, active_value: i128, q4w_pct: i128) {
        env.storage().instance().set(&symbol_short!("av"), &active_value);
        env.storage().instance().set(&symbol_short!("q4w"), &q4w_pct);
    }
    pub fn pool_data(env: Env, _pool: Address) -> Map<Symbol, Val> {
        let av: i128 = env.storage().instance().get(&symbol_short!("av")).unwrap();
        let q: i128 = env.storage().instance().get(&symbol_short!("q4w")).unwrap();
        let mut m = Map::new(&env);
        m.set(Symbol::new(&env, "active_value"), av.into_val(&env));
        m.set(Symbol::new(&env, "q4w_pct"), q.into_val(&env));
        m.set(Symbol::new(&env, "tiers"), Vec::<Val>::new(&env).into_val(&env));
        m
    }
}

#[test]
fn reads_a_blnt_v3_shaped_backstop() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    borrow(&w, &p1, 50_000 * ONE);
    let bs = w.env.register(BlntShapeBackstop, ());
    let bsc = BlntShapeBackstopClient::new(&w.env, &bs);
    let make = |min_bps: u32| {
        let a = w.env.register(
            BlendAdapter,
            (
                Address::generate(&w.env),
                p1.clone(),
                w.usdc.clone(),
                bs.clone(),
                BlendParams {
                    backstop_min_bps: min_bps,
                    ..params(&w)
                },
            ),
        );
        BlendAdapterClient::new(&w.env, &a)
    };
    // 10,000 USDC of cover against 50,000 of debt: 20%
    bsc.set(&(10_000 * ONE), &0);
    assert!(make(500).screen().pass);
    let thin = make(3_000).screen();
    assert!(
        thin.pass && thin.warnings.contains(Symbol::new(&w.env, "backstop_thin")),
        "{:?}",
        thin.warnings
    );
    // the queue is read from the same shape: 30% queued fires q4w in full
    bsc.set(&(10_000 * ONE), &3_000_000);
    let a = make(500);
    assert!(has(&a.read_signals(), &w.env, "q4w", SEV_FULL));
}

#[test]
fn screen_pins_the_pool_code() {
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    let hash = match p1.executable() {
        Some(soroban_sdk::Executable::Wasm(h)) => h,
        _ => panic!("no code"),
    };
    let pinned = guarded_with(
        &w,
        &p1,
        BlendParams {
            code_allow: vec![&w.env, hash],
            ..params(&w)
        },
    );
    assert!(adapter(&w, &pinned, 0).screen().pass);
    let other = guarded_with(
        &w,
        &p1,
        BlendParams {
            code_allow: vec![&w.env, BytesN::<32>::random(&w.env)],
            ..params(&w)
        },
    );
    let s = adapter(&w, &other, 0).screen();
    assert!(s.reasons.contains(Symbol::new(&w.env, "code_not_pinned")));
}

#[test]
fn money_parked_for_one_update_cannot_fake_a_drain() {
    // A whale supplies, anyone calls update, the whale withdraws: free
    // liquidity ends where it started, so no drain may fire and no bounty
    // may be paid.
    let w = world();
    let p1 = new_pool(&w, &w.oracle.address, false);
    other_supplier(&w, &p1, 100_000 * ONE);
    let g = guarded_with(&w, &p1, run_params(&w));
    let keeper = Address::generate(&w.env);
    let u = user(&w, 20_000 * ONE);
    g.vault.deposit(&u, &(20_000 * ONE));
    let a = adapter(&w, &g, 0);
    let whale = other_supplier(&w, &p1, 1_000_000 * ONE);
    w.env.ledger().set_timestamp(w.env.ledger().timestamp() + 3_600);
    w.oracle.set_price(&w.xlm, &0_3000000);
    w.oracle.set_price(&w.usdc, &ONE);
    a.update();
    withdraw_from(&w, &p1, &whale, 1_000_000 * ONE);
    assert!(!a.read_signals().iter().any(|x| x.rule == Symbol::new(&w.env, "drain")));
    g.vault.poke(&keeper);
    advance(&w, 3);
    assert_eq!(g.vault.poke(&keeper), 0);
    assert_eq!(TokenClient::new(&w.env, &w.usdc).balance(&keeper), 0);
}

/// The testnet drill (web/drill.html, demo/testnet/src/drill.ts): Target is
/// priced by a drill oracle anyone may post to, Steady by an ordinary one.
/// A poisoned round exits Target on the first read; once the price is back
/// and the quiet period has passed, a reopen puts the money back into
/// Target, so the next visitor can run it again.
#[test]
fn the_drill_exits_on_a_poisoned_round_and_can_run_again() {
    let w = world();
    let env = &w.env;
    let drill = DemoOracleClient::new(env, &env.register(DemoOracle, (w.admin.clone(), 7u32, 900u64)));
    drill.set_price(&w.usdc, &ONE);
    drill.set_price(&w.xlm, &0_3000000);
    drill.set_open(&true);
    let target = new_pool(&w, &drill.address, false);
    let steady = new_pool(&w, &w.oracle.address, false);
    let vault = Address::generate(env);
    let mut list = Vec::new(env);
    for p in [&target, &steady] {
        list.push_back(env.register(
            BlendAdapter,
            (
                vault.clone(),
                p.clone(),
                w.usdc.clone(),
                w.blend.backstop.address.clone(),
                run_params(&w),
            ),
        ));
    }
    env.register_at(
        &vault,
        PosternVault,
        (
            w.usdc.clone(),
            Tier {
                reopen_ledgers: 20,
                max_share_bps: 5_000,
                ..tier(env, false)
            },
            list,
            vec![env, 1_000_000 * ONE, 1_000_000 * ONE],
            w.admin.clone(),
            Vec::<Address>::new(env),
        ),
    );
    let g = Guarded {
        vault: PosternVaultClient::new(env, &vault),
    };
    let u = user(&w, 4_000 * ONE);
    g.vault.deposit(&u, &(4_000 * ONE));
    let fresh = |w: &World| {
        for o in [&drill, &w.oracle] {
            o.restamp(&w.usdc);
            o.restamp(&w.xlm);
        }
    };
    for round in 0..2u32 {
        let before = adapter(&w, &g, 0).position_value();
        assert!(before > 0, "round {round}: Target holds money");
        let visitor = Address::generate(env);
        drill.set_price(&w.xlm, &3_0000000); // 10x
        assert_eq!(g.vault.poke(&visitor), 1, "round {round}: exit on the first read");
        let r = g.vault.receipt(&(g.vault.receipt_count() - 1));
        assert_eq!(r.signals.get_unchecked(0).rule, Symbol::new(env, "price"));
        assert_eq!(r.signals.get_unchecked(0).severity, SEV_FIRM);
        assert_eq!(r.caller, visitor);
        assert_eq!(g.vault.adapters().get_unchecked(0).status, ST_EXITED);
        assert_eq!(g.vault.adapters().get_unchecked(1).status, ST_OPEN);
        // put the price back; the quiet period starts at the next poke
        drill.set_price(&w.xlm, &0_3000000);
        g.vault.poke(&visitor);
        advance(&w, 20);
        fresh(&w);
        g.vault.poke(&visitor);
        g.vault.reopen(&0);
        assert_eq!(g.vault.adapters().get_unchecked(0).status, ST_OPEN);
        assert!(
            adapter(&w, &g, 0).position_value() >= before - ONE,
            "round {round}: money back in Target"
        );
    }
}

// -------------------------------------------------------------------
// YieldBlox, 22 Feb 2026, on its real timeline.
//
// Public record (Rekt, BlockSec, Script3): USTRY's SDEX price was pushed from
// about $1.06 to $106.74 in a trade at 00:10:21 UTC. Reflector, the pool's
// oracle, published that price in its 00:15 and 00:20 rounds. At 00:24:27 the
// attacker, holding about 153k USTRY as collateral, borrowed 1,000,196 USDC
// (then 61.2M XLM, left out here: a USDC vault holds no XLM).
//
// Modelled, because the history hosts are not reachable from here: the
// pool's size (sized so that the most the pool lets anyone borrow, 95%
// utilisation, is the real 1,000,196 USDC once Postern has left), USTRY's
// collateral factor (0.9), the depositor's 250,000 USDC and the ledger
// numbers (5 s per ledger, counted from 00:10:00).

/// 00:10:00 UTC, 22 Feb 2026.
const YB_T0: u64 = 1_771_719_000;
const YB_BORROW: i128 = 1_000_196 * ONE;
const YB_COLLATERAL: i128 = 153_000 * ONE;
const YB_DEPOSIT: i128 = 250_000 * ONE;

struct YbRun {
    /// ledger after 00:10:00 at which Postern left, if it did
    exit_at: Option<u32>,
    /// USDC the attacker took
    taken: i128,
    /// USDC the depositor got back afterwards
    back: i128,
}

fn yb_clock(w: &World, secs_after_t0: u64) {
    w.env.ledger().set_timestamp(YB_T0 + secs_after_t0);
    w.env.ledger().set_sequence_number(10_000 + (secs_after_t0 / 5) as u32);
}

fn yb_hms(secs_after_t0: u64) -> std::string::String {
    let s = 10 * 60 + secs_after_t0;
    std::format!("00:{:02}:{:02}", s / 60, s % 60)
}

/// One run of the day. `read_at`: when a keeper first reads the vault after
/// the poisoned round (seconds after 00:10:00), or None for a depositor who
/// supplied the same USDC straight to the pool with no Postern.
fn yieldblox_day(read_at: Option<u64>) -> YbRun {
    let w = world();
    let env = &w.env;
    let usdc = &w.usdc;
    let ustry = &w.thin;
    // the day before: the pool, its oracle (900 s max age, like the one in
    // front of the pool today) and the depositor
    yb_clock(&w, 0);
    env.ledger().set_timestamp(YB_T0 - 86_400);
    let reflector = DemoOracleClient::new(env, &env.register(DemoOracle, (w.admin.clone(), 7u32, 900u64)));
    let round = |p: i128| {
        reflector.set_price(usdc, &ONE);
        reflector.set_price(&w.xlm, &0_3000000);
        reflector.set_price(ustry, &p);
    };
    round(1_0600000);
    let pool = new_pool(&w, &reflector.address, true);
    let p = pool::Client::new(env, &pool);
    // the other suppliers: 95% of all supplied USDC is the real borrow
    let others = YB_BORROW * 100 / 95 + ONE - 100_000 * ONE;
    other_supplier(&w, &pool, others);
    let depositor = user(&w, YB_DEPOSIT);
    let g = read_at.map(|_| {
        let g = guarded_with(
            &w,
            &pool,
            BlendParams {
                watch: vec![env, w.xlm.clone(), ustry.clone()],
                ..run_params(&w)
            },
        );
        assert!(adapter(&w, &g, 0).screen().pass, "the pool passes the screen");
        g.vault.deposit(&depositor, &YB_DEPOSIT);
        assert_eq!(adapter(&w, &g, 0).position_value(), YB_DEPOSIT);
        g
    });
    if g.is_none() {
        other_supplier_from(&w, &pool, &depositor, YB_DEPOSIT);
    }

    // 00:10:00 a clean round, $1.06
    yb_clock(&w, 0);
    round(1_0600000);
    let keeper = Address::generate(env);
    if let Some(g) = &g {
        assert_eq!(g.vault.poke(&keeper), 0, "00:10 nothing to see");
    }
    // 00:15:00 and 00:20:00: Reflector publishes the poisoned $106.74
    let mut exit_at = None;
    for (t, price) in [(300u64, 106_7400000i128), (600, 106_7400000)] {
        yb_clock(&w, t);
        round(price);
        if let (Some(g), Some(r)) = (&g, read_at) {
            if exit_at.is_none() && r < t + 300 {
                yb_clock(&w, r);
                if g.vault.poke(&keeper) == 1 {
                    exit_at = Some(env.ledger().sequence() - 10_000);
                    let s = g.vault.receipt(&0).signals.get_unchecked(0);
                    assert_eq!((s.rule, s.severity), (Symbol::new(env, "price"), SEV_FIRM));
                }
            }
        }
    }
    // 00:24:27 the attacker posts USTRY and borrows all the pool allows
    yb_clock(&w, 14 * 60 + 27);
    let atk = Address::generate(env);
    StellarAssetClient::new(env, ustry).mint(&atk, &YB_COLLATERAL);
    let r = p.get_reserve(usdc);
    let supplied = r.data.b_supply * r.data.b_rate / 1_000_000_000_000;
    let owed = r.data.d_supply * r.data.d_rate / 1_000_000_000_000;
    let taken = supplied * 95 / 100 - owed - ONE;
    p.submit(
        &atk,
        &atk,
        &atk,
        &vec![
            env,
            pool::Request {
                address: ustry.clone(),
                amount: YB_COLLATERAL,
                request_type: 2,
            },
            pool::Request {
                address: usdc.clone(),
                amount: taken,
                request_type: 4,
            },
        ],
    );
    // afterwards: the depositor tries to get their USDC back
    let before = TokenClient::new(env, usdc).balance(&depositor);
    match &g {
        Some(g) => {
            let sh = g.vault.shares(&depositor);
            g.vault.withdraw(&depositor, &sh);
        }
        None => {
            // Blend refuses a withdrawal that pushes the pool past its
            // utilisation cap, which the borrow already reached
            let _ = p.try_submit(
                &depositor,
                &depositor,
                &depositor,
                &vec![
                    env,
                    pool::Request {
                        address: usdc.clone(),
                        amount: YB_DEPOSIT,
                        request_type: 1,
                    },
                ],
            );
        }
    }
    let back = TokenClient::new(env, usdc).balance(&depositor) - before;
    YbRun { exit_at, taken, back }
}

fn other_supplier_from(w: &World, pool: &Address, who: &Address, amount: i128) {
    pool::Client::new(&w.env, pool).submit(
        who,
        who,
        who,
        &vec![
            &w.env,
            pool::Request {
                address: w.usdc.clone(),
                amount,
                request_type: 0,
            },
        ],
    );
}

#[test]
fn yieldblox_replayed_on_its_real_timeline() {
    let usd = |x: i128| std::format!("{}.{:02}", x / ONE, (x % ONE) / 100_000);
    // a keeper that reads just after the first poisoned round, and one that
    // reads one ledger before the borrow: the window is 00:15:00 to 00:24:22
    let early = yieldblox_day(Some(305));
    let late = yieldblox_day(Some(14 * 60 + 22));
    let plain = yieldblox_day(None);
    for (name, r, read) in [("early read", &early, 305u64), ("late read", &late, 14 * 60 + 22)] {
        let at = r.exit_at.expect("Postern left before the borrow");
        std::println!(
            "{name}: read at {}, left at ledger +{at} ({} before the borrow at 00:24:27); attacker took {} USDC; depositor got back {} of {} (25 paid as the bounty)",
            yb_hms(read),
            { let n = (14 * 60 + 27 - read) / 5; std::format!("{n} ledger{}", if n == 1 { "" } else { "s" }) },
            usd(r.taken),
            usd(r.back),
            usd(YB_DEPOSIT),
        );
        assert!(at < (14 * 60 + 27) / 5, "{name}: before the borrow's ledger");
        // all of it, less the bounty (capped at 25 USDC) for whoever read it
        assert!(r.back >= YB_DEPOSIT - 26 * ONE, "{name}: all of it back");
        assert!((r.taken - YB_BORROW).abs() < 2 * ONE, "{name}: the real borrow");
    }
    std::println!(
        "no Postern: attacker took {} USDC; depositor got back {} of {}",
        usd(plain.taken),
        usd(plain.back),
        usd(YB_DEPOSIT)
    );
    assert!(plain.taken > early.taken + YB_DEPOSIT * 9 / 10);
    assert!(plain.back < YB_DEPOSIT / 3, "most of it stuck behind bad debt");
}
