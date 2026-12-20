#![cfg(all(test, feature = "mainnet-wasm"))]
//! The Aquarius adapter against Aquarius' real standard pool code, fetched
//! from mainnet into vendor/mainnet (hashes in vendor/mainnet.lock): the pool,
//! its LP share token and the pools plane run as deployed. The pool's config
//! storage is a stand-in that reports no emergency mode.
// The imported Aquarius interfaces have functions with many arguments.
#![allow(clippy::too_many_arguments)]

extern crate std;

use crate::{AquaParams, AquariusAdapter, AquariusAdapterClient};
use postern_vault::{PosternVault, PosternVaultClient, Tier, ST_EXITED};
use soroban_sdk::{
    contract, contractimpl,
    testutils::{Address as _, Ledger as _},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, Symbol, Vec,
};

mod aqua_pool {
    soroban_sdk::contractimport!(file = "../../vendor/mainnet/aquarius_pool_standard.wasm");
}
mod aqua_plane {
    soroban_sdk::contractimport!(file = "../../vendor/mainnet/aquarius_plane.wasm");
}
const SHARE_WASM: &[u8] = include_bytes!("../../../vendor/mainnet/aquarius_share_token.wasm");

const ONE: i128 = 1_0000000;

/// Stand-in for the reward boost feed: reports zero, so no boost applies.
#[contract]
pub struct BoostFeed;
#[contractimpl]
impl BoostFeed {
    pub fn total_supply(_env: Env) -> u128 {
        0
    }
}

/// Stand-in for Aquarius' config storage contract.
#[contract]
pub struct ConfigStorage;
#[contractimpl]
impl ConfigStorage {
    pub fn get_emergency_mode(_env: Env) -> bool {
        false
    }
}

#[test]
fn real_pool_drain_exits_with_both_tokens() {
    let env = Env::default();
    env.mock_all_auths_allowing_non_root_auth();
    env.cost_estimate().budget().reset_unlimited();
    env.ledger().set_sequence_number(100);
    env.ledger().set_timestamp(1_700_000_000);
    let admin = Address::generate(&env);

    let mut ts = [
        env.register_stellar_asset_contract_v2(admin.clone()).address(),
        env.register_stellar_asset_contract_v2(admin.clone()).address(),
    ];
    ts.sort();
    let tokens = vec![&env, ts[0].clone(), ts[1].clone()];

    let plane = env.register(aqua_plane::WASM, ());
    let config = env.register(ConfigStorage, ());
    let share_hash = env.deployer().upload_contract_wasm(SHARE_WASM);
    let reward_token = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let router = Address::generate(&env);

    let pool_id = env.register(aqua_pool::WASM, ());
    let pool = aqua_pool::Client::new(&env, &pool_id);
    pool.initialize_all(
        &admin,
        &(
            admin.clone(),
            admin.clone(),
            admin.clone(),
            admin.clone(),
            vec![&env, admin.clone()],
            admin.clone(),
        ),
        &router,
        &share_hash,
        &tokens,
        &(30u32, 0u32),
        &(
            reward_token.clone(),
            env.register_stellar_asset_contract_v2(admin.clone()).address(),
            env.register(BoostFeed, ()),
        ),
        &plane,
        &config,
    );
    let share = pool.share_id();

    // A whale and Alice provide liquidity to the real pool.
    let lp = |who: &Address, each: i128| {
        StellarAssetClient::new(&env, &ts[0]).mint(who, &each);
        StellarAssetClient::new(&env, &ts[1]).mint(who, &each);
        pool.deposit(who, &vec![&env, each as u128, each as u128], &0).1 as i128
    };
    let whale = Address::generate(&env);
    let alice = Address::generate(&env);
    let whale_lp = lp(&whale, 900_000 * ONE);
    let alice_lp = lp(&alice, 100_000 * ONE);
    assert!(alice_lp > 0 && whale_lp > 0);

    let vault = Address::generate(&env);
    let adapter = env.register(
        AquariusAdapter,
        (
            vault.clone(),
            pool_id.clone(),
            AquaParams {
                pegged: false,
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
    let v = PosternVaultClient::new(&env, &vault);
    let a = AquariusAdapterClient::new(&env, &adapter);
    assert!(a.screen().pass);
    v.deposit(&alice, &alice_lp);
    assert_eq!(a.position_value(), alice_lp);

    // The whale pulls 80% of the pool: the drain rule fires against the
    // adapter's stored reading.
    pool.withdraw(&whale, &(whale_lp as u128), &vec![&env, 0u128, 0u128]);
    let keeper = Address::generate(&env);
    assert_eq!(v.poke(&keeper), 0); // first sight: the hold starts
    env.ledger().set_sequence_number(103);
    assert_eq!(v.poke(&keeper), 1); // held: full exit

    let view = v.adapters().get(0).unwrap();
    assert_eq!(view.status, ST_EXITED);
    // The LP shares were burned at the real pool for both tokens.
    assert_eq!(TokenClient::new(&env, &share).balance(&adapter), 0);
    assert!(TokenClient::new(&env, &ts[0]).balance(&vault) > 0);
    assert!(TokenClient::new(&env, &ts[1]).balance(&vault) > 0);
    let r = v.receipt(&0);
    assert!(r.position_out > 0);
}
