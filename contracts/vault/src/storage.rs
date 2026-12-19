//! Storage layout and TTL policy.
//!
//! * Instance storage: the fixed configuration (underlying, tier, adapters,
//!   limits, maintainer, allowlist flag) and the small global counters (total
//!   shares, idle balance, high water mark, basket token list). Extended on
//!   every call.
//! * Persistent storage: one entry per depositor (shares, basket index and
//!   owed amounts), one per adapter state, one per allowlisted address, one
//!   per receipt, one per basket token. Each entry is extended whenever it is
//!   written, and depositor entries also whenever they are read by a write
//!   path. An archived entry can be restored by any account with a
//!   RestoreFootprint operation; the value is unchanged (see the
//!   `ttl_archive_restore` test).

use crate::types::{AdapterState, PendingBounty, Receipt, Tier};
use soroban_sdk::{contracttype, Address, Env, Vec};

const DAY: u32 = 17_280;
const INSTANCE_THRESHOLD: u32 = DAY * 30;
const INSTANCE_EXTEND: u32 = DAY * 120;
const ENTRY_THRESHOLD: u32 = DAY * 30;
const ENTRY_EXTEND: u32 = DAY * 120;

#[contracttype]
#[derive(Clone)]
enum Key {
    Underlying,
    Tier,
    Adapters,
    Limits,
    Maintainer,
    AllowlistOn,
    TotalShares,
    Idle,
    Hwm,
    Basket,
    Allowed(Address),
    Shares(Address),
    State(u32),
    AccIdx(Address),
    BasketBal(Address),
    UserIdx(Address, Address),
    Owed(Address, Address),
    ReceiptCount,
    Receipt(u32),
    Pending,
}

pub fn bump_instance(env: &Env) {
    env.storage().instance().extend_ttl(INSTANCE_THRESHOLD, INSTANCE_EXTEND);
}

fn get_p<V: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>>(env: &Env, k: &Key) -> Option<V> {
    let s = env.storage().persistent();
    let v = s.get(k);
    if v.is_some() {
        s.extend_ttl(k, ENTRY_THRESHOLD, ENTRY_EXTEND);
    }
    v
}

fn set_p<V: soroban_sdk::IntoVal<Env, soroban_sdk::Val>>(env: &Env, k: &Key, v: &V) {
    let s = env.storage().persistent();
    s.set(k, v);
    s.extend_ttl(k, ENTRY_THRESHOLD, ENTRY_EXTEND);
}

pub fn set_config(
    env: &Env,
    underlying: &Address,
    tier: &Tier,
    adapters: &Vec<Address>,
    limits: &Vec<i128>,
    maintainer: &Address,
) {
    let i = env.storage().instance();
    i.set(&Key::Underlying, underlying);
    i.set(&Key::Tier, tier);
    i.set(&Key::Adapters, adapters);
    i.set(&Key::Limits, limits);
    i.set(&Key::Maintainer, maintainer);
    bump_instance(env);
}

pub fn underlying(env: &Env) -> Address {
    env.storage().instance().get(&Key::Underlying).unwrap()
}
pub fn tier(env: &Env) -> Tier {
    env.storage().instance().get(&Key::Tier).unwrap()
}
pub fn adapters(env: &Env) -> Vec<Address> {
    env.storage().instance().get(&Key::Adapters).unwrap()
}
pub fn limits(env: &Env) -> Vec<i128> {
    env.storage().instance().get(&Key::Limits).unwrap()
}
pub fn maintainer(env: &Env) -> Address {
    env.storage().instance().get(&Key::Maintainer).unwrap()
}

pub fn set_allowlist_on(env: &Env, on: bool) {
    env.storage().instance().set(&Key::AllowlistOn, &on);
}
pub fn allowlist_on(env: &Env) -> bool {
    env.storage().instance().get(&Key::AllowlistOn).unwrap_or(false)
}
pub fn set_allowed(env: &Env, a: &Address) {
    set_p(env, &Key::Allowed(a.clone()), &true);
}
pub fn is_allowed(env: &Env, a: &Address) -> bool {
    get_p::<bool>(env, &Key::Allowed(a.clone())).unwrap_or(false)
}

