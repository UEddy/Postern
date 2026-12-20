//! `make demo`: replays the attacks Postern is built for, on the real
//! contract code, in a local Soroban host (no network, no Docker).
//!
//! * Blend pools run the vendored Blend v2 Wasm, the same build as mainnet's
//!   Fixed v2.1 pool (sha256 a41fc53d...4ec1350e).
//! * The Upshift vault runs Gami Labs' mainnet Wasm, fetched from mainnet by
//!   scripts/fetch-mainnet-wasm.sh and checked against vendor/mainnet.lock.
//! * The Aquarius pool is a model of the documented interface (the real pool
//!   is exercised on testnet; see README).
//! * Prices come from Postern's demo oracle (a mock SEP-40 oracle).
#![allow(clippy::inconsistent_digit_grouping, clippy::zero_prefixed_literal)]

use postern_adapter_aquarius::{AquaParams, AquariusAdapter, AquariusAdapterClient};
use postern_adapter_blend::{BlendAdapter, BlendAdapterClient, BlendParams};
use postern_adapter_upshift::{UpshiftAdapter, UpshiftAdapterClient, UpshiftParams};
use postern_demo_oracle::{DemoOracle, DemoOracleClient};
use postern_shared::Signal;
use postern_testkit::pool;
use postern_testkit::{self as kit, aquarius_model::ModelPoolClient, ONE};
use postern_vault::{PosternVault, PosternVaultClient, Receipt, Tier};
use soroban_sdk::{
    contractclient,
    testutils::{Address as _, Ledger as _},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, String, Symbol, Vec,
};

const GAMI: &[u8] = include_bytes!("../../vendor/mainnet/upshift_gami.wasm");

#[allow(dead_code)]
#[contractclient(name = "UpshiftAdminClient")]
pub trait UpshiftAdminTrait {
    fn set_operator(env: Env, admin: Address, new_operator: Address);
    fn pause(env: Env, admin: Address);
    fn propose_admin(env: Env, admin: Address, new_admin: Address, deadline: u64);
}

// -------------------------------------------------------------------
// Printing
// -------------------------------------------------------------------

fn amt(x: i128) -> std::string::String {
    let neg = x < 0;
    let x = x.unsigned_abs();
    let whole = x / 1_0000000;
    let frac = (x % 1_0000000) / 1_00000;
    let mut s = whole.to_string();
    let mut i = s.len() as i64 - 3;
    while i > 0 {
        s.insert(i as usize, ',');
        i -= 3;
    }
    format!("{}{}.{:02}", if neg { "-" } else { "" }, s, frac)
}

fn sym(_env: &Env, s: &Symbol) -> std::string::String {
    let d = format!("{:?}", s);
    d.trim_start_matches("Symbol(").trim_end_matches(')').to_string()
}

fn title(n: u32, t: &str) {
    println!("\n{}\n {}. {}\n{}", "=".repeat(72), n, t, "=".repeat(72));
}

fn line(s: &str) {
    println!("   {}", s);
}

fn signals(env: &Env, v: &Vec<Signal>) -> std::string::String {
    if v.is_empty() {
        return "none".into();
    }
    v.iter()
        .map(|s| {
            format!(
                "{} ({}, {} vs {})",
                sym(env, &s.rule),
                match s.severity {
                    3 => "firm, first read",
                    2 => "full",
                    _ => "slow",
                },
                s.value,
                s.limit
            )
        })
        .collect::<std::vec::Vec<_>>()
        .join(", ")
}

fn receipt(env: &Env, r: &Receipt) {
    line(&format!(
        "receipt #{}: ledger {}, {} exit of {}%, rules [{}]",
        r.id,
        r.ledger,
        if r.severity == 2 { "full" } else { "staged" },
        r.share_bps / 100,
        signals(env, &r.signals)
    ));
    let mix: std::vec::Vec<_> = r.amounts.iter().map(amt).collect();
    line(&format!(
        "            out {} (tokens back: {}), left in protocol {}, bounty {}, moved {}",
        amt(r.position_out),
        mix.join(" + "),
        amt(r.position_left),
        amt(r.bounty),
        amt(r.moved)
    ));
}

