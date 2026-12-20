//! Postern adapter for Upshift vaults on Stellar (upshift-protocol
//! `august-vault`), which also covers the Gami Labs and Stellar DeFi Hub
//! Evergreen vaults that run Upshift's code.
//!
//! An Upshift vault keeps only part of its assets in the contract; the
//! operator deploys the rest to strategies and wallet subaccounts. A redeem is
//! capped by the vault's idle balance and reverts once the admin pauses the
//! vault. So this adapter treats every early sign of a pause or of an operator
//! moving the goalposts as a full exit, while redeem still works:
//!
//! * `paused`: the vault is paused (too late to redeem; recorded). Full.
//! * `admin`: the admin changed, or an admin transfer is pending. Full.
//! * `operator`: the operator changed. Full.
//! * `wasm`: the vault's code changed (`upgrade`). Full.
//! * `pps`: share price fell more than a set band below its high mark. Full.
//! * `idle`: the vault's idle balance covers less than a set share of this
//!   position. Slow.
//! * `aum_gap`: deployed assets no longer match the wallet-attributed sum
//!   (an escape hatch was used). Slow.
//! * `aum_limits`: the operator's AUM rate limits were loosened. Slow.
#![no_std]
#![allow(clippy::inconsistent_digit_grouping, clippy::zero_prefixed_literal)]

#[cfg(test)]
mod test;
#[cfg(all(test, feature = "mainnet-wasm"))]
mod test_mainnet;

use postern_shared::{math, ExitOut, Screen, Signal, BPS, SEV_FIRM, SEV_FULL, SEV_SLOW};
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contract, contractclient, contracterror, contractimpl, contracttype, panic_with_error, token, vec, Address, BytesN,
    Env, Executable, IntoVal, Symbol, Val, Vec,
};

/// The parts of the Upshift `august-vault` interface this adapter uses
/// (upshift-protocol/stellar-upshift-vault-contracts, contract.rs).
#[contractclient(name = "UpshiftClient")]
pub trait Upshift {
    fn query_asset(env: Env) -> Address;
    fn deposit(env: Env, assets: i128, receiver: Address, from: Address, operator: Address) -> i128;
    fn redeem(env: Env, shares: i128, receiver: Address, owner: Address, operator: Address) -> i128;
    fn convert_to_assets(env: Env, shares: i128) -> i128;
    fn preview_withdraw(env: Env, assets: i128) -> i128;
    fn max_redeem(env: Env, owner: Address) -> i128;
    fn is_paused(env: Env) -> bool;
    fn get_admin(env: Env) -> Address;
    fn get_pending_admin(env: Env) -> Option<Address>;
    fn get_operator(env: Env) -> Option<Address>;
    fn get_deployed_assets(env: Env) -> i128;
    fn get_wallet_deployed_assets(env: Env) -> i128;
    fn get_aum_increase_limit(env: Env) -> u32;
    fn get_aum_decrease_limit(env: Env) -> u32;
    fn decimals(env: Env) -> u32;
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpshiftParams {
    /// Share price drop below its high mark, in bps: full exit.
    pub pps_drop_bps: u32,
    /// Idle balance below this share (bps) of the position: slow warning.
    pub idle_cover_bps: u32,
    /// Screen: accept a vault whose admin can replace its code (`upgrade`).
    /// Upshift vaults are upgradeable, so false keeps this adapter out; an
    /// upgrade and a drain can come in one call, which no exit can beat.
    pub allow_upgrade: bool,
}

#[contracttype]
#[derive(Clone)]
enum Key {
    Owner,
    Vault,
    Asset,
    Params,
    Hash,
    Admin,
    Operator,
    IncLimit,
    DecLimit,
    Shares,
    MaxPps,
    Unit,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum UpshiftAdapterError {
    BadConfig = 200,
    ZeroAmount = 201,
}

const DAY: u32 = 17_280;

fn bump(env: &Env) {
    env.storage().instance().extend_ttl(DAY * 30, DAY * 120);
}

fn get<V: soroban_sdk::TryFromVal<Env, Val>>(env: &Env, k: Key) -> V {
    env.storage().instance().get(&k).unwrap()
}

fn wasm_hash(env: &Env, a: &Address) -> BytesN<32> {
    match a.executable() {
        Some(Executable::Wasm(h)) => h,
        _ => BytesN::from_array(env, &[0; 32]),
    }
}

fn sig(env: &Env, rule: &str, severity: u32, value: i128, limit: i128) -> Signal {
    Signal {
        rule: Symbol::new(env, rule),
        severity,
        value,
        limit,
        shared_risk: false,
    }
}

#[contract]
pub struct UpshiftAdapter;

#[contractimpl]
impl UpshiftAdapter {
    pub fn __constructor(env: Env, owner: Address, vault: Address, params: UpshiftParams) {
        if params.pps_drop_bps == 0 || params.idle_cover_bps > 10_000 {
            panic_with_error!(&env, UpshiftAdapterError::BadConfig);
        }
        let v = UpshiftClient::new(&env, &vault);
        let s = env.storage().instance();
        let unit = 10i128.checked_pow(v.decimals()).expect("overflow");
        s.set(&Key::Owner, &owner);
        s.set(&Key::Vault, &vault);
        s.set(&Key::Asset, &v.query_asset());
        s.set(&Key::Params, &params);
        s.set(&Key::Hash, &wasm_hash(&env, &vault));
        s.set(&Key::Admin, &v.get_admin());
        s.set(&Key::Operator, &v.get_operator());
        s.set(&Key::IncLimit, &v.get_aum_increase_limit());
        s.set(&Key::DecLimit, &v.get_aum_decrease_limit());
        s.set(&Key::Shares, &0i128);
        s.set(&Key::Unit, &unit);
        s.set(&Key::MaxPps, &v.convert_to_assets(&unit));
        bump(&env);
    }

