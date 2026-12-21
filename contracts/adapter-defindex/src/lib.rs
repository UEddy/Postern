//! Postern adapter for DeFindex vaults (single-asset vaults, such as the
//! USDC vaults on Blend strategies that wallets like Beans build on).
//!
//! The adapter deposits the vault's asset and holds DeFindex vault shares.
//! A DeFindex `withdraw(shares, min_amounts_out, from)` needs only the
//! holder's authorization and has no waiting period; it reverts if a
//! strategy cannot unwind, which the README lists as a limit.
//!
//! Signals, from the vault's public functions:
//! * `pps`: value per share fell more than a set band below its high mark.
//!   Full.
//! * `strategy_paused`: a strategy is paused (a rescue or pause happened).
//!   Full.
//! * `manager`, `emergency`: the manager or emergency manager changed. Full.
//! * `wasm`: the vault's code changed (`upgrade`). Full.
//! * `idle`: the vault's idle share of the asset fell below a set line, so a
//!   withdraw must unwind strategies. Slow.
//! * `strategy_pool`: a strategy that holds money supplies a Blend-interface
//!   pool (listed in `pools` at deploy) that has left Active. Full; firm when
//!   the pool admin set the status (an even status), as in the Blend adapter.
//!
//! Look-through: a DeFindex strategy keeps its pool in its own storage, which
//! another contract cannot read, so the deployer lists each strategy's pool in
//! `pools` (read off chain from the strategy's `Config`). The constructor
//! refuses a key that is not one of the vault's strategies, and DeFindex fixes
//! a vault's strategies when the vault is created. The screen fails a vault
//! whose money sits in a listed pool that is not Active, and warns when only an
//! empty strategy points at one.
#![no_std]
#![allow(clippy::inconsistent_digit_grouping, clippy::zero_prefixed_literal)]

#[cfg(all(test, feature = "mainnet-wasm"))]
mod test;

use postern_shared::{math, ExitOut, Screen, Signal, BPS, SEV_FIRM, SEV_FULL, SEV_SLOW};
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contract, contractclient, contracterror, contractimpl, contracttype, panic_with_error, token, vec, Address, BytesN,
    Env, Executable, IntoVal, Map, String, Symbol, Val, Vec,
};