fn advance(env: &Env, ledgers: u32) {
    let s = env.ledger().sequence();
    let t = env.ledger().timestamp();
    env.ledger().set_sequence_number(s + ledgers);
    env.ledger().set_timestamp(t + 5 * ledgers as u64);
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

fn new_env() -> Env {
    let env = Env::default();
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();
    env.ledger().set_sequence_number(1_000);
    env.ledger().set_timestamp(1_797_000_000);
    env
}

fn blend_params(env: &Env, xlm: &Address, usdc: &Address) -> BlendParams {
    BlendParams {
        q4w_slow_bps: 1_000,
        q4w_full_bps: 2_500,
        util_slow_bps: 9_000,
        price_full_bps: 1_500,
        ref_interval: 3_600,
        ref_max_move_bps: 200,
        watch: vec![env, xlm.clone()],
        max_oracle_age: 900,
        allow: vec![env, xlm.clone(), usdc.clone()],
        exposure_bps: 500,
        // a doubled price (a poisoned round) leaves on the first read
        price_firm_bps: 5_000,
        // new money stops at 20% of the pool's free liquidity; above 35% a
        // staged exit starts, above 60% a full one, while it still fits
        cover_bps: 2_000,
        cover_slow_bps: 3_500,
        cover_full_bps: 6_000,
        // free liquidity down 15% since the stored reading: slow; 30%: full
        drain_slow_bps: 1_500,
        drain_full_bps: 3_000,
        // the backstop must be worth at least 5% of the pool's debt
        backstop_min_bps: 500,
        code_allow: Vec::new(env),
    }
}

/// A Postern vault over Blend pools; returns the vault client.
fn guarded_blend<'a>(
    env: &Env,
    b: &kit::Blend,
    pools: &[Address],
    usdc: &Address,
    xlm: &Address,
    maint: &Address,
    mv: bool,
) -> PosternVaultClient<'a> {
    let vault = Address::generate(env);
    let mut ads = Vec::new(env);
    let mut lim = Vec::new(env);
    for p in pools {
        ads.push_back(env.register(
            BlendAdapter,
            (
                vault.clone(),
                p.clone(),
                usdc.clone(),
                b.backstop.address.clone(),
                blend_params(env, xlm, usdc),
            ),
        ));
        lim.push_back(1_000_000 * ONE);
    }
    env.register_at(
        &vault,
        PosternVault,
        (
            usdc.clone(),
            tier(env, mv),
            ads,
            lim,
            maint.clone(),
            Vec::<Address>::new(env),
        ),
    );
    PosternVaultClient::new(env, &vault)
}

fn adapter_of<'a>(env: &Env, v: &PosternVaultClient, i: u32) -> BlendAdapterClient<'a> {
    BlendAdapterClient::new(env, &v.adapters().get_unchecked(i).adapter)
}

fn mint(env: &Env, t: &Address, to: &Address, a: i128) {
    StellarAssetClient::new(env, t).mint(to, &a);
}

// -------------------------------------------------------------------
// Scenes
// -------------------------------------------------------------------

