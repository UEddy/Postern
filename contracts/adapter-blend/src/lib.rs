//! Postern adapter for Blend v2 pools and their forks that keep the Blend v2
//! interface (Blend v2.1, Templar Precept, BLNT V3).
//!
//! The adapter holds one non-collateral supply position for its owner vault.
//! It reads only public pool, backstop and oracle functions:
//!
//! * `status`: the pool left Active (`get_config().status` above 1). Full exit.
//! * `q4w`: backstop withdrawals queued (`pool_data(pool).q4w_pct`). Slow,
//!   then full above the second threshold. Shared risk: Blend backstops share
//!   the same Comet LP token, so the vault never moves to another Blend pool.
//! * `util`: utilization of the supplied reserve. Slow.
//! * `price`: the pool oracle's price for a watched collateral asset moved
//!   beyond a band around a rate limited reference. Full.
//! * `oracle`: the pool oracle returned no price for a watched asset. Slow.
//! * `brate`: the supplied reserve's b_rate fell, so bad debt was socialised
//!   to suppliers. Full.
//! * `wasm`, `oracle_wasm`, `oracle_swap`: the pool or its oracle changed code,
//!   or the pool now points at another oracle. Full.
//!
//! The entry screen fails a pool whose oracle does not enforce a maximum price
//! age, whose collateral includes a thin asset (not on the allowlist) carrying
//! more than a small share of the pool's borrowable liquidity, or whose status
//! is not Active.
#![no_std]
#![allow(
    clippy::inconsistent_digit_grouping,
    clippy::zero_prefixed_literal,
    clippy::too_many_arguments
)]

#[cfg(test)]
mod test;

use postern_shared::{math, ExitOut, Screen, Signal, BPS, SEV_FULL, SEV_SLOW};
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contract, contractclient, contracterror, contractimpl, contracttype, panic_with_error, token, vec, Address, BytesN,
    Env, Executable, IntoVal, Symbol, Val, Vec,
};

pub mod pool {
    soroban_sdk::contractimport!(file = "../../vendor/blend/pool.wasm");
}
pub mod backstop {
    soroban_sdk::contractimport!(file = "../../vendor/blend/backstop.wasm");
}

/// Blend v2 fixed point scale for b_rate and d_rate.
const SCALAR_12: i128 = 1_000_000_000_000;
/// Blend v2 fixed point scale for factors and q4w_pct.
const SCALAR_7: i128 = 10_000_000;
const REQ_SUPPLY: u32 = 0;
const REQ_WITHDRAW: u32 = 1;

/// SEP-40 asset, as read by Blend pools.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OracleAsset {
    Stellar(Address),
    Other(Symbol),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

#[contractclient(name = "OracleClient")]
pub trait Sep40 {
    fn lastprice(env: Env, asset: OracleAsset) -> Option<PriceData>;
    fn decimals(env: Env) -> u32;
}

/// Fixed rules for one adapter instance.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BlendParams {
    /// Backstop queued for withdrawal, in bps: slow warning.
    pub q4w_slow_bps: u32,
    /// Backstop queued for withdrawal, in bps: full exit.
    pub q4w_full_bps: u32,
    /// Utilization of the supplied reserve, in bps: slow warning.
    pub util_slow_bps: u32,
    /// Oracle price away from the reference, in bps: full exit.
    pub price_full_bps: u32,
    /// Seconds between reference updates.
    pub ref_interval: u64,
    /// Largest move of a reference per update, in bps.
    pub ref_max_move_bps: u32,
    /// Collateral assets whose oracle price is watched.
    pub watch: Vec<Address>,
    /// Screen: the oracle must enforce a max age no longer than this (seconds).
    pub max_oracle_age: u64,
    /// Screen: deep-market collateral that may carry any share.
    pub allow: Vec<Address>,
    /// Screen: collateral above this share (bps) of borrowable liquidity must be allowlisted.
    pub exposure_bps: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefPrice {
    pub price: i128,
    pub time: u64,
}

