//! Postern adapter for Soroswap pairs, for liquidity providers.
//!
//! The vault's underlying is the pair's own LP token. On an exit the adapter
//! sends LP tokens to the pair and calls the pair's `withdraw(to)`, which
//! pays both tokens to the vault; the adapter checks the amounts against the
//! current reserves less a slippage band (the pair itself takes no minimum).
//!
//! Signals, from the pair's public functions:
//! * `price`: the reserve ratio moved beyond a band around a rate limited
//!   reference. Full.
//! * `drain`: a reserve fell faster than a set share since the last stored
//!   reading. Slow, then full. The stored reading falls slowly, so updating
//!   it does not hide a drain.
//! * `wasm`: the pair's code changed. Full.
#![no_std]
#![allow(clippy::inconsistent_digit_grouping, clippy::zero_prefixed_literal)]

#[cfg(all(test, feature = "mainnet-wasm"))]
mod test;

use postern_shared::{math, ExitOut, Screen, Signal, BPS, SEV_FIRM, SEV_FULL, SEV_SLOW};
use soroban_sdk::{
    contract, contractclient, contracterror, contractimpl, contracttype, panic_with_error, token, vec, Address, BytesN,
    Env, Executable, Symbol, Val, Vec,
};

/// Soroswap pair functions used here (soroswap/core pair contract; checked
/// against the mainnet pair Wasm 18051456...).
#[contractclient(name = "PairClient")]
pub trait Pair {
    fn token_0(env: Env) -> Address;
    fn token_1(env: Env) -> Address;
    fn get_reserves(env: Env) -> (i128, i128);
    fn total_supply(env: Env) -> i128;
    fn withdraw(env: Env, to: Address) -> (i128, i128);
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoroswapParams {
    /// Reserve ratio away from the reference, in bps: full exit.
    pub price_full_bps: u32,
    /// Seconds between reference and reading updates.
    pub window: u64,
    /// Largest move of the reference per update, in bps.
    pub ref_max_move_bps: u32,
    pub drain_slow_bps: u32,
    pub drain_full_bps: u32,
    /// Accepted shortfall against current reserves on exit, in bps.
    pub slippage_bps: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PairReading {
    pub time: u64,
    pub r0: i128,
    pub r1: i128,
    /// Reference price of token 0 in token 1, scaled by 1e9.
    pub price: i128,
}

#[contracttype]
#[derive(Clone)]
enum Key {
    Owner,
    Pair,
    Params,
    Hash,
    Held,
    Last,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum SoroswapAdapterError {
    BadConfig = 400,
    ZeroAmount = 401,
    Slippage = 402,
    Empty = 403,
}

const DAY: u32 = 17_280;
const PRICE_SCALE: i128 = 1_000_000_000;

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

fn price_of(env: &Env, r0: i128, r1: i128) -> i128 {
    if r0 <= 0 {
        return 0;
    }
    math::mul_div_floor(env, r1, PRICE_SCALE, r0)
}

#[contract]
pub struct SoroswapAdapter;

#[contractimpl]
impl SoroswapAdapter {
    pub fn __constructor(env: Env, owner: Address, pair: Address, params: SoroswapParams) {
        if params.price_full_bps == 0
            || params.window == 0
            || params.ref_max_move_bps == 0
            || params.drain_slow_bps == 0
            || params.drain_full_bps < params.drain_slow_bps
            || params.slippage_bps > 5_000
        {
            panic_with_error!(&env, SoroswapAdapterError::BadConfig);
        }
        let (r0, r1) = PairClient::new(&env, &pair).get_reserves();
        if r0 <= 0 || r1 <= 0 {
            panic_with_error!(&env, SoroswapAdapterError::Empty);
        }
        let s = env.storage().instance();
        s.set(&Key::Owner, &owner);
        s.set(&Key::Pair, &pair);
        s.set(&Key::Params, &params);
        s.set(&Key::Hash, &wasm_hash(&env, &pair));
        s.set(&Key::Held, &0i128);
        s.set(
            &Key::Last,
            &PairReading {
                time: env.ledger().timestamp(),
                r0,
                r1,
                price: price_of(&env, r0, r1),
            },
        );
        bump(&env);
    }

    /// The vault's underlying: the pair's LP token.
    pub fn underlying(env: Env) -> Address {
        get(&env, Key::Pair)
    }

    pub fn owner(env: Env) -> Address {
        get(&env, Key::Owner)
    }

    pub fn target(env: Env) -> Address {
        get(&env, Key::Pair)
    }

    pub fn last_reading(env: Env) -> PairReading {
        get(&env, Key::Last)
    }

    pub fn screen(env: Env) -> Screen {
        let mut reasons = Vec::new(&env);
        let (r0, r1) = Self::client(&env).get_reserves();
        if r0 <= 0 || r1 <= 0 {
            reasons.push_back(Symbol::new(&env, "empty"));
        }
        if !Self::signals_inner(&env).is_empty() {
            reasons.push_back(Symbol::new(&env, "rule_firing"));
        }
        Screen {
            pass: reasons.is_empty(),
            reasons,
            warnings: Vec::new(&env),
        }
    }

    pub fn read_signals(env: Env) -> Vec<Signal> {
        Self::signals_inner(&env)
    }

    /// Move the reference price (at most `ref_max_move_bps`) and store a new
    /// reserve reading, at most once per `window`. A reserve that fell is
    /// lowered by at most half of `drain_slow_bps` per update. Permissionless.
    pub fn update(env: Env) {
        bump(&env);
        let params: SoroswapParams = get(&env, Key::Params);
        let last: PairReading = get(&env, Key::Last);
        let now = env.ledger().timestamp();
        if now < last.time + params.window {
            return;
        }
        let (c0, c1) = Self::client(&env).get_reserves();
        let p = price_of(&env, c0, c1);
        let step = math::mul_div_floor(&env, last.price, params.ref_max_move_bps as i128, BPS);
        let price = p.clamp(last.price - step, last.price + step);
        // a reserve moves at most this far per update, up or down: an update
        // right after a drain does not hide it, and liquidity added for one
        // update and then pulled does not fake a drain
        let fall = params.drain_slow_bps / 2;
        env.storage().instance().set(
            &Key::Last,
            &PairReading {
                time: now,
                r0: math::step_toward(&env, last.r0, c0, fall),
                r1: math::step_toward(&env, last.r1, c1, fall),
                price,
            },
        );
    }

    pub fn position_value(env: Env) -> i128 {
        get(&env, Key::Held)
    }

    pub fn deposit(env: Env, amount: i128) {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        if amount <= 0 {
            panic_with_error!(&env, SoroswapAdapterError::ZeroAmount);
        }
        // Pull the amount from the owner, which authorizes exactly this
        // transfer: if anything below fails, the funds never left the vault.
        token::Client::new(&env, &Self::underlying(env.clone())).transfer(
            &owner,
            env.current_contract_address(),
            &amount,
        );
        let held: i128 = get(&env, Key::Held);
        env.storage()
            .instance()
            .set(&Key::Held, &held.checked_add(amount).expect("overflow"));
    }

    pub fn withdraw(env: Env, amount: i128) -> i128 {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        let held: i128 = get(&env, Key::Held);
        let n = if amount < held { amount } else { held };
        if n <= 0 {
            return 0;
        }
        let pair: Address = get(&env, Key::Pair);
        token::Client::new(&env, &pair).transfer(&env.current_contract_address(), &owner, &n);
        env.storage().instance().set(&Key::Held, &(held - n));
        n
    }

    pub fn exit(env: Env, share_bps: u32) -> ExitOut {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        let me = env.current_contract_address();
        let pair: Address = get(&env, Key::Pair);
        let p = PairClient::new(&env, &pair);
        let params: SoroswapParams = get(&env, Key::Params);
        let tokens = vec![&env, p.token_0(), p.token_1()];
        let held: i128 = get(&env, Key::Held);
        let n = if share_bps >= 10_000 {
            held
        } else {
            math::mul_div_floor(&env, held, share_bps as i128, BPS)
        };
        if n <= 0 {
            return ExitOut {
                tokens,
                amounts: vec![&env, 0, 0],
                position_out: 0,
            };
        }
        let (r0, r1) = p.get_reserves();
        let supply = p.total_supply();
        let min0 = math::mul_div_floor(
            &env,
            math::mul_div_floor(&env, r0, n, supply),
            BPS - params.slippage_bps as i128,
            BPS,
        );
        let min1 = math::mul_div_floor(
            &env,
            math::mul_div_floor(&env, r1, n, supply),
            BPS - params.slippage_bps as i128,
            BPS,
        );
        // Uniswap V2 style burn: LP to the pair, then withdraw to the owner.
        token::Client::new(&env, &pair).transfer(&me, &pair, &n);
        let (a0, a1) = p.withdraw(&owner);
        if a0 < min0 || a1 < min1 {
            panic_with_error!(&env, SoroswapAdapterError::Slippage);
        }
        env.storage().instance().set(&Key::Held, &(held - n));
        ExitOut {
            tokens,
            amounts: vec![&env, a0, a1],
            position_out: n,
        }
    }

    // -----------------------------------------------------------------

    fn client(env: &Env) -> PairClient<'_> {
        let pair: Address = get(env, Key::Pair);
        PairClient::new(env, &pair)
    }

    fn signals_inner(env: &Env) -> Vec<Signal> {
        let pair: Address = get(env, Key::Pair);
        let params: SoroswapParams = get(env, Key::Params);
        let last: PairReading = get(env, Key::Last);
        let (r0, r1) = PairClient::new(env, &pair).get_reserves();
        let mut out = Vec::new(env);

        let d = math::dev_bps(env, price_of(env, r0, r1), last.price);
        if d >= params.price_full_bps as i128 {
            out.push_back(sig(env, "price", SEV_FULL, d, params.price_full_bps as i128));
        }

        let mut worst: i128 = 0;
        for (before, cur) in [(last.r0, r0), (last.r1, r1)] {
            if before > 0 && cur < before {
                let x = math::mul_div_floor(env, before - cur, BPS, before);
                if x > worst {
                    worst = x;
                }
            }
        }
        if worst >= params.drain_full_bps as i128 {
            out.push_back(sig(env, "drain", SEV_FULL, worst, params.drain_full_bps as i128));
        } else if worst >= params.drain_slow_bps as i128 {
            out.push_back(sig(env, "drain", SEV_SLOW, worst, params.drain_slow_bps as i128));
        }

        let h: BytesN<32> = get(env, Key::Hash);
        if wasm_hash(env, &pair) != h {
            out.push_back(sig(env, "wasm", SEV_FIRM, 0, 0));
        }
        // the issuer of either token froze the pair's or the owner's balance
        let pc = PairClient::new(env, &pair);
        let owner: Address = get(env, Key::Owner);
        if let Some(s) = postern_shared::issuer_freeze(
            env,
            &vec![env, pc.token_0(), pc.token_1()],
            &vec![env, pair.clone(), owner],
        ) {
            out.push_back(s);
        }
        out
    }
}
