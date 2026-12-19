//! A testnet faucet for the demo token. NOT for real funds.
//!
//! It holds demo tokens and sends a fixed amount once to each address that
//! asks, so anyone can try the deposit widget without the deploy keys.
#![no_std]

use soroban_sdk::{contract, contracterror, contractimpl, contracttype, panic_with_error, token, Address, Env};

#[contracttype]
enum Key {
    Token,
    Amount,
    Claimed(Address),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum FaucetError {
    AlreadyClaimed = 1,
    Empty = 2,
}

#[contract]
pub struct DemoFaucet;

const DAY: u32 = 17_280;

#[contractimpl]
impl DemoFaucet {
    pub fn __constructor(env: Env, token: Address, amount: i128) {
        env.storage().instance().set(&Key::Token, &token);
        env.storage().instance().set(&Key::Amount, &amount);
    }

    /// Send the fixed amount to `to`, once per address.
    pub fn claim(env: Env, to: Address) -> i128 {
        to.require_auth();
        let key = Key::Claimed(to.clone());
        if env.storage().persistent().has(&key) {
            panic_with_error!(&env, FaucetError::AlreadyClaimed);
        }
        let token_id: Address = env.storage().instance().get(&Key::Token).unwrap();
        let amount: i128 = env.storage().instance().get(&Key::Amount).unwrap();
        let t = token::Client::new(&env, &token_id);
        let me = env.current_contract_address();
        if t.balance(&me) < amount {
            panic_with_error!(&env, FaucetError::Empty);
        }
        env.storage().persistent().set(&key, &true);
        env.storage().persistent().extend_ttl(&key, DAY * 7, DAY * 30);
        env.storage().instance().extend_ttl(DAY * 7, DAY * 30);
        t.transfer(&me, &to, &amount);
        amount
    }

    pub fn claimed(env: Env, who: Address) -> bool {
        env.storage().persistent().has(&Key::Claimed(who))
    }

    pub fn token(env: Env) -> Address {
        env.storage().instance().get(&Key::Token).unwrap()
    }

    pub fn amount(env: Env) -> i128 {
        env.storage().instance().get(&Key::Amount).unwrap()
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::testutils::Address as _;

    fn setup() -> (Env, DemoFaucetClient<'static>, token::Client<'static>) {
        let env = Env::default();
        env.mock_all_auths();
        let sac = env.register_stellar_asset_contract_v2(Address::generate(&env));
        let id = env.register(DemoFaucet, (sac.address(), 1_000i128));
        token::StellarAssetClient::new(&env, &sac.address()).mint(&id, &2_500);
        let f = DemoFaucetClient::new(&env, &id);
        let t = token::Client::new(&env, &sac.address());
        (env, f, t)
    }

    #[test]
    fn claims_once_per_address() {
        let (env, f, t) = setup();
        let a = Address::generate(&env);
        assert_eq!(f.claim(&a), 1_000);
        assert_eq!(t.balance(&a), 1_000);
        assert!(f.claimed(&a));
        assert_eq!(
            f.try_claim(&a),
            Err(Ok(soroban_sdk::Error::from_contract_error(
                FaucetError::AlreadyClaimed as u32
            )))
        );
    }

    #[test]
    fn stops_when_empty() {
        let (env, f, _t) = setup();
        f.claim(&Address::generate(&env));
        f.claim(&Address::generate(&env));
        assert_eq!(
            f.try_claim(&Address::generate(&env)),
            Err(Ok(soroban_sdk::Error::from_contract_error(FaucetError::Empty as u32)))
        );
    }
}