pub fn total_shares(env: &Env) -> i128 {
    env.storage().instance().get(&Key::TotalShares).unwrap_or(0)
}
pub fn set_total_shares(env: &Env, v: i128) {
    env.storage().instance().set(&Key::TotalShares, &v);
}
pub fn idle(env: &Env) -> i128 {
    env.storage().instance().get(&Key::Idle).unwrap_or(0)
}
pub fn set_idle(env: &Env, v: i128) {
    if v < 0 {
        panic!("negative idle");
    }
    env.storage().instance().set(&Key::Idle, &v);
}
pub fn hwm(env: &Env) -> i128 {
    env.storage().instance().get(&Key::Hwm).unwrap_or(0)
}
pub fn set_hwm(env: &Env, v: i128) {
    env.storage().instance().set(&Key::Hwm, &v);
}

pub fn shares(env: &Env, user: &Address) -> i128 {
    get_p(env, &Key::Shares(user.clone())).unwrap_or(0)
}
pub fn set_shares(env: &Env, user: &Address, v: i128) {
    set_p(env, &Key::Shares(user.clone()), &v);
}

pub fn adapter_state(env: &Env, i: u32) -> AdapterState {
    get_p(env, &Key::State(i)).unwrap()
}
pub fn set_adapter_state(env: &Env, i: u32, s: &AdapterState) {
    set_p(env, &Key::State(i), s);
}

pub fn basket(env: &Env) -> Vec<Address> {
    env.storage().instance().get(&Key::Basket).unwrap_or(Vec::new(env))
}
pub fn add_basket_token(env: &Env, t: &Address) {
    let mut b = basket(env);
    if !b.contains(t) {
        b.push_back(t.clone());
        env.storage().instance().set(&Key::Basket, &b);
    }
}
pub fn acc_idx(env: &Env, t: &Address) -> i128 {
    get_p(env, &Key::AccIdx(t.clone())).unwrap_or(0)
}
pub fn set_acc_idx(env: &Env, t: &Address, v: i128) {
    set_p(env, &Key::AccIdx(t.clone()), &v);
}
pub fn basket_bal(env: &Env, t: &Address) -> i128 {
    get_p(env, &Key::BasketBal(t.clone())).unwrap_or(0)
}
pub fn set_basket_bal(env: &Env, t: &Address, v: i128) {
    set_p(env, &Key::BasketBal(t.clone()), &v);
}
pub fn user_idx(env: &Env, u: &Address, t: &Address) -> i128 {
    get_p(env, &Key::UserIdx(u.clone(), t.clone())).unwrap_or(0)
}
pub fn set_user_idx(env: &Env, u: &Address, t: &Address, v: i128) {
    set_p(env, &Key::UserIdx(u.clone(), t.clone()), &v);
}
pub fn owed(env: &Env, u: &Address, t: &Address) -> i128 {
    get_p(env, &Key::Owed(u.clone(), t.clone())).unwrap_or(0)
}
pub fn set_owed(env: &Env, u: &Address, t: &Address, v: i128) {
    set_p(env, &Key::Owed(u.clone(), t.clone()), &v);
}

pub fn receipt_count(env: &Env) -> u32 {
    env.storage().instance().get(&Key::ReceiptCount).unwrap_or(0)
}
pub fn push_receipt(env: &Env, r: &Receipt) {
    set_p(env, &Key::Receipt(r.id), r);
    env.storage().instance().set(&Key::ReceiptCount, &(r.id + 1));
}
pub fn receipt(env: &Env, id: u32) -> Option<Receipt> {
    env.storage().persistent().get(&Key::Receipt(id))
}

#[cfg(test)]
pub fn shares_key(user: &Address) -> impl soroban_sdk::IntoVal<Env, soroban_sdk::Val> {
    Key::Shares(user.clone())
}

pub fn pending(env: &Env) -> Vec<PendingBounty> {
    get_p(env, &Key::Pending).unwrap_or(Vec::new(env))
}
pub fn set_pending(env: &Env, v: &Vec<PendingBounty>) {
    set_p(env, &Key::Pending, v);
}
