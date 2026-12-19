//! A model of an Aquarius constant product pool that follows the documented
//! interface (docs.aqua.network): `get_tokens`, `get_reserves`,
//! `get_total_shares`, `share_id`, `estimate_swap`, `withdraw` (which burns
//! the user's LP shares with `share_token.burn(user, amount)`), and the swap
//! and deposit kill switches. Withdrawals stay open when swaps are killed.

use soroban_sdk::{
    contract, contractimpl, contracttype,
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, Vec,
};

#[contracttype]
enum PKey {
    Tokens,
    Share,
    KSwap,
    KDep,
}

#[contract]
pub struct ModelPool;

#[contractimpl]
impl ModelPool {
    pub fn __constructor(env: Env, t0: Address, t1: Address, share: Address) {
        env.storage().instance().set(&PKey::Tokens, &vec![&env, t0, t1]);
        env.storage().instance().set(&PKey::Share, &share);
        env.storage().instance().set(&PKey::KSwap, &false);
        env.storage().instance().set(&PKey::KDep, &false);
    }
    pub fn get_tokens(env: Env) -> Vec<Address> {
        env.storage().instance().get(&PKey::Tokens).unwrap()
    }
    pub fn share_id(env: Env) -> Address {
        env.storage().instance().get(&PKey::Share).unwrap()
    }
    pub fn get_reserves(env: Env) -> Vec<u128> {
        let me = env.current_contract_address();
        let t = Self::get_tokens(env.clone());
        vec![
            &env,
            TokenClient::new(&env, &t.get_unchecked(0)).balance(&me) as u128,
            TokenClient::new(&env, &t.get_unchecked(1)).balance(&me) as u128,
        ]
    }
    pub fn get_total_shares(env: Env) -> u128 {
        let s = Self::share_id(env.clone());
        // shares outstanding = SAC total; the model tracks it via a stored counter
        env.storage().instance().get::<_, u128>(&s).unwrap_or(0)
    }
    pub fn get_is_killed_swap(env: Env) -> bool {
        env.storage().instance().get(&PKey::KSwap).unwrap()
    }
    pub fn get_is_killed_deposit(env: Env) -> bool {
        env.storage().instance().get(&PKey::KDep).unwrap()
    }
    pub fn kill(env: Env, swap: bool, dep: bool) {
        env.storage().instance().set(&PKey::KSwap, &swap);
        env.storage().instance().set(&PKey::KDep, &dep);
    }
    pub fn deposit(env: Env, user: Address, desired: Vec<u128>, _min_shares: u128) -> u128 {
        user.require_auth();
        let me = env.current_contract_address();
        let t = Self::get_tokens(env.clone());
        let total = Self::get_total_shares(env.clone());
        let r = Self::get_reserves(env.clone());
        let shares = if total == 0 {
            desired.get_unchecked(0) + desired.get_unchecked(1)
        } else {
            desired.get_unchecked(0) * total / r.get_unchecked(0)
        };
        for i in 0..2u32 {
            TokenClient::new(&env, &t.get_unchecked(i)).transfer(&user, &me, &(desired.get_unchecked(i) as i128));
        }
        let s = Self::share_id(env.clone());
        StellarAssetClient::new(&env, &s).mint(&user, &(shares as i128));
        env.storage().instance().set(&s, &(total + shares));
        shares
    }
    pub fn estimate_swap(env: Env, in_idx: u32, out_idx: u32, in_amount: u128) -> u128 {
        let r = Self::get_reserves(env);
        let ri = r.get_unchecked(in_idx);
        let ro = r.get_unchecked(out_idx);
        let in_fee = in_amount * 9_970 / 10_000;
        ro * in_fee / (ri + in_fee)
    }
    pub fn swap(env: Env, user: Address, in_idx: u32, out_idx: u32, in_amount: u128) -> u128 {
        assert!(!Self::get_is_killed_swap(env.clone()));
        user.require_auth();
        let out = Self::estimate_swap(env.clone(), in_idx, out_idx, in_amount);
        let me = env.current_contract_address();
        let t = Self::get_tokens(env.clone());
        TokenClient::new(&env, &t.get_unchecked(in_idx)).transfer(&user, &me, &(in_amount as i128));
        TokenClient::new(&env, &t.get_unchecked(out_idx)).transfer(&me, &user, &(out as i128));
        out
    }
    /// Withdrawals stay open even when swaps and deposits are killed.
    pub fn withdraw(env: Env, user: Address, share_amount: u128, min_amounts: Vec<u128>) -> Vec<u128> {
        user.require_auth();
        let me = env.current_contract_address();
        let t = Self::get_tokens(env.clone());
        let total = Self::get_total_shares(env.clone());
        let r = Self::get_reserves(env.clone());
        let s = Self::share_id(env.clone());
        TokenClient::new(&env, &s).burn(&user, &(share_amount as i128));
        env.storage().instance().set(&s, &(total - share_amount));
        let mut out = Vec::new(&env);
        for i in 0..2u32 {
            let a = r.get_unchecked(i) * share_amount / total;
            assert!(a >= min_amounts.get_unchecked(i), "min not satisfied");
            TokenClient::new(&env, &t.get_unchecked(i)).transfer(&me, &user, &(a as i128));
            out.push_back(a);
        }
        out
    }
}

