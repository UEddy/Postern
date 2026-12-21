#![cfg(test)]
//! DeFindex adapter tests against the real DeFindex vault and Blend strategy
//! Wasm from mainnet, on top of the real Blend v2 pool Wasm.

extern crate std;

use crate::{DefindexAdapter, DefindexAdapterClient, DfxParams};
use postern_shared::{SEV_FIRM, SEV_SLOW};
use postern_testkit::{self as kit, ONE};
use postern_vault::{PosternVault, PosternVaultClient, Tier, ST_EXITED};
use soroban_sdk::{
    contractclient, contracttype,
    testutils::{Address as _, Ledger as _},
    token::StellarAssetClient,
    vec, Address, Env, IntoVal, Map, String, Symbol, Val, Vec,
};

const VAULT: &[u8] = include_bytes!("../../../vendor/mainnet/defindex_vault.wasm");
const STRATEGY: &[u8] = include_bytes!("../../../vendor/mainnet/defindex_blend_strategy_fixed21.wasm");

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Strategy {
    pub address: Address,
    pub name: String,
    pub paused: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetStrategySet {
    pub address: Address,
    pub strategies: Vec<Strategy>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Instruction {
    Unwind(Address, i128),
    Invest(Address, i128),
}

#[allow(dead_code)]
#[contractclient(name = "DfxAdmin")]
pub trait Admin {
    fn pause_strategy(env: Env, strategy_address: Address, caller: Address);
    fn set_manager(env: Env, manager: Address);
    fn rebalance(env: Env, caller: Address, instructions: Vec<Instruction>);
}

/// The rebalance manager invests `amount` of idle USDC into the Blend strategy.
fn invest(w: &W, amount: i128) {
    DfxAdmin::new(&w.env, &w.dfx).rebalance(&w.admin, &vec![&w.env, Instruction::Invest(w.strategy.clone(), amount)]);
}

struct W<'a> {
    env: Env,
    admin: Address,
    usdc: Address,
    dfx: Address,
    strategy: Address,
    pool: Address,
    vault: PosternVaultClient<'a>,
    adapter: DefindexAdapterClient<'a>,
    keeper: Address,
}

fn world<'a>() -> W<'a> {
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

    let router = Address::generate(&env);
    let init: Vec<Val> = vec![
        &env,
        pool.clone().into_val(&env),
        blend.blnd.into_val(&env),
        router.into_val(&env),
        ONE.into_val(&env),
        admin.into_val(&env),
    ];
    let strategy = env.register(STRATEGY, (usdc.clone(), init));
    let mut roles: Map<u32, Address> = Map::new(&env);
    for r in 0..4u32 {
        roles.set(r, admin.clone());
    }
    let mut ns: Map<String, String> = Map::new(&env);
    ns.set(String::from_str(&env, "name"), String::from_str(&env, "USDC"));
    ns.set(String::from_str(&env, "symbol"), String::from_str(&env, "dfUSDC"));
    let assets = vec![
        &env,
        AssetStrategySet {
            address: usdc.clone(),
            strategies: vec![
                &env,
                Strategy {
                    address: strategy.clone(),
                    name: String::from_str(&env, "blend"),
                    paused: false,
                },
            ],
        },
    ];
    let dfx = env.register(VAULT, (assets, roles, 0u32, admin.clone(), 0u32, router, ns, true));

    let vault = Address::generate(&env);
    // the look-through: the strategy supplies this Blend pool
    let mut pools: Map<Address, Address> = Map::new(&env);
    pools.set(strategy.clone(), pool.clone());
    let adapter = env.register(
        DefindexAdapter,
        (
            vault.clone(),
            dfx.clone(),
            DfxParams {
                pps_drop_bps: 200,
                idle_min_bps: 0,
                slippage_bps: 50,
                pools,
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
                hold_ledgers: 2,
                max_gap_ledgers: 50,
                reopen_ledgers: 100,
                stage_bps: 2_500,
                stage_interval: 5,
                bounty_bps: 10,
                bounty_cap: 25 * ONE,
                fee_bps: 1_000,
                move_on_exit: false,
                max_share_bps: 10_000,
            },
            vec![&env, adapter.clone()],
            vec![&env, 1_000_000 * ONE],
            admin.clone(),
            Vec::<Address>::new(&env),
        ),
    );
    W {
        vault: PosternVaultClient::new(&env, &vault),
        adapter: DefindexAdapterClient::new(&env, &adapter),
        keeper: Address::generate(&env),
        admin,
        usdc,
        dfx,
        strategy,
        pool,
        env,
    }
}

fn fund(w: &W, amount: i128) -> Address {
    let u = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.usdc).mint(&u, &amount);
    w.vault.deposit(&u, &amount);
    u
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
fn deposit_reaches_blend_through_defindex_and_comes_back() {
    let w = world();
    let u = fund(&w, 1_000 * ONE);
    assert!(w.adapter.shares() > 0);
    invest(&w, 900 * ONE);
    // DeFindex locks 1,000 units of the first deposit, like Postern does
    let v = w.adapter.position_value();
    assert!((v - 1_000 * ONE).abs() <= 2_000, "value {}", v);
    assert!(w.adapter.screen().pass);
    assert!(w.adapter.read_signals().is_empty(), "{:?}", w.adapter.read_signals());
    let sh = w.vault.shares(&u);
    let back = w.vault.withdraw(&u, &sh);
    assert!(back >= sh - 2_000, "back {}", back);
}

#[test]
fn paused_strategy_is_a_full_exit() {
    let w = world();
    fund(&w, 1_000 * ONE);
    DfxAdmin::new(&w.env, &w.dfx).pause_strategy(&w.strategy, &w.admin);
    assert!(has(&w, "strategy_paused", SEV_FIRM));
    // the vault still releases idle funds while a strategy is paused
    assert_eq!(confirm(&w), 1);
    assert_eq!(w.vault.adapters().get_unchecked(0).status, ST_EXITED);
}

#[test]
fn manager_change_is_a_full_exit() {
    let w = world();
    fund(&w, 1_000 * ONE);
    invest(&w, 900 * ONE);
    DfxAdmin::new(&w.env, &w.dfx).set_manager(&Address::generate(&w.env));
    assert!(has(&w, "manager", SEV_FIRM));
    assert_eq!(confirm(&w), 1);
    let r = w.vault.receipt(&0);
    assert!(r.position_out >= 999 * ONE - 2_000, "out {}", r.position_out);
    assert!(w.vault.idle() >= 990 * ONE - 2_000);
}

#[test]
fn idle_rule_is_slow() {
    let w = world();
    fund(&w, 1_000 * ONE);
    // the manager invests 95% in the Blend strategy, so idle is about 5%
    invest(&w, 950 * ONE);
    let a = env_adapter_with_idle_min(&w, 1_000);
    assert!(a
        .read_signals()
        .iter()
        .any(|s| s.rule == Symbol::new(&w.env, "idle") && s.severity == SEV_SLOW));
}

fn env_adapter_with_idle_min<'a>(w: &W<'a>, bps: u32) -> DefindexAdapterClient<'a> {
    let a = w.env.register(
        DefindexAdapter,
        (
            Address::generate(&w.env),
            w.dfx.clone(),
            DfxParams {
                pps_drop_bps: 200,
                idle_min_bps: bps,
                slippage_bps: 50,
                pools: Map::new(&w.env),
            },
        ),
    );
    DefindexAdapterClient::new(&w.env, &a)
}

