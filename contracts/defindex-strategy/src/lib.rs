//! Postern as a DeFindex strategy.
//!
//! DeFindex vaults allocate to strategies through one interface
//! (`DeFindexStrategyTrait` in defindex-io/stellar-contracts,
//! strategies/core). This contract implements it on top of a Postern vault,
//! so a DeFindex vault, and every wallet built on DeFindex, can hold a
//! guarded position: money goes in through Postern's entry screen and comes
//! out on Postern's exit rules.
//!
//! `init_args` is `[postern_vault]`. The strategy holds Postern shares and
//! tracks them per depositor (`from`, usually a DeFindex vault), so several
//! DeFindex vaults can share one strategy. Balances are reported in the
//! underlying asset, as the trait requires. `harvest` asks Postern to check
//! its rules (`poke_for`), and any exit bounty is held for the harvester and
//! paid to them by Postern, so a DeFindex keeper that harvests also keeps the
//! exit layer awake.
#![no_std]

use postern_shared::math;
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contract, contractclient, contracterror, contractimpl, contracttype, symbol_short, token, vec, Address, Bytes, Env,
    IntoVal, String, Symbol, Val, Vec,
};

/// The parts of the Postern vault this strategy calls.
#[allow(dead_code)]
#[contractclient(name = "PosternClient")]
pub trait Postern {
    fn underlying(env: Env) -> Address;
    fn deposit_light(env: Env, from: Address, amount: i128) -> i128;
    fn withdraw(env: Env, owner: Address, shares: i128) -> i128;
    fn poke_for(env: Env, caller: Address, pay_to: Address) -> u32;
    fn shares(env: Env, user: Address) -> i128;
    fn value_of(env: Env, user: Address) -> i128;
}

/// Error codes as in DeFindex's strategy core.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum StrategyError {
    NotInitialized = 401,
    NegativeNotAllowed = 410,
    InvalidArgument = 411,
    InsufficientBalance = 412,
    UnderflowOverflow = 413,
    OnlyPositiveAmountAllowed = 417,
}

#[contracttype]
enum Key {
    Asset,
    Vault,
    Shares(Address),
    Total,
}

// DeFindex's event layout: topics (strategy name, action), data struct.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepositEvent {
    pub amount: i128,
    pub from: Address,
}
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WithdrawEvent {
    pub amount: i128,
    pub from: Address,
}
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HarvestEvent {
    pub amount: i128,
    pub from: Address,
    pub price_per_share: i128,
}

const NAME: &str = "PosternStrategy";
const DAY: u32 = 17_280;
const SCALAR: i128 = 1_0000000;

#[contract]
pub struct PosternStrategy;

fn vault(env: &Env) -> Result<Address, StrategyError> {
    env.storage()
        .instance()
        .get(&Key::Vault)
        .ok_or(StrategyError::NotInitialized)
}
fn asset(env: &Env) -> Result<Address, StrategyError> {
    env.storage()
        .instance()
        .get(&Key::Asset)
        .ok_or(StrategyError::NotInitialized)
}
fn bump(env: &Env) {
    env.storage().instance().extend_ttl(DAY * 30, DAY * 120);
}
fn shares_of(env: &Env, who: &Address) -> i128 {
    let k = Key::Shares(who.clone());
    match env.storage().persistent().get::<_, i128>(&k) {
        Some(v) => {
            env.storage().persistent().extend_ttl(&k, DAY * 30, DAY * 120);
            v
        }
        None => 0,
    }
}
fn set_shares(env: &Env, who: &Address, v: i128) {
    let k = Key::Shares(who.clone());
    if v == 0 {
        env.storage().persistent().remove(&k);
    } else {
        env.storage().persistent().set(&k, &v);
        env.storage().persistent().extend_ttl(&k, DAY * 30, DAY * 120);
    }
}
fn total(env: &Env) -> i128 {
    env.storage().instance().get(&Key::Total).unwrap_or(0)
}
fn emit<T: IntoVal<Env, Val>>(env: &Env, action: Symbol, data: T) {
    #[allow(deprecated)]
    env.events().publish((String::from_str(env, NAME), action), data);
}

/// Value of `n` of this strategy's Postern shares, in the underlying.
fn value_of_shares(env: &Env, n: i128) -> i128 {
    let t = total(env);
    if t == 0 || n == 0 {
        return 0;
    }
    let v = PosternClient::new(env, &vault(env).unwrap()).value_of(&env.current_contract_address());
    math::mul_div_floor(env, v, n, t)
}

