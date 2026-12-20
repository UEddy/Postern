#![cfg(test)]
//! Upshift adapter tests against a model of Upshift's `august-vault`
//! (deposit, redeem capped by idle balance, pause, admin and operator
//! changes, AUM limits). The model follows upshift-protocol's contract.rs.
//! test_mainnet.rs runs the same flows against the real mainnet Wasm.

extern crate std;

use crate::{UpshiftAdapter, UpshiftAdapterClient, UpshiftParams};
use postern_shared::{SEV_FIRM, SEV_FULL, SEV_SLOW};
use postern_vault::{PosternVault, PosternVaultClient, Tier, ST_EXITED};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, panic_with_error,
    testutils::{Address as _, Ledger as _},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, Symbol, Vec,
};

const ONE: i128 = 1_0000000;

// -------------------------------------------------------------------
// Model of august-vault
// -------------------------------------------------------------------

#[contracttype]
enum UKey {
    Asset,
    Admin,
    Pending,
    Operator,
    Paused,
    Deployed,
    Wallet,
    Inc,
    Dec,
    Supply,
    Bal(Address),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum UErr {
    Paused = 1,
    ExceededMaxRedeem = 2,
}

#[contract]
pub struct ModelVault;

const OFFSET: i128 = 1_000; // decimals offset of 3, as Upshift uses for inflation protection

#[contractimpl]
impl ModelVault {
    pub fn __constructor(env: Env, asset: Address, admin: Address, operator: Address) {
        let s = env.storage().instance();
        s.set(&UKey::Asset, &asset);
        s.set(&UKey::Admin, &admin);
        s.set(&UKey::Operator, &operator);
        s.set(&UKey::Paused, &false);
        s.set(&UKey::Deployed, &0i128);
        s.set(&UKey::Wallet, &0i128);
        s.set(&UKey::Inc, &100u32);
        s.set(&UKey::Dec, &100u32);
        s.set(&UKey::Supply, &0i128);
    }
    fn local(env: &Env) -> i128 {
        TokenClient::new(env, &Self::query_asset(env.clone())).balance(&env.current_contract_address())
    }
    fn total(env: &Env) -> i128 {
        Self::local(env) + env.storage().instance().get::<_, i128>(&UKey::Deployed).unwrap()
    }
    fn supply(env: &Env) -> i128 {
        env.storage().instance().get(&UKey::Supply).unwrap()
    }
    pub fn query_asset(env: Env) -> Address {
        env.storage().instance().get(&UKey::Asset).unwrap()
    }
    pub fn decimals(_env: Env) -> u32 {
        10
    }
    pub fn balance(env: Env, a: Address) -> i128 {
        env.storage().persistent().get(&UKey::Bal(a)).unwrap_or(0)
    }
    pub fn convert_to_assets(env: Env, shares: i128) -> i128 {
        shares * (Self::total(&env) + 1) / (Self::supply(&env) + OFFSET)
    }
    pub fn convert_to_shares(env: Env, assets: i128) -> i128 {
        assets * (Self::supply(&env) + OFFSET) / (Self::total(&env) + 1)
    }
    pub fn preview_withdraw(env: Env, assets: i128) -> i128 {
        let n = assets * (Self::supply(&env) + OFFSET);
        let d = Self::total(&env) + 1;
        (n + d - 1) / d
    }
    pub fn max_redeem(env: Env, owner: Address) -> i128 {
        if Self::is_paused(env.clone()) {
            return 0;
        }
        let local = Self::local(&env);
        let for_local = Self::convert_to_shares(env.clone(), local);
        let mine = Self::balance(env, owner);
        if mine < for_local {
            mine
        } else {
            for_local
        }
    }
    pub fn deposit(env: Env, assets: i128, receiver: Address, from: Address, operator: Address) -> i128 {
        if Self::is_paused(env.clone()) {
            panic_with_error!(&env, UErr::Paused);
        }
        operator.require_auth();
        let shares = Self::convert_to_shares(env.clone(), assets);
        TokenClient::new(&env, &Self::query_asset(env.clone())).transfer(
            &from,
            env.current_contract_address(),
            &assets,
        );
        let b = Self::balance(env.clone(), receiver.clone());
        env.storage().persistent().set(&UKey::Bal(receiver), &(b + shares));
        env.storage()
            .instance()
            .set(&UKey::Supply, &(Self::supply(&env) + shares));
        shares
    }
    pub fn redeem(env: Env, shares: i128, receiver: Address, owner: Address, operator: Address) -> i128 {
        if Self::is_paused(env.clone()) {
            panic_with_error!(&env, UErr::Paused);
        }
        operator.require_auth();
        assert!(owner == operator);
        if shares > Self::max_redeem(env.clone(), owner.clone()) {
            panic_with_error!(&env, UErr::ExceededMaxRedeem);
        }
        let assets = Self::convert_to_assets(env.clone(), shares);
        let b = Self::balance(env.clone(), owner.clone());
        env.storage().persistent().set(&UKey::Bal(owner), &(b - shares));
        env.storage()
            .instance()
            .set(&UKey::Supply, &(Self::supply(&env) - shares));
        TokenClient::new(&env, &Self::query_asset(env.clone())).transfer(
            &env.current_contract_address(),
            &receiver,
            &assets,
        );
        assets
    }
    pub fn is_paused(env: Env) -> bool {
        env.storage().instance().get(&UKey::Paused).unwrap()
    }
    pub fn pause(env: Env) {
        env.storage().instance().set(&UKey::Paused, &true);
    }
    pub fn get_admin(env: Env) -> Address {
        env.storage().instance().get(&UKey::Admin).unwrap()
    }
    pub fn get_pending_admin(env: Env) -> Option<Address> {
        env.storage().instance().get(&UKey::Pending)
    }
    pub fn propose_admin(env: Env, new_admin: Address) {
        env.storage().instance().set(&UKey::Pending, &new_admin);
    }
    pub fn get_operator(env: Env) -> Option<Address> {
        env.storage().instance().get(&UKey::Operator)
    }
    pub fn set_operator(env: Env, op: Address) {
        env.storage().instance().set(&UKey::Operator, &op);
    }
    pub fn get_deployed_assets(env: Env) -> i128 {
        env.storage().instance().get(&UKey::Deployed).unwrap()
    }
    pub fn get_wallet_deployed_assets(env: Env) -> i128 {
        env.storage().instance().get(&UKey::Wallet).unwrap()
    }
    pub fn get_aum_increase_limit(env: Env) -> u32 {
        env.storage().instance().get(&UKey::Inc).unwrap()
    }
    pub fn get_aum_decrease_limit(env: Env) -> u32 {
        env.storage().instance().get(&UKey::Dec).unwrap()
    }
    pub fn set_aum_limits(env: Env, inc: u32, dec: u32) {
        env.storage().instance().set(&UKey::Inc, &inc);
        env.storage().instance().set(&UKey::Dec, &dec);
    }
    /// Operator sends idle funds to a wallet subaccount.
    pub fn deploy_to_wallet(env: Env, to: Address, amount: i128) {
        TokenClient::new(&env, &Self::query_asset(env.clone())).transfer(&env.current_contract_address(), &to, &amount);
        let d = Self::get_deployed_assets(env.clone()) + amount;
        env.storage().instance().set(&UKey::Deployed, &d);
        env.storage().instance().set(&UKey::Wallet, &d);
    }
    /// Operator reports a loss on deployed funds (update_deployed_assets).
    pub fn report_deployed(env: Env, amount: i128, also_wallet: bool) {
        env.storage().instance().set(&UKey::Deployed, &amount);
        if also_wallet {
            env.storage().instance().set(&UKey::Wallet, &amount);
        }
    }
}

// -------------------------------------------------------------------

struct W<'a> {
    env: Env,
    usdc: Address,
    model: ModelVaultClient<'a>,
    vault: PosternVaultClient<'a>,
    adapter: UpshiftAdapterClient<'a>,
    keeper: Address,
    wallet: Address,
}