/// 1. YieldBlox-style poisoned oracle rounds.
fn scene_poisoned_rounds() {
    title(
        1,
        "Poisoned oracle rounds (YieldBlox-style): the screen keeps funds out",
    );
    let env = new_env();
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let xlm = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let thin = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let b = kit::deploy_blend(&env, &admin, &usdc);
    let good_oracle = kit::oracle(&env, &admin, &usdc, &xlm);
    // the risky pool reads prices through an oracle with no max age
    let bad = DemoOracleClient::new(&env, &env.register(DemoOracle, (admin.clone(), 7u32, 0u64)));
    bad.set_price(&usdc, &ONE);
    bad.set_price(&xlm, &0_3000000);
    bad.set_price(&thin, &ONE);
    let safe = kit::usdc_xlm_pool(&env, &b, &admin, &good_oracle.address, &usdc, &xlm);
    let risky = kit::usdc_xlm_pool(&env, &b, &admin, &bad.address, &usdc, &xlm);
    let rp = pool::Client::new(&env, &risky);
    // an Active Blend pool only adds a reserve after its timelock
    rp.queue_set_reserve(&thin, &kit::reserve_cfg(2, 0_9000000, 0));
    env.ledger().set_timestamp(env.ledger().timestamp() + 8 * 86_400);
    rp.set_reserve(&thin);
    for o in [&good_oracle, &bad] {
        o.set_price(&usdc, &ONE);
        o.set_price(&xlm, &0_3000000);
        o.set_price(&thin, &ONE);
    }
    // thin collateral already carries real weight in the risky pool
    let whale = Address::generate(&env);
    mint(&env, &thin, &whale, 100_000 * ONE);
    rp.submit(
        &whale,
        &whale,
        &whale,
        &vec![
            &env,
            pool::Request {
                address: thin.clone(),
                amount: 100_000 * ONE,
                request_type: 2,
            },
        ],
    );

    let v = guarded_blend(&env, &b, &[risky.clone(), safe.clone()], &usdc, &xlm, &admin, true);
    let r0 = adapter_of(&env, &v, 0).screen();
    let r1 = adapter_of(&env, &v, 1).screen();
    line(&format!(
        "risky pool screen: pass={} reasons=[{}]",
        r0.pass,
        r0.reasons
            .iter()
            .map(|s| sym(&env, &s))
            .collect::<std::vec::Vec<_>>()
            .join(", ")
    ));
    line(&format!(
        "safe pool screen:  pass={} reasons=[{}]",
        r1.pass,
        r1.reasons
            .iter()
            .map(|s| sym(&env, &s))
            .collect::<std::vec::Vec<_>>()
            .join(", ")
    ));

    let alice = Address::generate(&env);
    mint(&env, &usdc, &alice, 10_000 * ONE);
    v.deposit(&alice, &(10_000 * ONE));
    line(&format!(
        "guarded depositor (Alice) puts in 10,000.00 USDC: risky pool {}, safe pool {}",
        amt(adapter_of(&env, &v, 0).position_value()),
        amt(adapter_of(&env, &v, 1).position_value())
    ));
    let bob = Address::generate(&env);
    mint(&env, &usdc, &bob, 10_000 * ONE);
    rp.submit(
        &bob,
        &bob,
        &bob,
        &vec![
            &env,
            pool::Request {
                address: usdc.clone(),
                amount: 10_000 * ONE,
                request_type: 0,
            },
        ],
    );
    line("plain Blend supplier (Bob) puts 10,000.00 USDC straight into the risky pool");

    let atk = Address::generate(&env);
    mint(&env, &thin, &atk, 1_000 * ONE);
    bad.set_price(&thin, &(1_000 * ONE));
    rp.submit(
        &atk,
        &atk,
        &atk,
        &vec![
            &env,
            pool::Request {
                address: thin.clone(),
                amount: 1_000 * ONE,
                request_type: 2,
            },
        ],
    );
    let r = rp.get_reserve(&usdc);
    let free =
        r.data.b_supply * r.data.b_rate / 1_000_000_000_000 - r.data.d_supply * r.data.d_rate / 1_000_000_000_000;
    let drain = free * 94 / 100;
    rp.submit(
        &atk,
        &atk,
        &atk,
        &vec![
            &env,
            pool::Request {
                address: usdc.clone(),
                amount: drain,
                request_type: 4,
            },
        ],
    );
    line(&format!(
        "attacker posts a 1,000x price for the thin asset and borrows {} USDC",
        amt(drain)
    ));

    let bob_try = rp.try_submit(
        &bob,
        &bob,
        &bob,
        &vec![
            &env,
            pool::Request {
                address: usdc.clone(),
                amount: 10_000 * ONE,
                request_type: 1,
            },
        ],
    );
    line(&format!(
        "Bob tries to withdraw 10,000.00: {}",
        if bob_try.is_err() {
            "fails, the pool is drained"
        } else {
            "succeeds"
        }
    ));
    let sh = v.shares(&alice);
    let back = v.withdraw(&alice, &sh);
    line(&format!("Alice withdraws from Postern: {} USDC back", amt(back)));
}