#[contracttype]
#[derive(Clone)]
enum Key {
    Owner,
    Pool,
    Asset,
    Backstop,
    Params,
    PoolHash,
    Oracle,
    OracleHash,
    BTokens,
    MaxBRate,
    Ref(Address),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum BlendAdapterError {
    BadConfig = 100,
    NoPrice = 101,
    ZeroAmount = 102,
}

const DAY: u32 = 17_280;

#[contract]
pub struct BlendAdapter;

fn wasm_hash(env: &Env, a: &Address) -> BytesN<32> {
    match a.executable() {
        Some(Executable::Wasm(h)) => h,
        _ => BytesN::from_array(env, &[0; 32]),
    }
}

fn sig(env: &Env, rule: &str, severity: u32, value: i128, limit: i128, shared: bool) -> Signal {
    Signal {
        rule: Symbol::new(env, rule),
        severity,
        value,
        limit,
        shared_risk: shared,
    }
}

fn bump(env: &Env) {
    env.storage().instance().extend_ttl(DAY * 30, DAY * 120);
}

fn get<V: soroban_sdk::TryFromVal<Env, Val>>(env: &Env, k: Key) -> V {
    env.storage().instance().get(&k).unwrap()
}

#[contractimpl]
impl BlendAdapter {
    /// * `owner` - the vault this adapter works for.
    /// * `pool` - a Blend v2 interface pool.
    /// * `asset` - the reserve to supply (the vault's underlying).
    /// * `backstop` - the backstop contract that insures `pool`.
    pub fn __constructor(
        env: Env,
        owner: Address,
        pool: Address,
        asset: Address,
        backstop: Address,
        params: BlendParams,
    ) {
        if params.q4w_slow_bps == 0
            || params.q4w_full_bps < params.q4w_slow_bps
            || params.price_full_bps == 0
            || params.ref_max_move_bps == 0
            || params.ref_interval == 0
            || params.exposure_bps == 0
            || params.exposure_bps > 10_000
        {
            panic_with_error!(&env, BlendAdapterError::BadConfig);
        }
        let p = pool::Client::new(&env, &pool);
        let cfg = p.get_config();
        // The asset must be a reserve of the pool (get_reserve panics otherwise).
        let reserve = p.get_reserve(&asset);
        let s = env.storage().instance();
        s.set(&Key::Owner, &owner);
        s.set(&Key::Pool, &pool);
        s.set(&Key::Asset, &asset);
        s.set(&Key::Backstop, &backstop);
        s.set(&Key::PoolHash, &wasm_hash(&env, &pool));
        s.set(&Key::OracleHash, &wasm_hash(&env, &cfg.oracle));
        s.set(&Key::Oracle, &cfg.oracle);
        s.set(&Key::BTokens, &0i128);
        s.set(&Key::MaxBRate, &reserve.data.b_rate);
        let oracle = OracleClient::new(&env, &cfg.oracle);
        let now = env.ledger().timestamp();
        for a in params.watch.iter() {
            match oracle.lastprice(&OracleAsset::Stellar(a.clone())) {
                Some(pd) => s.set(
                    &Key::Ref(a.clone()),
                    &RefPrice {
                        price: pd.price,
                        time: now,
                    },
                ),
                None => panic_with_error!(&env, BlendAdapterError::NoPrice),
            }
        }
        s.set(&Key::Params, &params);
        bump(&env);
    }

    pub fn underlying(env: Env) -> Address {
        get(&env, Key::Asset)
    }

    pub fn owner(env: Env) -> Address {
        get(&env, Key::Owner)
    }

    pub fn target(env: Env) -> Address {
        get(&env, Key::Pool)
    }

    pub fn params(env: Env) -> BlendParams {
        get(&env, Key::Params)
    }

    pub fn reference(env: Env, asset: Address) -> Option<RefPrice> {
        env.storage().instance().get(&Key::Ref(asset))
    }

    pub fn b_tokens(env: Env) -> i128 {
        get(&env, Key::BTokens)
    }

