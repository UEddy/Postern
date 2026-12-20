//! A SEP-40 price oracle for the demo and the tests. NOT for real funds.
//!
//! The admin pushes prices. It can be deployed with or without a `max_age`
//! getter, so the demo can show one pool whose oracle enforces a maximum
//! price age (like Blend's oracle aggregator) and one whose oracle does not.
//!
//! `restamp` lets anyone re-publish the admin's last price at the current
//! time, so a public testnet demo keeps working after its deploy keys are
//! gone. It never changes a price. A real oracle has no such function.
//!
//! `set_open(true)` turns an instance into a drill oracle: anyone may then
//! post any price, so a visitor to the testnet drill page can poison a round
//! themselves and watch Postern leave. Off by default; a real oracle has no
//! such switch.
#![no_std]

use soroban_sdk::{contract, contracterror, contractimpl, contracttype, panic_with_error, Address, Env, Symbol};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

#[contracttype]
enum Key {
    Admin,
    Decimals,
    MaxAge,
    Last(Asset),
    LastTs,
    Open,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum OracleError {
    NoMaxAge = 1,
    BadPrice = 2,
}

#[contract]
pub struct DemoOracle;

const TTL_THRESHOLD: u32 = 17_280 * 7;
const TTL_EXTEND: u32 = 17_280 * 30;

#[contractimpl]
impl DemoOracle {
    /// `max_age = 0` deploys an oracle with no max age check.
    pub fn __constructor(env: Env, admin: Address, decimals: u32, max_age: u64) {
        env.storage().instance().set(&Key::Admin, &admin);
        env.storage().instance().set(&Key::Decimals, &decimals);
        env.storage().instance().set(&Key::MaxAge, &max_age);
    }

    /// Admin only: let anyone post prices (`true`) or only the admin (`false`).
    pub fn set_open(env: Env, open: bool) {
        let admin: Address = env.storage().instance().get(&Key::Admin).unwrap();
        admin.require_auth();
        env.storage().instance().set(&Key::Open, &open);
        env.storage().instance().extend_ttl(TTL_THRESHOLD, TTL_EXTEND);
    }

    /// Whether anyone may post prices (a drill oracle).
    pub fn is_open(env: Env) -> bool {
        env.storage().instance().get(&Key::Open).unwrap_or(false)
    }

    pub fn set_price(env: Env, asset: Address, price: i128) {
        if !Self::is_open(env.clone()) {
            let admin: Address = env.storage().instance().get(&Key::Admin).unwrap();
            admin.require_auth();
        }
        if price <= 0 {
            panic_with_error!(&env, OracleError::BadPrice);
        }
        let ts = env.ledger().timestamp();
        let key = Key::Last(Asset::Stellar(asset));
        env.storage()
            .persistent()
            .set(&key, &PriceData { price, timestamp: ts });
        env.storage().persistent().extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
        env.storage().instance().set(&Key::LastTs, &ts);
        env.storage().instance().extend_ttl(TTL_THRESHOLD, TTL_EXTEND);
    }

    /// Demo only: re-publish the last admin price for `asset` with the
    /// current timestamp. Anyone may call it; the price stays the same.
    pub fn restamp(env: Env, asset: Address) -> PriceData {
        let key = Key::Last(Asset::Stellar(asset));
        let mut p: PriceData = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or_else(|| panic_with_error!(&env, OracleError::BadPrice));
        p.timestamp = env.ledger().timestamp();
        env.storage().persistent().set(&key, &p);
        env.storage().persistent().extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
        env.storage().instance().set(&Key::LastTs, &p.timestamp);
        env.storage().instance().extend_ttl(TTL_THRESHOLD, TTL_EXTEND);
        p
    }

    pub fn decimals(env: Env) -> u32 {
        env.storage().instance().get(&Key::Decimals).unwrap()
    }

    pub fn resolution(_env: Env) -> u32 {
        300
    }

    pub fn last_timestamp(env: Env) -> u64 {
        env.storage().instance().get(&Key::LastTs).unwrap_or(0)
    }

    /// Present only in spirit on oracles that enforce an age; here it panics
    /// when the oracle was deployed with `max_age = 0`.
    pub fn max_age(env: Env) -> u64 {
        let age: u64 = env.storage().instance().get(&Key::MaxAge).unwrap();
        if age == 0 {
            panic_with_error!(&env, OracleError::NoMaxAge);
        }
        age
    }

    pub fn lastprice(env: Env, asset: Asset) -> Option<PriceData> {
        let p: Option<PriceData> = env.storage().persistent().get(&Key::Last(asset));
        let age: u64 = env.storage().instance().get(&Key::MaxAge).unwrap();
        match p {
            Some(p) if age > 0 && env.ledger().timestamp() > p.timestamp + age => None,
            other => other,
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::testutils::{Address as _, Ledger};

    #[test]
    fn stale_price_reads_none_and_restamp_keeps_the_price() {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let asset = Address::generate(&env);
        let id = env.register(DemoOracle, (admin, 7u32, 900u64));
        let o = DemoOracleClient::new(&env, &id);
        o.set_price(&asset, &12_345);
        env.ledger().with_mut(|l| l.timestamp += 901);
        assert_eq!(o.lastprice(&Asset::Stellar(asset.clone())), None);
        let p = o.restamp(&asset);
        assert_eq!(p.price, 12_345);
        assert_eq!(o.lastprice(&Asset::Stellar(asset.clone())).unwrap().price, 12_345);
    }

    #[test]
    fn restamp_needs_an_admin_price_first() {
        let env = Env::default();
        let id = env.register(DemoOracle, (Address::generate(&env), 7u32, 900u64));
        let o = DemoOracleClient::new(&env, &id);
        assert!(o.try_restamp(&Address::generate(&env)).is_err());
    }

    #[test]
    fn only_the_admin_posts_until_the_oracle_is_opened() {
        let env = Env::default();
        let admin = Address::generate(&env);
        let asset = Address::generate(&env);
        let id = env.register(DemoOracle, (admin, 7u32, 900u64));
        let o = DemoOracleClient::new(&env, &id);
        // no auth mocked: a stranger cannot post
        assert!(!o.is_open());
        assert!(o.try_set_price(&asset, &10_000_000).is_err());
        env.mock_all_auths();
        o.set_open(&true);
        env.set_auths(&[]);
        // opened: a post needs no one's auth
        o.set_price(&asset, &30_000_000);
        assert!(o.is_open());
        assert_eq!(o.lastprice(&Asset::Stellar(asset)).unwrap().price, 30_000_000);
    }

    #[test]
    fn no_max_age_oracle_panics_on_max_age() {
        let env = Env::default();
        let id = env.register(DemoOracle, (Address::generate(&env), 7u32, 0u64));
        assert!(DemoOracleClient::new(&env, &id).try_max_age().is_err());
    }
}