/// The Blend pool's admin puts it on ice (status 2).
fn pool_on_ice(w: &W) {
    kit::pool::Client::new(&w.env, &w.pool).set_status(&2);
}

#[test]
fn pool_behind_a_funded_strategy_leaving_active_is_an_exit() {
    let w = world();
    fund(&w, 1_000 * ONE);
    invest(&w, 900 * ONE);
    pool_on_ice(&w);
    // the admin set it (an even status): firm, so the first poke exits
    assert!(has(&w, "strategy_pool", SEV_FIRM));
    let sc = w.adapter.screen();
    assert!(!sc.pass);
    assert!(sc.reasons.contains(Symbol::new(&w.env, "strategy_pool_not_active")));
    assert_eq!(w.vault.poke(&w.keeper), 1);
    assert_eq!(w.vault.adapters().get_unchecked(0).status, ST_EXITED);
    let r = w.vault.receipt(&0);
    assert!(r.position_out >= 999 * ONE - 2_000, "out {}", r.position_out);
}

#[test]
fn pool_behind_an_empty_strategy_only_warns() {
    let w = world();
    fund(&w, 1_000 * ONE);
    // nothing invested: the strategy holds no money
    pool_on_ice(&w);
    assert!(!w
        .adapter
        .read_signals()
        .iter()
        .any(|s| s.rule == Symbol::new(&w.env, "strategy_pool")));
    let sc = w.adapter.screen();
    assert!(sc.pass);
    assert!(sc
        .warnings
        .contains(Symbol::new(&w.env, "empty_strategy_pool_not_active")));
}

#[test]
#[should_panic]
fn a_pool_listed_for_a_strategy_the_vault_does_not_have_is_refused() {
    let w = world();
    let mut pools: Map<Address, Address> = Map::new(&w.env);
    pools.set(Address::generate(&w.env), w.pool.clone());
    w.env.register(
        DefindexAdapter,
        (
            Address::generate(&w.env),
            w.dfx.clone(),
            DfxParams {
                pps_drop_bps: 200,
                idle_min_bps: 0,
                slippage_bps: 50,
                pools,
            },
        ),
    );
}
