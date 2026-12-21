//! Postern adapter for Blend v2 pools and their forks that keep the Blend v2
//! interface (Blend v2.1, Templar Precept, BLNT V3).
//!
//! The adapter holds one non-collateral supply position for its owner vault.
//! It reads only public pool, backstop and oracle functions:
//!
//! * `status`: the pool left Active (`get_config().status` above 1). Full
//!   exit; firm (first read) when the pool admin set it (an even status).
//! * `q4w`: backstop withdrawals queued (`pool_data(pool).q4w_pct`). Slow,
//!   then full above the second threshold. Shared risk: Blend backstops share
//!   the same Comet LP token, so the vault never moves to another Blend pool.
//! * `util`: utilization of the supplied reserve. Slow.
//! * `over_max_util`: utilization above the reserve's own `max_util`.
//!   Borrowers cannot push it there, so suppliers are leaving. Slow.
//! * `drain`: free liquidity (supplied minus borrowed) fell faster than a set
//!   share since the stored reading, not counting this adapter's own moves.
//!   Slow, then full above the second line.
//! * `cover`: this position is more than a set share of the pool's free
//!   liquidity, so a full exit may no longer fit. Slow, then full.
//! * `bad_debt`: the backstop holds liabilities in the pool: bad debt moved
//!   there and waits for an auction. Comes before `brate`. Full.
//! * `price`: the pool oracle's price for a watched collateral asset moved
//!   beyond a band around a rate limited reference. Full; firm (first read)
//!   beyond a second, wider band.
//! * `oracle`: the pool oracle returned no price for a watched asset. Slow.
//! * `brate`: the supplied reserve's b_rate fell, so bad debt was socialised
//!   to suppliers. Full, firm.
//! * `wasm`, `oracle_wasm`, `oracle_swap`: the pool or its oracle changed code,
//!   or the pool now points at another oracle. Full, firm.
//!
//! The entry screen fails a pool whose oracle does not enforce a maximum price
//! age, whose collateral includes a thin asset (not on the allowlist) carrying
//! more than a small share of the pool's borrowable liquidity, whose status
//! is not Active, or whose code is not one of the pinned builds. A backstop
//! that is small next to the pool's debt is a warning (`backstop_thin`), not
//! a refusal.
//!
//! `room` caps new deposits at a set share of the pool's free liquidity, so
//! a full exit still fits when a run starts.
#![no_std]
#![allow(
    clippy::inconsistent_digit_grouping,
    clippy::zero_prefixed_literal,
    clippy::too_many_arguments
)]

#[cfg(test)]
mod test;

use postern_shared::{math, ExitOut, Screen, Signal, BPS, SEV_FIRM, SEV_FULL, SEV_SLOW};
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contract, contractclient, contracterror, contractimpl, contracttype, panic_with_error, token, vec, Address, BytesN,
    Env, Executable, IntoVal, Map, Symbol, TryFromVal, Val, Vec,
};

pub mod pool {
    soroban_sdk::contractimport!(file = "../../vendor/blend/pool.wasm");
}
pub mod backstop {
    soroban_sdk::contractimport!(file = "../../vendor/blend/backstop.wasm");
}

/// What the adapter reads from a backstop's `pool_data`, by field name, so
/// both shapes work: Blend v2 returns `{blnd, q4w_pct, shares,
/// token_spot_price, tokens, usdc}`; BLNT V3's backstop returns
/// `{active_value, q4w_pct, tiers}` (read on mainnet, backstop CAHCUKBP...).
pub struct BackstopRead {
    /// Share of backstop deposits queued for withdrawal, SCALAR_7.
    pub q4w_pct: i128,
    /// Backstop value in USDC, 7 decimals, when the shape gives one.
    pub value: Option<i128>,
}