/// 2. Comet-style backstop run on Blend.
fn scene_backstop_run() {
    title(2, "Backstop run (Comet-style): staged exit, then full exit, no move");
    let env = new_env();
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let xlm = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let b = kit::deploy_blend(&env, &admin, &usdc);
    let o = kit::oracle(&env, &admin, &usdc, &xlm);
    let p1 = kit::usdc_xlm_pool(&env, &b, &admin, &o.address, &usdc, &xlm);
    let p2 = kit::usdc_xlm_pool(&env, &b, &admin, &o.address, &usdc, &xlm);
    let v = guarded_blend(&env, &b, &[p1.clone(), p2.clone()], &usdc, &xlm, &admin, true);
    let keeper = Address::generate(&env);
    let alice = Address::generate(&env);
    mint(&env, &usdc, &alice, 10_000 * ONE);
    v.deposit(&alice, &(10_000 * ONE));
    line(&format!(
        "Alice puts 10,000.00 USDC into Postern; it is spread: pool 1 {}, pool 2 {}",
        amt(adapter_of(&env, &v, 0).position_value()),
        amt(adapter_of(&env, &v, 1).position_value())
    ));

    b.backstop.queue_withdrawal(&admin, &p1, &(7_500 * ONE));
    line(&format!(
        "backstop depositors queue 15% for withdrawal; pool 1 signals: {}",
        signals(&env, &adapter_of(&env, &v, 0).read_signals())
    ));
    v.poke(&keeper);
    line("keeper pokes once: rule seen, hold count starts, nothing moves");
    advance(&env, 3);
    v.poke(&keeper);
    receipt(&env, &v.receipt(&0));
    b.backstop.queue_withdrawal(&admin, &p1, &(7_500 * ONE));
    line("the queue reaches 30%");
    for _ in 0..3 {
        advance(&env, 4);
        v.poke(&keeper);
    }
    for i in 1..v.receipt_count() {
        receipt(&env, &v.receipt(&i));
    }
    line(&format!(
        "pool 2 still holds only its own {} (no move: Blend backstops share the same Comet LP token); vault idle {}",
        amt(adapter_of(&env, &v, 1).position_value()),
        amt(v.idle())
    ));
    line(&format!(
        "keeper earned {} USDC in capped bounties",
        amt(TokenClient::new(&env, &usdc).balance(&keeper))
    ));
}

/// 3. Stable depeg in an Aquarius pool.
fn scene_depeg() {
    title(
        3,
        "Stable depeg in an Aquarius pool: exit without revert, token mix recorded",
    );
    let env = new_env();
    let admin = Address::generate(&env);
    let mut ts = [
        env.register_stellar_asset_contract_v2(admin.clone()).address(),
        env.register_stellar_asset_contract_v2(admin.clone()).address(),
    ];
    ts.sort();
    let share = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let pool = env.register(
        kit::aquarius_model::ModelPool,
        (ts[0].clone(), ts[1].clone(), share.clone()),
    );
    StellarAssetClient::new(&env, &share).set_admin(&pool);
    let p = ModelPoolClient::new(&env, &pool);
    let lp = Address::generate(&env);
    mint(&env, &ts[0], &lp, 1_000_000 * ONE);
    mint(&env, &ts[1], &lp, 1_000_000 * ONE);
    p.deposit(
        &lp,
        &vec![&env, (1_000_000 * ONE) as u128, (1_000_000 * ONE) as u128],
        &0,
    );
    let vault = Address::generate(&env);
    let ad = env.register(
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
            tier(&env, false),
            vec![&env, ad.clone()],
            vec![&env, 10_000_000 * ONE],
            admin.clone(),
            Vec::<Address>::new(&env),
        ),
    );
    let v = PosternVaultClient::new(&env, &vault);
    let a = AquariusAdapterClient::new(&env, &ad);
    let carol = Address::generate(&env);
    mint(&env, &ts[0], &carol, 100_000 * ONE);
    mint(&env, &ts[1], &carol, 100_000 * ONE);
    let shares = p.deposit(
        &carol,
        &vec![&env, (100_000 * ONE) as u128, (100_000 * ONE) as u128],
        &0,
    ) as i128;
    v.deposit(&carol, &shares);
    line("(pool: a model of Aquarius' documented interface; the real pool runs in the testnet demo)");
    line("Carol provides 100,000 + 100,000 to a stable pair and guards her LP shares");
    let dumper = Address::generate(&env);
    mint(&env, &ts[0], &dumper, 400_000 * ONE);
    p.swap(&dumper, &0, &1, &((400_000 * ONE) as u128));
    line(&format!(
        "token 0 depegs: 400,000 dumped into the pool. Signals: {}",
        signals(&env, &a.read_signals())
    ));
    let keeper = Address::generate(&env);
    v.poke(&keeper);
    advance(&env, 3);
    v.poke(&keeper);
    receipt(&env, &v.receipt(&0));
    let got = v.claim(&carol);
    line(&format!(
        "Carol claims both legs: {} of token 0 and {} of token 1 (the bad leg is not sold)",
        amt(got.get_unchecked(0)),
        amt(got.get_unchecked(1))
    ));
}