fn world<'a>() -> W<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_sequence_number(100);
    let admin = Address::generate(&env);
    let usdc = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let model = env.register(ModelVault, (usdc.clone(), admin.clone(), admin.clone()));
    let vault = Address::generate(&env);
    let adapter = env.register(
        UpshiftAdapter,
        (
            vault.clone(),
            model.clone(),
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
        model: ModelVaultClient::new(&env, &model),
        vault: PosternVaultClient::new(&env, &vault),
        adapter: UpshiftAdapterClient::new(&env, &adapter),
        keeper: Address::generate(&env),
        wallet: Address::generate(&env),
        usdc,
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

fn rules(w: &W) -> std::vec::Vec<(Symbol, u32)> {
    w.adapter.read_signals().iter().map(|s| (s.rule, s.severity)).collect()
}

fn has(w: &W, rule: &str, sev: u32) -> bool {
    rules(w).contains(&(Symbol::new(&w.env, rule), sev))
}

#[test]
fn deposit_and_withdraw_through_upshift() {
    let w = world();
    let u = fund(&w, 1_000 * ONE);
    assert!(w.adapter.shares() > 0);
    assert!((w.adapter.position_value() - 1_000 * ONE).abs() <= 1);
    assert!(w.adapter.screen().pass);
    assert!(rules(&w).is_empty());
    let sh = w.vault.shares(&u);
    let back = w.vault.withdraw(&u, &sh);
    assert!(back >= sh - 2);
}

#[test]
fn pending_admin_is_a_full_exit_before_any_pause() {
    let w = world();
    fund(&w, 1_000 * ONE);
    w.model.propose_admin(&Address::generate(&w.env));
    assert_eq!(rules(&w).len(), 1);
    assert!(has(&w, "admin", SEV_FIRM));
    assert_eq!(confirm(&w), 1);
    assert!(w.adapter.position_value() <= 1);
    assert_eq!(w.vault.adapters().get_unchecked(0).status, ST_EXITED);
    assert!(w.vault.idle() >= 999 * ONE);
}

#[test]
fn operator_change_exits() {
    let w = world();
    fund(&w, 1_000 * ONE);
    w.model.set_operator(&Address::generate(&w.env));
    assert_eq!(confirm(&w), 1);
}

#[test]
fn paused_vault_is_recorded_but_cannot_be_left() {
    // Honest limit: once paused, redeem reverts. The rule still fires, the
    // vault marks the adapter exited and no new deposit goes in.
    let w = world();
    fund(&w, 1_000 * ONE);
    w.model.pause();
    assert!(!w.adapter.screen().pass);
    assert_eq!(confirm(&w), 0);
    assert_eq!(w.vault.adapters().get_unchecked(0).status, ST_EXITED);
    assert!(w.adapter.position_value() > 0);
}

#[test]
fn exit_is_capped_by_idle_balance() {
    let w = world();
    fund(&w, 1_000 * ONE);
    // operator deploys 70% to a wallet subaccount
    w.model.deploy_to_wallet(&w.wallet, &(700 * ONE));
    assert!(has(&w, "idle", SEV_SLOW));
    w.model.propose_admin(&Address::generate(&w.env));
    assert_eq!(confirm(&w), 1);
    let rc = w.vault.receipt(&0);
    assert!(rc.position_out <= 300 * ONE && rc.position_out >= 299 * ONE);
    assert!(rc.position_left >= 699 * ONE);
}

#[test]
fn share_price_drop_exits() {
    let w = world();
    fund(&w, 1_000 * ONE);
    w.model.deploy_to_wallet(&w.wallet, &(100 * ONE));
    w.adapter.update();
    // operator reports 50 of the 100 deployed lost
    w.model.report_deployed(&(50 * ONE), &true);
    assert!(has(&w, "pps", SEV_FULL));
}

#[test]
fn escape_hatch_and_loosened_limits_are_slow_warnings() {
    let w = world();
    fund(&w, 1_000 * ONE);
    w.model.report_deployed(&(10 * ONE), &false);
    w.model.set_aum_limits(&5_000, &5_000);
    assert!(has(&w, "aum_gap", SEV_SLOW));
    assert!(has(&w, "aum_limits", SEV_SLOW));
}

#[test]
fn unsolicited_share_transfer_is_ignored() {
    // position value uses the adapter's own share count, not balance()
    let w = world();
    fund(&w, 100 * ONE);
    let before = w.adapter.position_value();
    let other = Address::generate(&w.env);
    StellarAssetClient::new(&w.env, &w.usdc).mint(&other, &(500 * ONE));
    w.model.deposit(&(500 * ONE), &w.adapter.address, &other, &other);
    assert!((w.adapter.position_value() - before).abs() <= 1);
}

#[test]
fn an_upgradeable_vault_fails_a_strict_screen() {
    // Upshift vaults can be replaced by their admin, and an upgrade and a
    // drain can come in one call. A tier that refuses that keeps out.
    let w = world();
    assert!(w.adapter.screen().pass);
    assert!(w.adapter.screen().warnings.contains(Symbol::new(&w.env, "upgradeable")));
    let strict = w.env.register(
        UpshiftAdapter,
        (
            w.vault.address.clone(),
            w.model.address.clone(),
            UpshiftParams {
                pps_drop_bps: 200,
                idle_cover_bps: 5_000,
                allow_upgrade: false,
            },
        ),
    );
    let s = UpshiftAdapterClient::new(&w.env, &strict).screen();
    assert!(!s.pass);
    assert!(s.reasons.contains(Symbol::new(&w.env, "upgradeable")));
}