pub fn read_backstop(env: &Env, backstop: &Address, pool: &Address) -> BackstopRead {
    let m: Map<Symbol, Val> =
        env.invoke_contract(backstop, &Symbol::new(env, "pool_data"), vec![env, pool.into_val(env)]);
    let num = |k: &str| {
        m.get(Symbol::new(env, k))
            .and_then(|v| i128::try_from_val(env, &v).ok())
    };
    let q4w_pct = num("q4w_pct").expect("backstop pool_data has no q4w_pct");
    let value = if let Some(v) = num("active_value") {
        Some(v)
    } else {
        match (num("tokens"), num("token_spot_price"), num("usdc")) {
            // its LP tokens at the backstop's spot price
            (Some(t), Some(p), _) if p > 0 => Some(math::mul_div_floor(env, t, p, SCALAR_7)),
            // or its USDC leg (20% of a Comet 80/20 pool) times five
            (_, _, Some(u)) => Some(u.checked_mul(5).expect("overflow")),
            _ => None,
        }
    };
    BackstopRead { q4w_pct, value }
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
    /// Oracle price away from the reference, in bps: firm full exit on the
    /// first read (a sharp jump, as in a poisoned round). 0 = off.
    pub price_firm_bps: u32,
    /// New deposits stop once this position is this share (bps) of the
    /// pool's free liquidity. 0 = no cap.
    pub cover_bps: u32,
    /// Position above this share (bps) of free liquidity: slow. 0 = off.
    pub cover_slow_bps: u32,
    /// Position above this share (bps) of free liquidity: full. 0 = off.
    pub cover_full_bps: u32,
    /// Free liquidity fell this much (bps) since the stored reading: slow. 0 = off.
    pub drain_slow_bps: u32,
    /// Free liquidity fell this much (bps) since the stored reading: full. 0 = off.
    pub drain_full_bps: u32,
    /// Screen: warn (`backstop_thin`) when the backstop is worth less than
    /// this share (bps) of the pool's total debt. A warning, not a refusal.
    /// 0 = off.
    pub backstop_min_bps: u32,
    /// Screen: the pool's code must be one of these builds (Wasm hashes), so
    /// an unknown or upgradeable fork fails. Empty = off.
    pub code_allow: Vec<BytesN<32>>,
}

/// Stored free-liquidity reading for the `drain` rule.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FreeReading {
    pub free: i128,
    pub time: u64,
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
    Free,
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

/// Pool builds whose code has `clawback(asset, from, amount)` and
/// `force_withdrawal(user, asset)` calls: BLNT V3 (Wasm 0e4f8f45..., read
/// from the mainnet pools CACSQWCM... and CAUTPSQD... with
/// `stellar contract fetch` and `stellar contract info interface`). Blend
/// v2.1 has neither. A pool on one of these builds gets a warning.
const CLAWBACK_CODES: [[u8; 32]; 1] = [[
    0x0e, 0x4f, 0x8f, 0x45, 0xb9, 0x4e, 0x6b, 0x0d, 0x01, 0x7a, 0x49, 0x6a, 0xc5, 0x62, 0x0a, 0xd0, 0xe3, 0xf8, 0x66,
    0x53, 0x3c, 0xf4, 0x5a, 0xcd, 0x2b, 0x07, 0x0b, 0xed, 0xda, 0x1e, 0x73, 0x56,
]];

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

