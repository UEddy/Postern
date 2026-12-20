//! Postern adapter for Aquarius AMM pools (standard constant product and
//! stable pools), for liquidity providers.
//!
//! The vault's underlying is the pool's LP share token: a provider deposits
//! LP shares and the adapter holds them. On an exit it calls the pool's own
//! `withdraw` directly, with minimum amounts taken from the current reserves
//! (never from a 1:1 reference), so it does not revert in a depeg. Both
//! returned tokens go to the vault and become per-share claims; the adapter
//! does not sell the bad leg.
//!
//! Signals, all read from the pool's public functions:
//! * `killed`: swaps or deposits killed by the pool admin (as in the
//!   Dec 6, 2026 incident, when withdrawals stayed open). Full.
//! * `drift`: for a pegged pair, the pool's own quote for token 0 in token 1
//!   is further than a band from 1:1. Full.
//! * `drain`: a reserve fell faster than a set share since the last stored
//!   reading. Slow, then full above the second line. The stored reading
//!   falls slowly, so updating it does not hide a drain.
//! * `a_ramp`: a stable pool's amplification changed. Slow.
//! * `wasm`: the pool's code changed. Full.
#![no_std]
#![allow(clippy::inconsistent_digit_grouping, clippy::zero_prefixed_literal)]

#[cfg(test)]
mod test;
mod test_real;

use postern_shared::{math, ExitOut, Screen, Signal, BPS, SEV_FIRM, SEV_FULL, SEV_SLOW};
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contract, contractclient, contracterror, contractimpl, contracttype, panic_with_error, token, vec, Address, BytesN,
    Env, Executable, IntoVal, Symbol, Val, Vec,
};