/// 4. Upshift operator moves the goalposts (real Gami mainnet Wasm).
fn scene_upshift() {
    title(
        4,
        "Upshift vault (Gami Labs' mainnet code): leave before a pause locks redeem",
    );
    let env = new_env();
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let up = env.register(
        GAMI,
        (
            String::from_str(&env, "earnUSDC"),
            String::from_str(&env, "eUSDC"),
            usdc.clone(),
            3u32,
            admin.clone(),
        ),
    );
    let ua = UpshiftAdminClient::new(&env, &up);
    ua.set_operator(&admin, &admin);
    let vault = Address::generate(&env);
    let ad = env.register(
        UpshiftAdapter,
        (
            vault.clone(),
            up.clone(),
            UpshiftParams {
                pps_drop_bps: 200,
                idle_cover_bps: 5_000,
                allow_upgrade: true,
            },
        ),
    );
    env.register_at(
        &vault,
        PosternVault,
        (
            usdc.clone(),
            tier(&env, false),
            vec![&env, ad.clone()],
            vec![&env, 1_000_000 * ONE],
            admin.clone(),
            Vec::<Address>::new(&env),
        ),
    );
    let v = PosternVaultClient::new(&env, &vault);
    let a = UpshiftAdapterClient::new(&env, &ad);
    let dan = Address::generate(&env);
    mint(&env, &usdc, &dan, 5_000 * ONE);
    v.deposit(&dan, &(5_000 * ONE));
    line(&format!(
        "Dan has {} USDC in an Upshift vault through Postern",
        amt(a.position_value())
    ));
    ua.propose_admin(&admin, &Address::generate(&env), &(env.ledger().timestamp() + 86_400));
    line(&format!(
        "the vault admin proposes a new admin. Signals: {}",
        signals(&env, &a.read_signals())
    ));
    let keeper = Address::generate(&env);
    v.poke(&keeper);
    advance(&env, 3);
    v.poke(&keeper);
    receipt(&env, &v.receipt(&0));
    ua.pause(&admin);
    line("one ledger later the vault is paused: a redeem now reverts, Dan's USDC is already out");
    line(&format!("vault idle: {} USDC", amt(v.idle())));
}

/// 5. Bounty farming and reopen.
fn scene_farming_and_reopen() {
    title(5, "Bounty farming fails; reopen after a quiet period");
    let env = new_env();
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let xlm = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let b = kit::deploy_blend(&env, &admin, &usdc);
    let o = kit::oracle(&env, &admin, &usdc, &xlm);
    let p1 = kit::usdc_xlm_pool(&env, &b, &admin, &o.address, &usdc, &xlm);
    let v = guarded_blend(&env, &b, std::slice::from_ref(&p1), &usdc, &xlm, &admin, false);
    let keeper = Address::generate(&env);
    let erin = Address::generate(&env);
    mint(&env, &usdc, &erin, 5_000 * ONE);
    v.deposit(&erin, &(5_000 * ONE));
    o.set_price(&xlm, &0_4000000);
    v.poke(&keeper);
    o.set_price(&xlm, &0_3000000);
    advance(&env, 3);
    let n = v.poke(&keeper);
    line(&format!(
        "a one-ledger price spike, poked and reverted: {} exits, {} bounty paid",
        n,
        amt(TokenClient::new(&env, &usdc).balance(&keeper))
    ));
    pool::Client::new(&env, &p1).set_status(&2);
    v.poke(&keeper);
    advance(&env, 3);
    v.poke(&keeper);
    receipt(&env, &v.receipt(&0));
    pool::Client::new(&env, &p1).set_status(&0);
    o.set_price(&xlm, &0_3000000);
    o.set_price(&usdc, &ONE);
    v.poke(&keeper);
    let early = v.try_reopen(&0).is_ok();
    line(&format!(
        "pool admin sets Active again; reopen right away: {}",
        if early {
            "allowed"
        } else {
            "refused, the quiet period has not passed"
        }
    ));
    advance(&env, 100);
    o.set_price(&xlm, &0_3000000);
    o.set_price(&usdc, &ONE);
    v.reopen(&0);
    line(&format!(
        "after 100 quiet ledgers anyone can reopen: {} USDC back in the pool",
        amt(adapter_of(&env, &v, 0).position_value())
    ));
}

