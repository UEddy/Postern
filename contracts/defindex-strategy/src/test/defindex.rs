//! Postern as the strategy of DeFindex's real mainnet vault Wasm.

use super::*;
use soroban_sdk::{contractclient, contracttype, Map, String};

const DFX_VAULT: &[u8] = include_bytes!("../../../../vendor/mainnet/defindex_vault.wasm");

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
#[contractclient(name = "Dfx")]
pub trait DfxVault {
    fn deposit(
        env: Env,
        amounts_desired: Vec<i128>,
        amounts_min: Vec<i128>,
        from: Address,
        invest: bool,
    ) -> (Vec<i128>, i128, Option<Vec<Val>>);
    fn withdraw(env: Env, withdraw_shares: i128, min_amounts_out: Vec<i128>, from: Address) -> Vec<i128>;
    fn rebalance(env: Env, caller: Address, instructions: Vec<Instruction>);
    fn balance(env: Env, id: Address) -> i128;
}

fn dfx(w: &W) -> Address {
    let env = &w.env;
    let mut roles: Map<u32, Address> = Map::new(env);
    for r in 0..4u32 {
        roles.set(r, w.admin.clone());
    }
    let mut ns: Map<String, String> = Map::new(env);
    ns.set(String::from_str(env, "name"), String::from_str(env, "Guarded USDC"));
    ns.set(String::from_str(env, "symbol"), String::from_str(env, "gUSDC"));
    let assets = vec![
        env,
        AssetStrategySet {
            address: w.usdc.clone(),
            strategies: vec![
                env,
                Strategy {
                    address: w.strategy.address.clone(),
                    name: String::from_str(env, "postern"),
                    paused: false,
                },
            ],
        },
    ];
    let router = Address::generate(env);
    env.register(
        DFX_VAULT,
        (assets, roles, 0u32, w.admin.clone(), 0u32, router, ns, true),
    )
}

#[test]
fn defindex_vault_invests_through_postern_and_withdraws_after_an_exit() {
    let w = world();
    let d = dfx(&w);
    let v = Dfx::new(&w.env, &d);
    let user = mint(&w, 1_000 * ONE);
    v.deposit(&vec![&w.env, 1_000 * ONE], &vec![&w.env, 0], &user, &false);
    v.rebalance(
        &w.admin,
        &vec![&w.env, Instruction::Invest(w.strategy.address.clone(), 900 * ONE)],
    );

    // DeFindex's money is in Blend, through Postern
    let held = w.strategy.balance(&d);
    assert!((held - 900 * ONE).abs() <= 2_000, "strategy balance {}", held);
    assert!(w.vault.adapters().get_unchecked(0).value >= 899 * ONE);

    // a backstop run: Postern leaves Blend, triggered by the DeFindex keeper's harvest
    backstop_run_and_exit(&w, &Address::generate(&w.env));
    assert_eq!(w.vault.adapters().get_unchecked(0).value, 0);

    // the DeFindex user still gets everything back
    let shares = v.balance(&user);
    let out = v.withdraw(&shares, &vec![&w.env, 0], &user);
    let got = TokenClient::new(&w.env, &w.usdc).balance(&user);
    assert!(got >= 1_000 * ONE - 2 * ONE, "user got {} ({:?})", got, out);
}