    /// Entry screen. Reasons fail it; warnings are shown but do not.
    pub fn screen(env: Env) -> Screen {
        let pool_addr: Address = get(&env, Key::Pool);
        let params: BlendParams = get(&env, Key::Params);
        let p = pool::Client::new(&env, &pool_addr);
        let cfg = p.get_config();
        let mut reasons = Vec::new(&env);
        let mut warnings = Vec::new(&env);

        // (c) the pool must be Active
        if cfg.status > 1 {
            reasons.push_back(Symbol::new(&env, "not_active"));
        }

        // (a) the oracle must enforce a max age
        let age = env.try_invoke_contract::<u64, soroban_sdk::Error>(
            &cfg.oracle,
            &Symbol::new(&env, "max_age"),
            Vec::<Val>::new(&env),
        );
        match age {
            Ok(Ok(a)) if a > 0 && a <= params.max_oracle_age => {}
            Ok(Ok(_)) => reasons.push_back(Symbol::new(&env, "oracle_age_too_long")),
            _ => reasons.push_back(Symbol::new(&env, "oracle_no_max_age")),
        }
        // A single price source is a warning, not a failure.
        if let Ok(Ok(srcs)) = env.try_invoke_contract::<Vec<Val>, soroban_sdk::Error>(
            &cfg.oracle,
            &Symbol::new(&env, "oracles"),
            Vec::<Val>::new(&env),
        ) {
            if srcs.len() == 1 {
                warnings.push_back(Symbol::new(&env, "single_oracle_source"));
            }
        }

        // (b) measured collateral exposure of thin assets
        let oracle = OracleClient::new(&env, &cfg.oracle);
        let mut borrowable: i128 = 0;
        let mut coll: Vec<(Address, i128)> = Vec::new(&env);
        let mut priced = true;
        for a in p.get_reserve_list().iter() {
            let r = p.get_reserve(&a);
            let supply = math::mul_div_floor(&env, r.data.b_supply, r.data.b_rate, SCALAR_12);
            let liab = math::mul_div_floor(&env, r.data.d_supply, r.data.d_rate, SCALAR_12);
            let price = match oracle.try_lastprice(&OracleAsset::Stellar(a.clone())) {
                Ok(Ok(Some(pd))) => pd.price,
                _ => {
                    if r.config.c_factor > 0 {
                        priced = false;
                    }
                    continue;
                }
            };
            let unit = 10i128.checked_pow(r.config.decimals).expect("overflow");
            if r.config.l_factor > 0 && supply > liab {
                borrowable += math::mul_div_floor(&env, supply - liab, price, unit);
            }
            if r.config.c_factor > 0 {
                let value = math::mul_div_floor(&env, supply, price, unit);
                coll.push_back((
                    a.clone(),
                    math::mul_div_floor(&env, value, r.config.c_factor as i128, SCALAR_7),
                ));
            }
        }
        if !priced {
            reasons.push_back(Symbol::new(&env, "collateral_unpriced"));
        }
        let mut thin = false;
        for (a, v) in coll.iter() {
            if params.allow.contains(&a) {
                continue;
            }
            // v / borrowable > exposure_bps / 10000
            if v.checked_mul(BPS).expect("overflow")
                > borrowable.checked_mul(params.exposure_bps as i128).expect("overflow")
            {
                thin = true;
            }
        }
        if thin {
            reasons.push_back(Symbol::new(&env, "thin_collateral"));
        }
        Screen {
            pass: reasons.is_empty(),
            reasons,
            warnings,
        }
    }