/// Scene 6, a supplier run: free liquidity drains and Postern leaves while
/// its whole position still fits.
fn scene_supplier_run() {
    title(6, "Supplier run: Postern leaves while the whole position still fits");
    let env = new_env();
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let xlm = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let b = kit::deploy_blend(&env, &admin, &usdc);
    let o = kit::oracle(&env, &admin, &usdc, &xlm);
    let p1 = kit::usdc_xlm_pool(&env, &b, &admin, &o.address, &usdc, &xlm);
    let p = pool::Client::new(&env, &p1);
    let supply = |who: &Address, a: i128, kind: u32| {
        p.submit(
            who,
            who,
            who,
            &vec![
                &env,
                pool::Request {
                    address: usdc.clone(),
                    amount: a,
                    request_type: kind,
                },
            ],
        );
    };
    // two plain suppliers, and borrowers using 70% of the pool
    let whale = Address::generate(&env);
    mint(&env, &usdc, &whale, 60_000 * ONE);
    supply(&whale, 60_000 * ONE, 0);
    let pat = Address::generate(&env);
    mint(&env, &usdc, &pat, 10_000 * ONE);
    supply(&pat, 10_000 * ONE, 0);
    let borrower = Address::generate(&env);
    mint(&env, &xlm, &borrower, 5_000_000 * ONE);
    p.submit(
        &borrower,
        &borrower,
        &borrower,
        &vec![
            &env,
            pool::Request {
                address: xlm.clone(),
                amount: 5_000_000 * ONE,
                request_type: 2,
            },
            pool::Request {
                address: usdc.clone(),
                amount: 120_000 * ONE,
                request_type: 4,
            },
        ],
    );
    let v = guarded_blend(&env, &b, std::slice::from_ref(&p1), &usdc, &xlm, &admin, false);
    let alice = Address::generate(&env);
    mint(&env, &usdc, &alice, 10_000 * ONE);
    v.deposit(&alice, &(10_000 * ONE));
    line(&format!(
        "Alice has {} USDC in the pool through Postern; Pat has 10,000.00 in it directly; 60,000.00 is free",
        amt(adapter_of(&env, &v, 0).position_value())
    ));
    let keeper = Address::generate(&env);
    supply(&whale, 30_000 * ONE, 1);
    line(&format!(
        "a whale pulls 30,000.00: half the free liquidity is gone. Signals: {}",
        signals(&env, &adapter_of(&env, &v, 0).read_signals())
    ));
    v.poke(&keeper);
    advance(&env, 3);
    v.poke(&keeper);
    receipt(&env, &v.receipt(&0));
    // a Blend withdrawal must leave some liquidity, so the whale takes 19,000
    supply(&whale, 19_000 * ONE, 1);
    let pat_out = p
        .try_submit(
            &pat,
            &pat,
            &pat,
            &vec![
                &env,
                pool::Request {
                    address: usdc.clone(),
                    amount: 10_000 * ONE,
                    request_type: 1,
                },
            ],
        )
        .is_ok();
    line(&format!(
        "the whale takes 19,000.00 of the 20,000.00 left. Pat withdraws 10,000.00: {}",
        if pat_out {
            "paid"
        } else {
            "refused, nothing left to pay out"
        }
    ));
    line(&format!(
        "Postern holds {} in the pool and {} USDC idle for Alice",
        amt(adapter_of(&env, &v, 0).position_value()),
        amt(v.idle())
    ));
}

fn main() {
    println!("Postern local replay: real Blend v2 and Upshift code, Postern contracts, a local Soroban host.");
    scene_poisoned_rounds();
    scene_backstop_run();
    scene_depeg();
    scene_upshift();
    scene_farming_and_reopen();
    scene_supplier_run();
    println!("\nDone. Every number above was computed by the contracts in this run.");
}