#[contractimpl]
impl PosternStrategy {
    pub fn __constructor(env: Env, asset: Address, init_args: Vec<Val>) {
        let v: Address = init_args
            .get(0)
            .map(|x| x.into_val(&env))
            .unwrap_or_else(|| soroban_sdk::panic_with_error!(&env, StrategyError::InvalidArgument));
        if PosternClient::new(&env, &v).underlying() != asset {
            soroban_sdk::panic_with_error!(&env, StrategyError::InvalidArgument);
        }
        env.storage().instance().set(&Key::Asset, &asset);
        env.storage().instance().set(&Key::Vault, &v);
        bump(&env);
    }

    pub fn asset(env: Env) -> Result<Address, StrategyError> {
        bump(&env);
        asset(&env)
    }

    /// The Postern vault behind this strategy.
    pub fn postern(env: Env) -> Result<Address, StrategyError> {
        vault(&env)
    }

    pub fn deposit(env: Env, amount: i128, from: Address) -> Result<i128, StrategyError> {
        if amount <= 0 {
            return Err(StrategyError::OnlyPositiveAmountAllowed);
        }
        from.require_auth();
        bump(&env);
        let me = env.current_contract_address();
        let a = asset(&env)?;
        let v = vault(&env)?;
        token::Client::new(&env, &a).transfer(&from, &me, &amount);

        // Postern pulls the deposit from this contract one call deeper, so
        // authorize exactly that transfer for the next call.
        env.authorize_as_current_contract(vec![
            &env,
            InvokerContractAuthEntry::Contract(SubContractInvocation {
                context: ContractContext {
                    contract: a.clone(),
                    fn_name: Symbol::new(&env, "transfer"),
                    args: (me.clone(), v.clone(), amount).into_val(&env),
                },
                sub_invocations: Vec::new(&env),
            }),
        ]);
        // A DeFindex deposit or rebalance runs inside DeFindex's own
        // transaction, where reading every adapter's rules again would pass
        // Soroban's budget: Postern uses its last recent poke instead, and
        // keeps the money waiting if there is none.
        let minted = PosternClient::new(&env, &v).deposit_light(&me, &amount);

        set_shares(
            &env,
            &from,
            shares_of(&env, &from)
                .checked_add(minted)
                .ok_or(StrategyError::UnderflowOverflow)?,
        );
        env.storage().instance().set(
            &Key::Total,
            &total(&env)
                .checked_add(minted)
                .ok_or(StrategyError::UnderflowOverflow)?,
        );
        emit(
            &env,
            symbol_short!("deposit"),
            DepositEvent {
                amount,
                from: from.clone(),
            },
        );
        Ok(value_of_shares(&env, shares_of(&env, &from)))
    }

    /// Ask Postern to check its rules. The bounty for any exit this call
    /// makes is held by Postern for `from` and paid to `from` directly once
    /// the danger has lasted, so the strategy never holds it and no later
    /// harvester can take it. The strategy itself harvests nothing, so the
    /// event's `amount` is 0.
    pub fn harvest(env: Env, from: Address, _data: Option<Bytes>) -> Result<(), StrategyError> {
        from.require_auth();
        bump(&env);
        let me = env.current_contract_address();
        PosternClient::new(&env, &vault(&env)?).poke_for(&me, &from);
        let pps = if total(&env) > 0 {
            math::mul_div_floor(&env, value_of_shares(&env, total(&env)), SCALAR, total(&env))
        } else {
            SCALAR
        };
        emit(
            &env,
            symbol_short!("harvest"),
            HarvestEvent {
                amount: 0,
                from,
                price_per_share: pps,
            },
        );
        Ok(())
    }

    pub fn withdraw(env: Env, amount: i128, from: Address, to: Address) -> Result<i128, StrategyError> {
        from.require_auth();
        if amount <= 0 {
            return Err(StrategyError::OnlyPositiveAmountAllowed);
        }
        bump(&env);
        let mine = shares_of(&env, &from);
        let value = value_of_shares(&env, mine);
        if amount > value {
            return Err(StrategyError::InsufficientBalance);
        }
        // shares for `amount`, rounded up so `to` gets at least `amount`,
        // never more than `from` holds
        let burn = if amount == value {
            mine
        } else {
            math::mul_div_ceil(&env, amount, mine, value).min(mine)
        };
        let me = env.current_contract_address();
        let out = PosternClient::new(&env, &vault(&env)?).withdraw(&me, &burn);
        set_shares(&env, &from, mine - burn);
        env.storage().instance().set(&Key::Total, &(total(&env) - burn));
        token::Client::new(&env, &asset(&env)?).transfer(&me, &to, &out);
        emit(
            &env,
            symbol_short!("withdraw"),
            WithdrawEvent {
                amount: out,
                from: from.clone(),
            },
        );
        Ok(value_of_shares(&env, shares_of(&env, &from)))
    }

    pub fn balance(env: Env, from: Address) -> Result<i128, StrategyError> {
        bump(&env);
        Ok(value_of_shares(&env, shares_of(&env, &from)))
    }
}

mod test;