/// The Blend v2 pool interface (vendored Blend Wasm), for the status of the
/// pools behind the vault's strategies.
#[allow(clippy::too_many_arguments)]
pub mod pool {
    soroban_sdk::contractimport!(file = "../../vendor/blend/pool.wasm");
}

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
pub struct StrategyAllocation {
    pub amount: i128,
    pub paused: bool,
    pub strategy_address: Address,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrentAssetInvestmentAllocation {
    pub asset: Address,
    pub idle_amount: i128,
    pub invested_amount: i128,
    pub strategy_allocations: Vec<StrategyAllocation>,
    pub total_amount: i128,
}

/// DeFindex vault functions used here (paltalabs/defindex vault; checked
/// against the mainnet vault Wasm ae3409a4...). Deposit's return value is
/// read as a raw value, since only the minted share count is used.
#[contractclient(name = "DfxVaultClient")]
pub trait DfxVault {
    fn get_assets(env: Env) -> Vec<AssetStrategySet>;
    fn fetch_total_managed_funds(env: Env) -> Vec<CurrentAssetInvestmentAllocation>;
    fn get_asset_amounts_per_shares(env: Env, vault_shares: i128) -> Vec<i128>;
    fn withdraw(env: Env, withdraw_shares: i128, min_amounts_out: Vec<i128>, from: Address) -> Vec<i128>;
    fn get_manager(env: Env) -> Address;
    fn get_emergency_manager(env: Env) -> Address;
    fn balance(env: Env, id: Address) -> i128;
    fn decimals(env: Env) -> u32;
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DfxParams {
    /// Value per share below its high mark, in bps: full exit.
    pub pps_drop_bps: u32,
    /// Idle share of the vault's asset below this, in bps: slow warning.
    pub idle_min_bps: u32,
    /// Accepted shortfall on withdraw against the quoted amount, in bps.
    pub slippage_bps: u32,
    /// Strategy address to the Blend-interface pool it supplies, for the
    /// look-through. Empty means no look-through.
    pub pools: Map<Address, Address>,
}

#[contracttype]
#[derive(Clone)]
enum Key {
    Owner,
    Vault,
    Asset,
    Params,
    Hash,
    Manager,
    Emergency,
    Shares,
    MaxPps,
    Unit,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum DfxAdapterError {
    BadConfig = 500,
    ZeroAmount = 501,
    NotSingleAsset = 502,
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
pub struct DefindexAdapter;

#[contractimpl]
impl DefindexAdapter {
    pub fn __constructor(env: Env, owner: Address, vault: Address, params: DfxParams) {
        if params.pps_drop_bps == 0 || params.idle_min_bps > 10_000 || params.slippage_bps > 5_000 {
            panic_with_error!(&env, DfxAdapterError::BadConfig);
        }
        let v = DfxVaultClient::new(&env, &vault);
        let assets = v.get_assets();
        if assets.len() != 1 {
            panic_with_error!(&env, DfxAdapterError::NotSingleAsset);
        }
        // every listed strategy must be one of the vault's own
        let strategies = assets.get_unchecked(0).strategies;
        for st in params.pools.keys().iter() {
            if !strategies.iter().any(|x| x.address == st) {
                panic_with_error!(&env, DfxAdapterError::BadConfig);
            }
        }
        let unit = 10i128.checked_pow(v.decimals()).expect("overflow");
        let s = env.storage().instance();
        s.set(&Key::Owner, &owner);
        s.set(&Key::Vault, &vault);
        s.set(&Key::Asset, &assets.get_unchecked(0).address);
        s.set(&Key::Params, &params);
        s.set(&Key::Hash, &wasm_hash(&env, &vault));
        s.set(&Key::Manager, &v.get_manager());
        s.set(&Key::Emergency, &v.get_emergency_manager());
        s.set(&Key::Shares, &0i128);
        s.set(&Key::Unit, &unit);
        s.set(&Key::MaxPps, &Self::pps(&env, &v, unit));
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
        for set in v.get_assets().iter() {
            for st in set.strategies.iter() {
                if st.paused {
                    reasons.push_back(Symbol::new(&env, "strategy_paused"));
                }
            }
        }
        let vault: Address = get(&env, Key::Vault);
        // An upgradable vault can change code; that is watched, not refused.
        if wasm_hash(&env, &vault) == BytesN::from_array(&env, &[0; 32]) {
            reasons.push_back(Symbol::new(&env, "no_code"));
        }
        let (funded, idle) = Self::pools_not_active(&env, &v);
        if !funded.is_empty() {
            reasons.push_back(Symbol::new(&env, "strategy_pool_not_active"));
        }
        if !idle.is_empty() {
            warnings.push_back(Symbol::new(&env, "empty_strategy_pool_not_active"));
        }
        warnings.push_back(Symbol::new(&env, "withdraw_needs_strategy_unwind"));
        Screen {
            pass: reasons.is_empty(),
            reasons,
            warnings,
        }
    }

    pub fn read_signals(env: Env) -> Vec<Signal> {
        let vault: Address = get(&env, Key::Vault);
        let v = DfxVaultClient::new(&env, &vault);
        let params: DfxParams = get(&env, Key::Params);
        let mut out = Vec::new(&env);

        let unit: i128 = get(&env, Key::Unit);
        let pps = Self::pps(&env, &v, unit);
        let max_pps: i128 = get(&env, Key::MaxPps);
        if pps < max_pps && max_pps > 0 {
            let drop = math::mul_div_floor(&env, max_pps - pps, BPS, max_pps);
            if drop >= params.pps_drop_bps as i128 {
                out.push_back(sig(&env, "pps", SEV_FULL, drop, params.pps_drop_bps as i128));
            }
        }

        let mut paused = 0;
        for set in v.get_assets().iter() {
            for st in set.strategies.iter() {
                if st.paused {
                    paused += 1;
                }
            }
        }
        if paused > 0 {
            out.push_back(sig(&env, "strategy_paused", SEV_FIRM, paused, 0));
        }

        // a pool behind a strategy that holds money left Active
        let (funded, _) = Self::pools_not_active(&env, &v);
        if let Some(worst) = funded.iter().max() {
            let sev = if worst.is_multiple_of(2) { SEV_FIRM } else { SEV_FULL };
            out.push_back(sig(&env, "strategy_pool", sev, worst as i128, 1));
        }

        let m: Address = get(&env, Key::Manager);
        if v.get_manager() != m {
            out.push_back(sig(&env, "manager", SEV_FIRM, 1, 0));
        }
        let e: Address = get(&env, Key::Emergency);
        if v.get_emergency_manager() != e {
            out.push_back(sig(&env, "emergency", SEV_FIRM, 1, 0));
        }
        let h: BytesN<32> = get(&env, Key::Hash);
        if wasm_hash(&env, &vault) != h {
            out.push_back(sig(&env, "wasm", SEV_FIRM, 0, 0));
        }

        if let Some(f) = v.fetch_total_managed_funds().first() {
            if f.total_amount > 0 {
                let idle = math::mul_div_floor(&env, f.idle_amount, BPS, f.total_amount);
                if idle < params.idle_min_bps as i128 {
                    out.push_back(sig(&env, "idle", SEV_SLOW, idle, params.idle_min_bps as i128));
                }
            }
        }
        // the issuer froze the DeFindex vault's, this adapter's or the owner's balance
        let asset: Address = get(&env, Key::Asset);
        let owner: Address = get(&env, Key::Owner);
        let holders = vec![&env, vault.clone(), env.current_contract_address(), owner];
        if let Some(s) = postern_shared::issuer_freeze(&env, &vec![&env, asset], &holders) {
            out.push_back(s);
        }
        out
    }

    /// Record the per-share value high mark. Permissionless.
    pub fn update(env: Env) {
        bump(&env);
        Self::mark_pps(&env);
    }

    pub fn position_value(env: Env) -> i128 {
        let shares: i128 = get(&env, Key::Shares);
        if shares == 0 {
            return 0;
        }
        Self::client(&env)
            .get_asset_amounts_per_shares(&shares)
            .first()
            .unwrap_or(0)
    }

    pub fn deposit(env: Env, amount: i128) {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        if amount <= 0 {
            panic_with_error!(&env, DfxAdapterError::ZeroAmount);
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
        let v = DfxVaultClient::new(&env, &vault);
        let before = v.balance(&me);
        // The vault pulls the asset from us: authorize that transfer only.
        // (The authorization covers the very next contract call.)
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
        let args: Vec<Val> = vec![
            &env,
            vec![&env, amount].into_val(&env),
            vec![&env, 0i128].into_val(&env),
            me.clone().into_val(&env),
            true.into_val(&env),
        ];
        env.invoke_contract::<Val>(&vault, &Symbol::new(&env, "deposit"), args);
        let minted = v.balance(&me) - before;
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
        let shares: i128 = get(&env, Key::Shares);
        let value = Self::position_value(env.clone());
        if value <= 0 {
            return 0;
        }
        let n = if amount >= value {
            shares
        } else {
            math::mul_div_ceil(&env, shares, amount, value)
        };
        Self::redeem(&env, &owner, n)
    }

    pub fn exit(env: Env, share_bps: u32) -> ExitOut {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        let shares: i128 = get(&env, Key::Shares);
        let n = if share_bps >= 10_000 {
            shares
        } else {
            math::mul_div_floor(&env, shares, share_bps as i128, BPS)
        };
        let got = Self::redeem(&env, &owner, n);
        let asset: Address = get(&env, Key::Asset);
        ExitOut {
            tokens: vec![&env, asset],
            amounts: vec![&env, got],
            position_out: got,
        }
    }

    // -----------------------------------------------------------------

    fn client(env: &Env) -> DfxVaultClient<'_> {
        let vault: Address = get(env, Key::Vault);
        DfxVaultClient::new(env, &vault)
    }

    /// Statuses of listed pools that are not Active: those behind a strategy
    /// that holds money, then those behind an empty one. A pool that cannot be
    /// read counts as not Active (status 0 is never returned for it).
    fn pools_not_active(env: &Env, v: &DfxVaultClient) -> (Vec<u32>, Vec<u32>) {
        let params: DfxParams = get(env, Key::Params);
        let mut funded = Vec::new(env);
        let mut idle = Vec::new(env);
        if params.pools.is_empty() {
            return (funded, idle);
        }
        let mut held: Map<Address, i128> = Map::new(env);
        if let Some(f) = v.fetch_total_managed_funds().first() {
            for a in f.strategy_allocations.iter() {
                held.set(a.strategy_address.clone(), a.amount);
            }
        }
        for (st, p) in params.pools.iter() {
            let status = match pool::Client::new(env, &p).try_get_config() {
                Ok(Ok(cfg)) => cfg.status,
                // unreadable: treated as frozen by its admin, the worst case
                _ => 4,
            };
            if status > 1 {
                if held.get(st).unwrap_or(0) > 0 {
                    funded.push_back(status);
                } else {
                    idle.push_back(status);
                }
            }
        }
        (funded, idle)
    }

    fn pps(_env: &Env, v: &DfxVaultClient, unit: i128) -> i128 {
        match v.try_get_asset_amounts_per_shares(&unit) {
            Ok(Ok(a)) => a.first().unwrap_or(0),
            _ => 0,
        }
    }

    fn mark_pps(env: &Env) {
        let unit: i128 = get(env, Key::Unit);
        let pps = Self::pps(env, &Self::client(env), unit);
        let max_pps: i128 = get(env, Key::MaxPps);
        if pps > max_pps {
            env.storage().instance().set(&Key::MaxPps, &pps);
        }
    }

    /// Burn `n` vault shares; the vault pays the asset to us and we forward it.
    fn redeem(env: &Env, to: &Address, n: i128) -> i128 {
        if n <= 0 {
            return 0;
        }
        let me = env.current_contract_address();
        let v = Self::client(env);
        let params: DfxParams = get(env, Key::Params);
        let quote = v.get_asset_amounts_per_shares(&n).first().unwrap_or(0);
        let min = math::mul_div_floor(env, quote, BPS - params.slippage_bps as i128, BPS);
        let asset: Address = get(env, Key::Asset);
        let tok = token::Client::new(env, &asset);
        let before = tok.balance(&me);
        match v.try_withdraw(&n, &vec![env, min], &me) {
            Ok(Ok(_)) => {}
            _ => return 0,
        }
        let shares: i128 = get(env, Key::Shares);
        env.storage().instance().set(&Key::Shares, &(shares - n));
        let got = tok.balance(&me) - before;
        if got > 0 {
            tok.transfer(&me, to, &got);
        }
        got
    }
}
