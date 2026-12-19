//! Test fixtures: a full Blend v2 deployment (backstop, Comet backstop token,
//! emitter, pool factory) from the vendored Blend Wasm, and pool helpers.
//! Port of blend-contract-sdk 2.25.0's BlendFixture to soroban-sdk 30.
// The imported Blend interfaces have functions with many arguments.
#![allow(
    clippy::inconsistent_digit_grouping,
    clippy::zero_prefixed_literal,
    clippy::too_many_arguments
)]

use postern_demo_oracle::{DemoOracle, DemoOracleClient};
use soroban_sdk::{
    testutils::{Address as _, BytesN as _},
    token::StellarAssetClient,
    vec, Address, BytesN, Env, String, Vec,
};

pub mod pool {
    soroban_sdk::contractimport!(file = "../../vendor/blend/pool.wasm");
}
pub mod backstop {
    soroban_sdk::contractimport!(file = "../../vendor/blend/backstop.wasm");
}
pub mod emitter {
    soroban_sdk::contractimport!(file = "../../vendor/blend/emitter.wasm");
}
pub mod pool_factory {
    soroban_sdk::contractimport!(file = "../../vendor/blend/pool_factory.wasm");
}
pub mod comet {
    soroban_sdk::contractimport!(file = "../../vendor/blend/comet.wasm");
}

pub const ONE: i128 = 1_0000000;

pub struct Blend<'a> {
    pub backstop: backstop::Client<'a>,
    pub factory: pool_factory::Client<'a>,
    pub blnd: Address,
}

pub fn deploy_blend<'a>(env: &Env, deployer: &Address, usdc: &Address) -> Blend<'a> {
    env.cost_estimate().budget().reset_unlimited();
    let blnd = env.register_stellar_asset_contract_v2(deployer.clone()).address();
    let emitter = env.register(emitter::WASM, ());
    let backstop = Address::generate(env);
    let factory = Address::generate(env);
    let comet = env.register(comet::WASM, ());
    StellarAssetClient::new(env, &blnd).mint(deployer, &(1_000 * ONE * 2001));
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
    StellarAssetClient::new(env, &blnd).set_admin(&emitter);
    emitter::Client::new(env, &emitter).initialize(&blnd, &backstop, &comet);
    env.register_at(
        &backstop,
        backstop::WASM,
        (
            comet,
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
        blnd,
    }
}

pub fn reserve_cfg(index: u32, c_factor: u32, l_factor: u32) -> pool::ReserveConfig {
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

/// An oracle with a 900 s max age, priced at USDC 1 and XLM 0.3.
pub fn oracle<'a>(env: &Env, admin: &Address, usdc: &Address, xlm: &Address) -> DemoOracleClient<'a> {
    let o = DemoOracleClient::new(env, &env.register(DemoOracle, (admin.clone(), 7u32, 900u64)));
    o.set_price(usdc, &ONE);
    o.set_price(xlm, &0_3000000);
    o
}

/// An Active pool with USDC and XLM reserves and seeded liquidity.
pub fn usdc_xlm_pool(
    env: &Env,
    b: &Blend,
    admin: &Address,
    oracle: &Address,
    usdc: &Address,
    xlm: &Address,
) -> Address {
    let pool = b.factory.deploy(
        admin,
        &String::from_str(env, "pool"),
        &BytesN::<32>::random(env),
        oracle,
        &0_1000000,
        &4,
        &ONE,
    );
    let p = pool::Client::new(env, &pool);
    p.queue_set_reserve(usdc, &reserve_cfg(0, 0_9500000, 0_9500000));
    p.set_reserve(usdc);
    p.queue_set_reserve(xlm, &reserve_cfg(1, 0_7500000, 0_7500000));
    p.set_reserve(xlm);
    b.backstop.deposit(admin, &pool, &(50_000 * ONE));
    p.set_status(&3);
    p.update_status();
    let mm = Address::generate(env);
    StellarAssetClient::new(env, usdc).mint(&mm, &(100_000 * ONE));
    StellarAssetClient::new(env, xlm).mint(&mm, &(1_000_000 * ONE));
    p.submit(
        &mm,
        &mm,
        &mm,
        &vec![
            env,
            pool::Request {
                address: usdc.clone(),
                amount: 100_000 * ONE,
                request_type: 0,
            },
            pool::Request {
                address: xlm.clone(),
                amount: 1_000_000 * ONE,
                request_type: 2,
            },
        ],
    );
    pool
}

pub mod aquarius_model;