    pub fn underlying(env: Env) -> Address {
        get(&env, Key::Asset)
    }

    pub fn owner(env: Env) -> Address {
        get(&env, Key::Owner)
    }

    pub fn target(env: Env) -> Address {
        get(&env, Key::Vault)
    }

    pub fn shares(env: Env) -> i128 {
        get(&env, Key::Shares)
    }

    pub fn screen(env: Env) -> Screen {
        let v = Self::client(&env);
        let mut reasons = Vec::new(&env);
        let mut warnings = Vec::new(&env);
        if v.is_paused() {
            reasons.push_back(Symbol::new(&env, "paused"));
        }
        if v.get_pending_admin().is_some() {
            reasons.push_back(Symbol::new(&env, "admin_pending"));
        }
        let params: UpshiftParams = get(&env, Key::Params);
        if !params.allow_upgrade {
            reasons.push_back(Symbol::new(&env, "upgradeable"));
        } else {
            warnings.push_back(Symbol::new(&env, "upgradeable"));
        }
        if v.get_deployed_assets() > 0 {
            // Balances in wallet subaccounts are reported by the operator and
            // cannot be checked on chain.
            warnings.push_back(Symbol::new(&env, "operator_reported_aum"));
        }
        Screen {
            pass: reasons.is_empty(),
            reasons,
            warnings,
        }
    }

    pub fn read_signals(env: Env) -> Vec<Signal> {
        let vault: Address = get(&env, Key::Vault);
        let v = UpshiftClient::new(&env, &vault);
        let params: UpshiftParams = get(&env, Key::Params);
        let mut out = Vec::new(&env);

        if v.is_paused() {
            out.push_back(sig(&env, "paused", SEV_FIRM, 1, 0));
        }
        let admin: Address = get(&env, Key::Admin);
        if v.get_admin() != admin || v.get_pending_admin().is_some() {
            out.push_back(sig(&env, "admin", SEV_FIRM, 1, 0));
        }
        let op: Option<Address> = get(&env, Key::Operator);
        if v.get_operator() != op {
            out.push_back(sig(&env, "operator", SEV_FIRM, 1, 0));
        }
        let h: BytesN<32> = get(&env, Key::Hash);
        if wasm_hash(&env, &vault) != h {
            out.push_back(sig(&env, "wasm", SEV_FIRM, 1, 0));
        }

        let unit: i128 = get(&env, Key::Unit);
        let pps = v.convert_to_assets(&unit);
        let max_pps: i128 = get(&env, Key::MaxPps);
        if pps < max_pps {
            let drop = math::mul_div_floor(&env, max_pps - pps, BPS, max_pps);
            if drop >= params.pps_drop_bps as i128 {
                out.push_back(sig(&env, "pps", SEV_FULL, drop, params.pps_drop_bps as i128));
            }
        }

        let shares: i128 = get(&env, Key::Shares);
        if shares > 0 {
            let me = env.current_contract_address();
            let redeemable = v.max_redeem(&me);
            let cover = math::mul_div_floor(&env, redeemable, BPS, shares);
            if cover < params.idle_cover_bps as i128 {
                out.push_back(sig(&env, "idle", SEV_SLOW, cover, params.idle_cover_bps as i128));
            }
        }

        if v.get_deployed_assets() != v.get_wallet_deployed_assets() {
            out.push_back(sig(
                &env,
                "aum_gap",
                SEV_SLOW,
                v.get_deployed_assets(),
                v.get_wallet_deployed_assets(),
            ));
        }
        let inc: u32 = get(&env, Key::IncLimit);
        let dec: u32 = get(&env, Key::DecLimit);
        if v.get_aum_increase_limit() > inc || v.get_aum_decrease_limit() > dec {
            out.push_back(sig(
                &env,
                "aum_limits",
                SEV_SLOW,
                v.get_aum_decrease_limit() as i128,
                dec as i128,
            ));
        }
        // the issuer froze the Upshift vault's, this adapter's or the owner's balance
        let asset: Address = get(&env, Key::Asset);
        let owner: Address = get(&env, Key::Owner);
        let holders = vec![&env, vault.clone(), env.current_contract_address(), owner];
        if let Some(s) = postern_shared::issuer_freeze(&env, &vec![&env, asset], &holders) {
            out.push_back(s);
        }
        out
    }

