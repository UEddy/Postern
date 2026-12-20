//! Types and the adapter interface shared by the Postern vault and every
//! protocol adapter.
//!
//! An adapter is a small contract that holds one protocol position on behalf
//! of exactly one vault (its owner). It reads the protocol's own public state
//! to report danger signals, and it performs deposits, withdrawals and exits
//! when its owner asks.
#![no_std]
#![allow(
    clippy::inconsistent_digit_grouping,
    clippy::zero_prefixed_literal,
    clippy::too_many_arguments
)]

use soroban_sdk::{contractclient, contracttype, Address, Env, Symbol, Vec};

pub mod math;

/// No danger.
pub const SEV_NONE: u32 = 0;
/// A slow warning: the vault leaves in stages.
pub const SEV_SLOW: u32 = 1;
/// A hard warning: the vault leaves with everything the protocol will release.
pub const SEV_FULL: u32 = 2;
/// A hard warning that nobody can switch on and off cheaply (a code upgrade,
/// a swapped oracle, a pause, an admin change, a frozen balance, socialised
/// bad debt). Acts like `SEV_FULL`, but the vault leaves on the first read
/// instead of waiting out `hold_ledgers`.
pub const SEV_FIRM: u32 = 3;

/// Basis points in one whole.
pub const BPS: i128 = 10_000;

/// One fired rule, as read on chain by an adapter.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Signal {
    /// Short rule name, for example `status`, `q4w`, `util`, `price`, `wasm`.
    pub rule: Symbol,
    /// `SEV_SLOW`, `SEV_FULL` or `SEV_FIRM`.
    pub severity: u32,
    /// The reading that fired the rule (units depend on the rule).
    pub value: i128,
    /// The threshold it crossed, in the same units.
    pub limit: i128,
    /// True when the rule is driven by a backstop or insurance layer that
    /// other pools share. The vault will not move funds into another pool of
    /// the same protocol after such a rule fires.
    pub shared_risk: bool,
}

/// The entry screen result for an adapter's pool or vault.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Screen {
    pub pass: bool,
    /// Every reason the screen failed, plus warnings that do not fail it.
    pub reasons: Vec<Symbol>,
    pub warnings: Vec<Symbol>,
}

/// What an exit sent back to the vault.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExitOut {
    /// Tokens returned to the vault, one entry per token.
    pub tokens: Vec<Address>,
    /// Amount returned for each token, same order as `tokens`.
    pub amounts: Vec<i128>,
    /// Position units (in the vault's underlying asset) that left the protocol.
    pub position_out: i128,
}

/// The interface every adapter implements.
///
/// `screen`, `read_signals` and `position_value` are read only. `update` is
/// permissionless and only moves rate limited reference values. `deposit`,
/// `withdraw` and `exit` can only be called by the owner vault.
#[contractclient(name = "AdapterClient")]
pub trait Adapter {
    /// The token the owner vault deposits into this adapter.
    fn underlying(env: Env) -> Address;
    /// The vault that owns this adapter.
    fn owner(env: Env) -> Address;
    /// The protocol pool or vault this adapter holds a position in.
    fn target(env: Env) -> Address;
    /// Entry screen against the instance's fixed rules.
    fn screen(env: Env) -> Screen;
    /// Every rule that fires right now.
    fn read_signals(env: Env) -> Vec<Signal>;
    /// Move rate limited reference values toward current readings.
    fn update(env: Env);
    /// Current value of the position, in units of `underlying`.
    fn position_value(env: Env) -> i128;
    /// Supply `amount` of underlying, already transferred to the adapter.
    fn deposit(env: Env, amount: i128);
    /// Withdraw up to `amount` of underlying to the owner. Returns the amount sent.
    fn withdraw(env: Env, amount: i128) -> i128;
    /// How much more underlying this adapter will take now, or `i128::MAX`
    /// for no limit of its own (for example a cap sized to the protocol's
    /// free liquidity). Optional: the vault treats a missing or failing call
    /// as no limit.
    fn room(env: Env) -> i128;
    /// Leave `share_bps` of the position (10000 = all of it, capped by what the
    /// protocol will release now). Every returned token goes to the owner.
    fn exit(env: Env, share_bps: u32) -> ExitOut;
}

/// Issuer-freeze check. For each token, asks the token contract whether each
/// holder is still authorized (`authorized(id)`, which Stellar Asset
/// Contracts expose). A `false` means the issuer has frozen that balance.
/// Tokens without the function are skipped. Returns a firm full-exit signal
/// `issuer_freeze` (only the issuer can switch it) whose value is the number
/// of frozen balances found.
pub fn issuer_freeze(env: &Env, tokens: &Vec<Address>, holders: &Vec<Address>) -> Option<Signal> {
    use soroban_sdk::{IntoVal, Val};
    let f = Symbol::new(env, "authorized");
    let mut frozen: i128 = 0;
    for t in tokens.iter() {
        for h in holders.iter() {
            let args: Vec<Val> = Vec::from_array(env, [h.into_val(env)]);
            if let Ok(Ok(false)) = env.try_invoke_contract::<bool, soroban_sdk::Error>(&t, &f, args) {
                frozen += 1;
            }
        }
    }
    if frozen > 0 {
        Some(Signal {
            rule: Symbol::new(env, "issuer_freeze"),
            severity: SEV_FIRM,
            value: frozen,
            limit: 0,
            shared_risk: false,
        })
    } else {
        None
    }
}