/// Supplied minus borrowed for one reserve, in the reserve's units.
fn free_of(env: &Env, r: &pool::Reserve) -> i128 {
    let supply = math::mul_div_floor(env, r.data.b_supply, r.data.b_rate, SCALAR_12);
    let liab = math::mul_div_ceil(env, r.data.d_supply, r.data.d_rate, SCALAR_12);
    if supply > liab {
        supply - liab
    } else {
        0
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
            || (params.price_firm_bps != 0 && params.price_firm_bps < params.price_full_bps)
            || (params.cover_full_bps != 0 && params.cover_full_bps < params.cover_slow_bps)
            || (params.cover_slow_bps != 0 && params.cover_slow_bps < params.cover_bps)
            || (params.drain_full_bps != 0 && params.drain_full_bps < params.drain_slow_bps)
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
        s.set(
            &Key::Free,
            &FreeReading {
                free: free_of(&env, &reserve),
                time: env.ledger().timestamp(),
            },
        );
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
        let mut debt: i128 = 0;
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
            debt += math::mul_div_floor(&env, liab, price, unit);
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

        // (d) first-loss cover: the backstop against the pool's debt
        if params.backstop_min_bps > 0 {
            let backstop_addr: Address = get(&env, Key::Backstop);
            let bd = read_backstop(&env, &backstop_addr, &pool_addr);
            let decimals = oracle.try_decimals().ok().and_then(|r| r.ok());
            match (decimals, bd.value) {
                (_, None) => warnings.push_back(Symbol::new(&env, "backstop_unread")),
                (Some(d), Some(bvalue)) if d <= 30 => {
                    // backstop value in USDC (7 decimals), see read_backstop
                    let scale = 10i128.checked_pow(d).expect("overflow");
                    let debt7 = math::mul_div_floor(&env, debt, SCALAR_7, scale);
                    if bvalue.checked_mul(BPS).expect("overflow")
                        < debt7.checked_mul(params.backstop_min_bps as i128).expect("overflow")
                    {
                        // a warning, not a refusal: on mainnet today even
                        // Blend's main pool sits under the line (Fixed v2.1:
                        // about 0.9% at ledger 66,092,970)
                        warnings.push_back(Symbol::new(&env, "backstop_thin"));
                    }
                }
                _ => reasons.push_back(Symbol::new(&env, "oracle_no_decimals")),
            }
        }

        // (e) pinned code: only builds known not to be upgradeable
        let code = wasm_hash(&env, &pool_addr);
        if !params.code_allow.is_empty() && !params.code_allow.contains(code.clone()) {
            reasons.push_back(Symbol::new(&env, "code_not_pinned"));
        }
        // (f) code that can claw back or force out a deposit: a warning
        if CLAWBACK_CODES.iter().any(|c| code.to_array() == *c) {
            warnings.push_back(Symbol::new(&env, "pool_clawback"));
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
            // even statuses (admin on ice, admin frozen, setup) are set by the
            // pool admin; odd ones follow the backstop and can move back
            let sev = if cfg.status.is_multiple_of(2) {
                SEV_FIRM
            } else {
                SEV_FULL
            };
            out.push_back(sig(&env, "status", sev, cfg.status as i128, 1, false));
        }

        let backstop_addr: Address = get(&env, Key::Backstop);
        let bd = read_backstop(&env, &backstop_addr, &pool_addr);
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
            // borrowers stop at max_util; only withdrawals (and slow
            // interest) take utilization above it
            let max_util_bps = r.config.max_util as i128 / 1_000;
            if max_util_bps > 0 && util_bps > max_util_bps {
                out.push_back(sig(&env, "over_max_util", SEV_SLOW, util_bps, max_util_bps, false));
            }
        }

        // run detectors: free liquidity falling, and this position against it
        let free = free_of(&env, &r);
        if params.drain_slow_bps > 0 {
            let last: FreeReading = get(&env, Key::Free);
            if last.free > 0 && free < last.free {
                let d = math::mul_div_floor(&env, last.free - free, BPS, last.free);
                if params.drain_full_bps > 0 && d >= params.drain_full_bps as i128 {
                    out.push_back(sig(&env, "drain", SEV_FULL, d, params.drain_full_bps as i128, false));
                } else if d >= params.drain_slow_bps as i128 {
                    out.push_back(sig(&env, "drain", SEV_SLOW, d, params.drain_slow_bps as i128, false));
                }
            }
        }
        let value = Self::position_value(env.clone());
        if value > 0 && params.cover_slow_bps > 0 {
            // position as a share of free liquidity, in bps (above 10000:
            // the pool cannot pay the whole position out now)
            let c = if free > 0 {
                math::mul_div_ceil(&env, value, BPS, free)
            } else {
                i128::MAX
            };
            if params.cover_full_bps > 0 && c >= params.cover_full_bps as i128 {
                out.push_back(sig(&env, "cover", SEV_FULL, c, params.cover_full_bps as i128, false));
            } else if c >= params.cover_slow_bps as i128 {
                out.push_back(sig(&env, "cover", SEV_SLOW, c, params.cover_slow_bps as i128, false));
            }
        }

        let max_b: i128 = get(&env, Key::MaxBRate);
        if r.data.b_rate < max_b {
            out.push_back(sig(&env, "brate", SEV_FIRM, r.data.b_rate, max_b, false));
        }

        // bad debt parked on the backstop, waiting for an auction
        let bpos = p.get_positions(&backstop_addr);
        let mut parked: i128 = 0;
        for (_, amt) in bpos.liabilities.iter() {
            if amt > 0 {
                parked += 1;
            }
        }
        if parked > 0 {
            out.push_back(sig(&env, "bad_debt", SEV_FULL, parked, 0, false));
        }

        let stored_oracle: Address = get(&env, Key::Oracle);
        if cfg.oracle != stored_oracle {
            out.push_back(sig(&env, "oracle_swap", SEV_FIRM, 0, 0, false));
        }
        let ph: BytesN<32> = get(&env, Key::PoolHash);
        if wasm_hash(&env, &pool_addr) != ph {
            out.push_back(sig(&env, "wasm", SEV_FIRM, 0, 0, false));
        }
        let oh: BytesN<32> = get(&env, Key::OracleHash);
        if wasm_hash(&env, &stored_oracle) != oh {
            out.push_back(sig(&env, "oracle_wasm", SEV_FIRM, 0, 0, false));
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
        if params.price_firm_bps > 0 && worst >= params.price_firm_bps as i128 {
            out.push_back(sig(
                &env,
                "price",
                SEV_FIRM,
                worst,
                params.price_firm_bps as i128,
                false,
            ));
        } else if worst >= params.price_full_bps as i128 {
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
        // free-liquidity reading for `drain`: it moves by at most half of
        // drain_slow_bps per interval, up or down, so a drain keeps showing
        // for several intervals and an update cannot hide it, and money
        // parked for one update and then pulled cannot fake a drain
        let last: FreeReading = get(&env, Key::Free);
        if now >= last.time + params.ref_interval {
            let cur = free_of(&env, &Self::reserve(&env));
            let f = math::step_toward(&env, last.free, cur, params.drain_slow_bps / 2);
            env.storage()
                .instance()
                .set(&Key::Free, &FreeReading { free: f, time: now });
        }
    }

    /// How much more this adapter takes now: up to `cover_bps` of the pool's
    /// free liquidity (counting the deposit itself), less the position.
    pub fn room(env: Env) -> i128 {
        let params: BlendParams = get(&env, Key::Params);
        if params.cover_bps == 0 {
            return i128::MAX;
        }
        let free = free_of(&env, &Self::reserve(&env));
        let value = Self::position_value(env.clone());
        // position + x <= cover * (free + x)  =>  x <= (cover*free - position) / (1 - cover)
        let c = params.cover_bps as i128;
        if c >= BPS {
            return i128::MAX;
        }
        let top = free.checked_mul(c).expect("overflow") - value.checked_mul(BPS).expect("overflow");
        if top <= 0 {
            return 0;
        }
        top / (BPS - c)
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
        Self::shift_free(&env, amount);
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
        let got = tok.balance(to) - before;
        // our own withdrawal is not a drain by others
        Self::shift_free(env, -got);
        got
    }

    /// Move the stored free-liquidity reading by this adapter's own supply
    /// or withdrawal, so `drain` measures only what others did.
    fn shift_free(env: &Env, delta: i128) {
        let mut last: FreeReading = get(env, Key::Free);
        last.free = last.free.checked_add(delta).expect("overflow");
        if last.free < 0 {
            last.free = 0;
        }
        env.storage().instance().set(&Key::Free, &last);
    }
}
