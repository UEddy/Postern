#![cfg(test)]
//! The Upshift adapter against the two real Upshift builds running on
//! mainnet: Gami Labs earnUSDC (Wasm 4b3d9f6b...) and Stellar DeFi Hub
//! Evergreen USDC (Wasm 3bd05dfa...). One adapter covers both.

extern crate std;

use crate::{UpshiftAdapter, UpshiftAdapterClient, UpshiftParams};
use postern_shared::{SEV_FIRM, SEV_SLOW};
use postern_vault::{PosternVault, PosternVaultClient, Tier, ST_EXITED};
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    token::StellarAssetClient,
    vec, Address, Env, String, Symbol, Vec,
};

const GAMI: &[u8] = include_bytes!("../../../vendor/mainnet/upshift_gami.wasm");
const DEFIHUB: &[u8] = include_bytes!("../../../vendor/mainnet/upshift_defihub.wasm");

/// Admin and operator calls on the real vault (signatures from its spec).
mod gami {
    use soroban_sdk::{contractclient, contracttype, Address, Env};
    #[contracttype]
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub enum SubaccountType {
        Strategy,
        Wallet,
    }
    #[allow(dead_code)]
    #[contractclient(name = "Client")]
    pub trait Admin {
        fn set_operator(env: Env, admin: Address, new_operator: Address);
        fn add_subaccount(env: Env, admin: Address, subaccount: Address, subaccount_type: SubaccountType);
        fn deposit_to_subaccount(env: Env, operator: Address, subaccount: Address, amount: i128);
        fn pause(env: Env, admin: Address);
        fn propose_admin(env: Env, admin: Address, new_admin: Address, deadline: u64);
    }
}

const ONE: i128 = 1_0000000;

struct W<'a> {
    env: Env,
    admin: Address,
    usdc: Address,
    up: Address,
    vault: PosternVaultClient<'a>,
    adapter: UpshiftAdapterClient<'a>,
    keeper: Address,
}

fn world<'a>(wasm: &[u8]) -> W<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();
    env.ledger().set_sequence_number(100);
    env.ledger().set_timestamp(1_700_000_000);
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let up = env.register(
        wasm,
        (
            String::from_str(&env, "earnUSDC"),
            String::from_str(&env, "eUSDC"),
            usdc.clone(),
            3u32,
            admin.clone(),
        ),
    );
    let gc = gami::Client::new(&env, &up);
    gc.set_operator(&admin, &admin);
    let vault = Address::generate(&env);
    let adapter = env.register(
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
        adapter: UpshiftAdapterClient::new(&env, &adapter),
        keeper: Address::generate(&env),
        admin,
        usdc,
        up,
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

fn flows(wasm: &[u8]) {
    // in and out
    let w = world(wasm);
    let u = fund(&w, 1_000 * ONE);
    assert!(w.adapter.screen().pass);
    assert!(w.adapter.read_signals().is_empty());
    let sh = w.vault.shares(&u);
    assert!(w.vault.withdraw(&u, &sh) >= sh - 2);

    // operator deploys 70% to a wallet, then an admin transfer is proposed:
    // full exit, capped by the idle balance
    let w = world(wasm);
    fund(&w, 1_000 * ONE);
    let gc = gami::Client::new(&w.env, &w.up);
    let wallet = Address::generate(&w.env);
    gc.add_subaccount(&w.admin, &wallet, &gami::SubaccountType::Wallet);
    gc.deposit_to_subaccount(&w.admin, &wallet, &(700 * ONE));
    assert!(has(&w, "idle", SEV_SLOW));
    gc.propose_admin(
        &w.admin,
        &Address::generate(&w.env),
        &(w.env.ledger().timestamp() + 86_400),
    );
    assert!(has(&w, "admin", SEV_FIRM));
    assert_eq!(confirm(&w), 1);
    let r = w.vault.receipt(&0);
    assert!(
        r.position_out >= 299 * ONE && r.position_out <= 300 * ONE,
        "out {}",
        r.position_out
    );
    assert_eq!(w.vault.adapters().get_unchecked(0).status, ST_EXITED);

    // paused: redeem reverts, the rule is recorded and no new money goes in
    let w = world(wasm);
    fund(&w, 1_000 * ONE);
    gami::Client::new(&w.env, &w.up).pause(&w.admin);
    assert!(has(&w, "paused", SEV_FIRM));
    assert!(!w.adapter.screen().pass);
    assert_eq!(confirm(&w), 0);
    assert_eq!(w.vault.adapters().get_unchecked(0).status, ST_EXITED);

    // operator change
    let w = world(wasm);
    fund(&w, 1_000 * ONE);
    gami::Client::new(&w.env, &w.up).set_operator(&w.admin, &Address::generate(&w.env));
    assert_eq!(confirm(&w), 1);
}

#[test]
fn gami_earn_usdc_build() {
    flows(GAMI);
}

#[test]
fn defi_hub_evergreen_build() {
    flows(DEFIHUB);
}