/// The parts of an Aquarius pool this adapter uses (docs.aqua.network,
/// "Router and pool contracts" and "Contract authorization"; signatures
/// checked against the mainnet pool Wasm ba2e2579... and 616d95d8...).
#[contractclient(name = "AquaPoolClient")]
pub trait AquaPool {
    fn get_tokens(env: Env) -> Vec<Address>;
    fn get_reserves(env: Env) -> Vec<u128>;
    fn get_total_shares(env: Env) -> u128;
    fn share_id(env: Env) -> Address;
    fn estimate_swap(env: Env, in_idx: u32, out_idx: u32, in_amount: u128) -> u128;
    fn withdraw(env: Env, user: Address, share_amount: u128, min_amounts: Vec<u128>) -> Vec<u128>;
    fn get_is_killed_swap(env: Env) -> bool;
    fn get_is_killed_deposit(env: Env) -> bool;
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AquaParams {
    /// The pair should trade near 1:1 (a stable pair).
    pub pegged: bool,
    /// Distance of the pool's own quote from 1:1, in bps: full exit.
    pub drift_bps: u32,
    /// Reserve fall since the stored reading, in bps: slow warning.
    pub drain_slow_bps: u32,
    /// Reserve fall since the stored reading, in bps: full exit.
    pub drain_full_bps: u32,
    /// Seconds between stored reserve readings.
    pub window: u64,
    /// Accepted shortfall against current reserves on exit, in bps.
    pub slippage_bps: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reading {
    pub time: u64,
    pub reserves: Vec<u128>,
}

#[contracttype]
#[derive(Clone)]
enum Key {
    Owner,
    Pool,
    Share,
    Tokens,
    Params,
    Hash,
    Amp,
    Held,
    Last,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum AquaAdapterError {
    BadConfig = 300,
    ZeroAmount = 301,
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

/// Stable pools expose `a()`; standard pools do not.
fn amp(env: &Env, pool: &Address) -> Option<u128> {
    match env.try_invoke_contract::<u128, soroban_sdk::Error>(pool, &Symbol::new(env, "a"), Vec::<Val>::new(env)) {
        Ok(Ok(a)) => Some(a),
        _ => None,
    }
}

#[contract]
pub struct AquariusAdapter;

#[contractimpl]
impl AquariusAdapter {
    pub fn __constructor(env: Env, owner: Address, pool: Address, params: AquaParams) {
        if params.drift_bps == 0
            || params.drain_full_bps < params.drain_slow_bps
            || params.drain_slow_bps == 0
            || params.window == 0
            || params.slippage_bps > 5_000
        {
            panic_with_error!(&env, AquaAdapterError::BadConfig);
        }
        let p = AquaPoolClient::new(&env, &pool);
        let tokens = p.get_tokens();
        if tokens.len() != 2 {
            panic_with_error!(&env, AquaAdapterError::BadConfig);
        }
        let s = env.storage().instance();
        s.set(&Key::Owner, &owner);
        s.set(&Key::Pool, &pool);
        s.set(&Key::Share, &p.share_id());
        s.set(&Key::Tokens, &tokens);
        s.set(&Key::Params, &params);
        s.set(&Key::Hash, &wasm_hash(&env, &pool));
        s.set(&Key::Amp, &amp(&env, &pool));
        s.set(&Key::Held, &0i128);
        s.set(
            &Key::Last,
            &Reading {
                time: env.ledger().timestamp(),
                reserves: p.get_reserves(),
            },
        );
        bump(&env);
    }

    /// The vault's underlying: the pool's LP share token.
    pub fn underlying(env: Env) -> Address {
        get(&env, Key::Share)
    }

    pub fn owner(env: Env) -> Address {
        get(&env, Key::Owner)
    }

    pub fn target(env: Env) -> Address {
        get(&env, Key::Pool)
    }

    pub fn last_reading(env: Env) -> Reading {
        get(&env, Key::Last)
    }

    pub fn screen(env: Env) -> Screen {
        let p = Self::client(&env);
        let mut reasons = Vec::new(&env);
        let warnings = Vec::new(&env);
        if p.get_is_killed_swap() || p.get_is_killed_deposit() {
            reasons.push_back(Symbol::new(&env, "killed"));
        }
        let r = p.get_reserves();
        if r.get_unchecked(0) == 0 || r.get_unchecked(1) == 0 {
            reasons.push_back(Symbol::new(&env, "empty"));
        }
        let params: AquaParams = get(&env, Key::Params);
        if params.pegged {
            if let Some(d) = Self::drift(&env) {
                if d >= params.drift_bps as i128 {
                    reasons.push_back(Symbol::new(&env, "off_peg"));
                }
            }
        }
        Screen {
            pass: reasons.is_empty(),
            reasons,
            warnings,
        }
    }

    pub fn read_signals(env: Env) -> Vec<Signal> {
        let pool: Address = get(&env, Key::Pool);
        let p = AquaPoolClient::new(&env, &pool);
        let params: AquaParams = get(&env, Key::Params);
        let mut out = Vec::new(&env);

        let ks = p.get_is_killed_swap();
        let kd = p.get_is_killed_deposit();
        if ks || kd {
            out.push_back(sig(&env, "killed", SEV_FIRM, (ks as i128) * 2 + kd as i128, 0));
        }

        if params.pegged {
            if let Some(d) = Self::drift(&env) {
                if d >= params.drift_bps as i128 {
                    out.push_back(sig(&env, "drift", SEV_FULL, d, params.drift_bps as i128));
                }
            }
        }

        let last: Reading = get(&env, Key::Last);
        let now = p.get_reserves();
        let mut worst: i128 = 0;
        for i in 0..2u32 {
            let before = last.reserves.get_unchecked(i) as i128;
            let cur = now.get_unchecked(i) as i128;
            if before > 0 && cur < before {
                let d = math::mul_div_floor(&env, before - cur, BPS, before);
                if d > worst {
                    worst = d;
                }
            }
        }
        if worst >= params.drain_full_bps as i128 {
            out.push_back(sig(&env, "drain", SEV_FULL, worst, params.drain_full_bps as i128));
        } else if worst >= params.drain_slow_bps as i128 {
            out.push_back(sig(&env, "drain", SEV_SLOW, worst, params.drain_slow_bps as i128));
        }

        let a0: Option<u128> = get(&env, Key::Amp);
        if a0.is_some() {
            let a1 = amp(&env, &pool);
            if a1 != a0 {
                out.push_back(sig(
                    &env,
                    "a_ramp",
                    SEV_SLOW,
                    a1.unwrap_or(0) as i128,
                    a0.unwrap_or(0) as i128,
                ));
            }
        }

        let h: BytesN<32> = get(&env, Key::Hash);
        if wasm_hash(&env, &pool) != h {
            out.push_back(sig(&env, "wasm", SEV_FIRM, 0, 0));
        }
        // the issuer of either token froze the pool's or the owner's balance
        let tokens: Vec<Address> = get(&env, Key::Tokens);
        let owner: Address = get(&env, Key::Owner);
        if let Some(s) = postern_shared::issuer_freeze(&env, &tokens, &vec![&env, pool.clone(), owner]) {
            out.push_back(s);
        }
        out
    }

    /// Store a new reserve reading, at most once per `window`. A reserve
    /// moves by at most half of `drain_slow_bps` per update, up or down, so
    /// a drain followed by an update in the same transaction still shows, and
    /// liquidity added for one update and then pulled does not fake a drain.
    /// Permissionless; the caller supplies no value.
    pub fn update(env: Env) {
        bump(&env);
        let params: AquaParams = get(&env, Key::Params);
        let last: Reading = get(&env, Key::Last);
        let now = env.ledger().timestamp();
        if now < last.time + params.window {
            return;
        }
        let cur = Self::client(&env).get_reserves();
        let step = params.drain_slow_bps / 2;
        let mut r: Vec<u128> = Vec::new(&env);
        for i in 0..cur.len() {
            let c = cur.get_unchecked(i) as i128;
            let b = last.reserves.get(i).map(|x| x as i128).unwrap_or(c);
            r.push_back(math::step_toward(&env, b, c, step) as u128);
        }
        env.storage()
            .instance()
            .set(&Key::Last, &Reading { time: now, reserves: r });
    }

    /// LP shares held, in LP units (the vault's underlying).
    pub fn position_value(env: Env) -> i128 {
        get(&env, Key::Held)
    }

    /// Pull `amount` LP shares from the owner and hold them.
    pub fn deposit(env: Env, amount: i128) {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        if amount <= 0 {
            panic_with_error!(&env, AquaAdapterError::ZeroAmount);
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

    /// Hand LP shares back to the owner (no pool call).
    pub fn withdraw(env: Env, amount: i128) -> i128 {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        let held: i128 = get(&env, Key::Held);
        let n = if amount < held { amount } else { held };
        if n <= 0 {
            return 0;
        }
        let share: Address = get(&env, Key::Share);
        token::Client::new(&env, &share).transfer(&env.current_contract_address(), &owner, &n);
        env.storage().instance().set(&Key::Held, &(held - n));
        n
    }

    /// Burn `share_bps` of the LP shares for both pool tokens and send them
    /// to the owner.
    pub fn exit(env: Env, share_bps: u32) -> ExitOut {
        let owner: Address = get(&env, Key::Owner);
        owner.require_auth();
        bump(&env);
        let me = env.current_contract_address();
        let pool: Address = get(&env, Key::Pool);
        let p = AquaPoolClient::new(&env, &pool);
        let params: AquaParams = get(&env, Key::Params);
        let tokens: Vec<Address> = get(&env, Key::Tokens);
        let held: i128 = get(&env, Key::Held);
        let n = if share_bps >= 10_000 {
            held
        } else {
            math::mul_div_floor(&env, held, share_bps as i128, BPS)
        };
        if n <= 0 {
            return ExitOut {
                tokens: tokens.clone(),
                amounts: vec![&env, 0, 0],
                position_out: 0,
            };
        }
        // Minimums from the current reserves, less the slippage band.
        let reserves = p.get_reserves();
        let total = p.get_total_shares() as i128;
        let mut mins: Vec<u128> = Vec::new(&env);
        for i in 0..2u32 {
            let fair = math::mul_div_floor(&env, reserves.get_unchecked(i) as i128, n, total);
            let min = math::mul_div_floor(&env, fair, BPS - params.slippage_bps as i128, BPS);
            mins.push_back(min as u128);
        }
        // The pool burns our shares inside `withdraw`: authorize that burn only.
        let share: Address = get(&env, Key::Share);
        env.authorize_as_current_contract(vec![
            &env,
            InvokerContractAuthEntry::Contract(SubContractInvocation {
                context: ContractContext {
                    contract: share,
                    fn_name: Symbol::new(&env, "burn"),
                    args: (me.clone(), n).into_val(&env),
                },
                sub_invocations: Vec::new(&env),
            }),
        ]);
        let got = p.withdraw(&me, &(n as u128), &mins);
        env.storage().instance().set(&Key::Held, &(held - n));
        let mut amounts = Vec::new(&env);
        for i in 0..2u32 {
            let a = got.get_unchecked(i) as i128;
            if a > 0 {
                token::Client::new(&env, &tokens.get_unchecked(i)).transfer(&me, &owner, &a);
            }
            amounts.push_back(a);
        }
        ExitOut {
            tokens,
            amounts,
            position_out: n,
        }
    }

    // -----------------------------------------------------------------

    fn client(env: &Env) -> AquaPoolClient<'_> {
        let pool: Address = get(env, Key::Pool);
        AquaPoolClient::new(env, &pool)
    }

    /// Distance of the pool's own quote for one unit of token 0, in token 1,
    /// from 1:1, in bps (fee included).
    fn drift(env: &Env) -> Option<i128> {
        let tokens: Vec<Address> = get(env, Key::Tokens);
        let d0 = token::Client::new(env, &tokens.get_unchecked(0)).decimals();
        let d1 = token::Client::new(env, &tokens.get_unchecked(1)).decimals();
        let u0 = 10i128.checked_pow(d0).expect("overflow");
        let u1 = 10i128.checked_pow(d1).expect("overflow");
        match Self::client(env).try_estimate_swap(&0, &1, &(u0 as u128)) {
            Ok(Ok(out)) => Some(math::dev_bps(env, out as i128, u1)),
            _ => None,
        }
    }
}