    /// Every rule that fires now.
    pub fn read_signals(env: Env) -> Vec<Signal> {
        let pool_addr: Address = get(&env, Key::Pool);
        let asset: Address = get(&env, Key::Asset);
        let params: BlendParams = get(&env, Key::Params);
        let p = pool::Client::new(&env, &pool_addr);
        let cfg = p.get_config();
        let mut out = Vec::new(&env);

        if cfg.status > 1 {
            out.push_back(sig(&env, "status", SEV_FULL, cfg.status as i128, 1, false));
        }

        let backstop_addr: Address = get(&env, Key::Backstop);
        let bd = backstop::Client::new(&env, &backstop_addr).pool_data(&pool_addr);
        let q4w_bps = bd.q4w_pct / 1_000;
        if q4w_bps >= params.q4w_full_bps as i128 {
            out.push_back(sig(&env, "q4w", SEV_FULL, q4w_bps, params.q4w_full_bps as i128, true));
        } else if q4w_bps >= params.q4w_slow_bps as i128 {
            out.push_back(sig(&env, "q4w", SEV_SLOW, q4w_bps, params.q4w_slow_bps as i128, true));
        }

        let r = p.get_reserve(&asset);
        let supply = math::mul_div_floor(&env, r.data.b_supply, r.data.b_rate, SCALAR_12);
        let liab = math::mul_div_ceil(&env, r.data.d_supply, r.data.d_rate, SCALAR_12);
        if supply > 0 {
            let util_bps = math::mul_div_floor(&env, liab, BPS, supply);
            if util_bps >= params.util_slow_bps as i128 {
                out.push_back(sig(
                    &env,
                    "util",
                    SEV_SLOW,
                    util_bps,
                    params.util_slow_bps as i128,
                    false,
                ));
            }
        }

        let max_b: i128 = get(&env, Key::MaxBRate);
        if r.data.b_rate < max_b {
            out.push_back(sig(&env, "brate", SEV_FULL, r.data.b_rate, max_b, false));
        }

        let stored_oracle: Address = get(&env, Key::Oracle);
        if cfg.oracle != stored_oracle {
            out.push_back(sig(&env, "oracle_swap", SEV_FULL, 0, 0, false));
        }
        let ph: BytesN<32> = get(&env, Key::PoolHash);
        if wasm_hash(&env, &pool_addr) != ph {
            out.push_back(sig(&env, "wasm", SEV_FULL, 0, 0, false));
        }
        let oh: BytesN<32> = get(&env, Key::OracleHash);
        if wasm_hash(&env, &stored_oracle) != oh {
            out.push_back(sig(&env, "oracle_wasm", SEV_FULL, 0, 0, false));
        }

        let oracle = OracleClient::new(&env, &stored_oracle);
        let mut stale = false;
        let mut worst: i128 = 0;
        for a in params.watch.iter() {
            let reference: RefPrice = match env.storage().instance().get(&Key::Ref(a.clone())) {
                Some(r) => r,
                None => continue,
            };
            match oracle.try_lastprice(&OracleAsset::Stellar(a.clone())) {
                Ok(Ok(Some(pd))) => {
                    let d = math::dev_bps(&env, pd.price, reference.price);
                    if d > worst {
                        worst = d;
                    }
                }
                _ => stale = true,
            }
        }
        if worst >= params.price_full_bps as i128 {
            out.push_back(sig(
                &env,
                "price",
                SEV_FULL,
                worst,
                params.price_full_bps as i128,
                false,
            ));
        }
        if stale {
            out.push_back(sig(&env, "oracle", SEV_SLOW, 0, 0, false));
        }
        // the issuer froze the pool's, this adapter's or the vault's balance
        let me = env.current_contract_address();
        let owner: Address = get(&env, Key::Owner);
        if let Some(s) = postern_shared::issuer_freeze(
            &env,
            &vec![&env, asset.clone()],
            &vec![&env, pool_addr.clone(), me, owner],
        ) {
            out.push_back(s);
        }
        out
    }

    /// Move each reference price toward the oracle's current price, at most
    /// once per `ref_interval` and by at most `ref_max_move_bps`. Also records
    /// the reserve's b_rate high mark. Permissionless; the caller supplies no
    /// value.
    pub fn update(env: Env) {
        bump(&env);
        let params: BlendParams = get(&env, Key::Params);
        let oracle_addr: Address = get(&env, Key::Oracle);
        let oracle = OracleClient::new(&env, &oracle_addr);
        let now = env.ledger().timestamp();
        for a in params.watch.iter() {
            let key = Key::Ref(a.clone());
            let mut r: RefPrice = match env.storage().instance().get(&key) {
                Some(r) => r,
                None => continue,
            };
            if now < r.time + params.ref_interval {
                continue;
            }
            if let Ok(Ok(Some(pd))) = oracle.try_lastprice(&OracleAsset::Stellar(a.clone())) {
                let step = math::mul_div_floor(&env, r.price, params.ref_max_move_bps as i128, BPS);
                let lo = r.price - step;
                let hi = r.price + step;
                r.price = pd.price.clamp(lo, hi);
                r.time = now;
                env.storage().instance().set(&key, &r);
            }
        }
        Self::mark_b_rate(&env);
    }

    pub fn position_value(env: Env) -> i128 {
        let b: i128 = get(&env, Key::BTokens);
        if b == 0 {
            return 0;
        }
        let r = Self::reserve(&env);
        math::mul_div_floor(&env, b, r.data.b_rate, SCALAR_12)
    }