    /// Record the share price high mark. Permissionless.
    pub fn update(env: Env) {
        bump(&env);
        Self::mark_pps(&env);
    }

    pub fn position_value(env: Env) -> i128 {
        let shares: i128 = get(&env, Key::Shares);
        if shares == 0 {
            return 0;
        }
        Self::client(&env).convert_to_assets(&shares)
    }

    pub fn deposit(env: Env, amount: i128) {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        if amount <= 0 {
            panic_with_error!(&env, UpshiftAdapterError::ZeroAmount);
        }
        // Pull the amount from the owner, which authorizes exactly this
        // transfer: if anything below fails, the funds never left the vault.
        token::Client::new(&env, &Self::underlying(env.clone())).transfer(
            &owner,
            env.current_contract_address(),
            &amount,
        );
        let me = env.current_contract_address();
        let vault: Address = get(&env, Key::Vault);
        let asset: Address = get(&env, Key::Asset);
        // The vault pulls the assets from us (operator == from): authorize
        // that nested transfer only.
        env.authorize_as_current_contract(vec![
            &env,
            InvokerContractAuthEntry::Contract(SubContractInvocation {
                context: ContractContext {
                    contract: asset,
                    fn_name: Symbol::new(&env, "transfer"),
                    args: (me.clone(), vault.clone(), amount).into_val(&env),
                },
                sub_invocations: Vec::new(&env),
            }),
        ]);
        let minted = UpshiftClient::new(&env, &vault).deposit(&amount, &me, &me, &me);
        let shares: i128 = get(&env, Key::Shares);
        env.storage()
            .instance()
            .set(&Key::Shares, &shares.checked_add(minted).expect("overflow"));
        Self::mark_pps(&env);
    }

    pub fn withdraw(env: Env, amount: i128) -> i128 {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        if amount <= 0 {
            return 0;
        }
        let need = Self::client(&env).preview_withdraw(&amount);
        Self::redeem_up_to(&env, &owner, need)
    }

    pub fn exit(env: Env, share_bps: u32) -> ExitOut {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        let shares: i128 = get(&env, Key::Shares);
        let want = if share_bps >= 10_000 {
            shares
        } else {
            math::mul_div_floor(&env, shares, share_bps as i128, BPS)
        };
        let got = Self::redeem_up_to(&env, &owner, want);
        let asset: Address = get(&env, Key::Asset);
        ExitOut {
            tokens: vec![&env, asset],
            amounts: vec![&env, got],
            position_out: got,
        }
    }

    // -----------------------------------------------------------------

    fn client(env: &Env) -> UpshiftClient<'_> {
        let vault: Address = get(env, Key::Vault);
        UpshiftClient::new(env, &vault)
    }

    fn mark_pps(env: &Env) {
        let unit: i128 = get(env, Key::Unit);
        let pps = Self::client(env).convert_to_assets(&unit);
        let max_pps: i128 = get(env, Key::MaxPps);
        if pps > max_pps {
            env.storage().instance().set(&Key::MaxPps, &pps);
        }
    }

    /// Redeem up to `want` shares to `to`, capped by our share count and by
    /// what the vault's idle balance allows now. Returns assets received.
    fn redeem_up_to(env: &Env, to: &Address, want: i128) -> i128 {
        let me = env.current_contract_address();
        let v = Self::client(env);
        let shares: i128 = get(env, Key::Shares);
        let cap = match v.try_max_redeem(&me) {
            Ok(Ok(c)) => c,
            _ => 0,
        };
        let mut n = if want < shares { want } else { shares };
        if n > cap {
            n = cap;
        }
        if n <= 0 {
            return 0;
        }
        let asset: Address = get(env, Key::Asset);
        let tok = token::Client::new(env, &asset);
        let before = tok.balance(to);
        if let Ok(Ok(_)) = v.try_redeem(&n, to, &me, &me) {
            env.storage().instance().set(&Key::Shares, &(shares - n));
        }
        tok.balance(to) - before
    }
}