    pub fn deposit(env: Env, amount: i128) {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        if amount <= 0 {
            panic_with_error!(&env, BlendAdapterError::ZeroAmount);
        }
        // Pull the amount from the owner, which authorizes exactly this
        // transfer: if anything below fails, the funds never left the vault.
        token::Client::new(&env, &Self::underlying(env.clone())).transfer(
            &owner,
            env.current_contract_address(),
            &amount,
        );
        let me = env.current_contract_address();
        let pool_addr: Address = get(&env, Key::Pool);
        let asset: Address = get(&env, Key::Asset);
        // Blend pulls the tokens from us inside `submit`: authorize that
        // nested transfer, and only that one.
        env.authorize_as_current_contract(vec![
            &env,
            InvokerContractAuthEntry::Contract(SubContractInvocation {
                context: ContractContext {
                    contract: asset.clone(),
                    fn_name: Symbol::new(&env, "transfer"),
                    args: (me.clone(), pool_addr.clone(), amount).into_val(&env),
                },
                sub_invocations: Vec::new(&env),
            }),
        ]);
        let pos = pool::Client::new(&env, &pool_addr).submit(
            &me,
            &me,
            &me,
            &vec![
                &env,
                pool::Request {
                    address: asset,
                    amount,
                    request_type: REQ_SUPPLY,
                },
            ],
        );
        Self::store_b_tokens(&env, &pos);
        Self::mark_b_rate(&env);
    }

    pub fn withdraw(env: Env, amount: i128) -> i128 {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        Self::pull(&env, &owner, amount)
    }

    pub fn exit(env: Env, share_bps: u32) -> ExitOut {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        let asset: Address = get(&env, Key::Asset);
        let value = Self::position_value(env.clone());
        let want = if share_bps >= 10_000 {
            value
        } else {
            math::mul_div_floor(&env, value, share_bps as i128, BPS)
        };
        let got = Self::pull(&env, &owner, want);
        ExitOut {
            tokens: vec![&env, asset],
            amounts: vec![&env, got],
            position_out: got,
        }
    }

    // -----------------------------------------------------------------

    fn reserve(env: &Env) -> pool::Reserve {
        let pool_addr: Address = get(env, Key::Pool);
        let asset: Address = get(env, Key::Asset);
        pool::Client::new(env, &pool_addr).get_reserve(&asset)
    }

    fn mark_b_rate(env: &Env) {
        let r = Self::reserve(env);
        let max_b: i128 = get(env, Key::MaxBRate);
        if r.data.b_rate > max_b {
            env.storage().instance().set(&Key::MaxBRate, &r.data.b_rate);
        }
    }

    fn store_b_tokens(env: &Env, pos: &pool::Positions) {
        let r = Self::reserve(env);
        let b = pos.supply.get(r.config.index).unwrap_or(0);
        env.storage().instance().set(&Key::BTokens, &b);
    }

    /// Withdraw up to `amount` to `to`, capped by what the pool can release
    /// now. A Blend withdraw must leave utilization below 100%, so when the
    /// full amount fails the adapter retries with smaller amounts.
    fn pull(env: &Env, to: &Address, amount: i128) -> i128 {
        if amount <= 0 {
            return 0;
        }
        let me = env.current_contract_address();
        let pool_addr: Address = get(env, Key::Pool);
        let asset: Address = get(env, Key::Asset);
        let p = pool::Client::new(env, &pool_addr);
        let r = p.get_reserve(&asset);
        let supply = math::mul_div_floor(env, r.data.b_supply, r.data.b_rate, SCALAR_12);
        let liab = math::mul_div_ceil(env, r.data.d_supply, r.data.d_rate, SCALAR_12);
        let free = supply - liab;
        let tok = token::Client::new(env, &asset);
        let before = tok.balance(to);
        let ask = if amount < free { amount } else { free };
        // Try the full ask, then 99%, 90%, 50% of it.
        let tries: [i128; 4] = [10_000, 9_900, 9_000, 5_000];
        for t in tries.iter() {
            let req = math::mul_div_floor(env, ask, *t, BPS);
            if req <= 0 {
                break;
            }
            let res = p.try_submit(
                &me,
                &me,
                to,
                &vec![
                    env,
                    pool::Request {
                        address: asset.clone(),
                        amount: req,
                        request_type: REQ_WITHDRAW,
                    },
                ],
            );
            if let Ok(Ok(pos)) = res {
                Self::store_b_tokens(env, &pos);
                break;
            }
        }
        tok.balance(to) - before
    }
}
