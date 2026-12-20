use postern_shared::Signal;
use soroban_sdk::{contracterror, contracttype, Address, Map, Symbol, Vec};

/// Adapter states.
pub const ST_OPEN: u32 = 0;
pub const ST_STAGED: u32 = 1;
pub const ST_EXITED: u32 = 2;

/// The fixed rules of one vault instance (a risk tier). Set once in the
/// constructor; there is no admin and no upgrade path.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Tier {
    pub name: Symbol,
    /// A rule must read true at two observations at least this many ledgers
    /// apart before the vault acts on it.
    pub hold_ledgers: u32,
    /// Observations further apart than this restart the hold count.
    pub max_gap_ledgers: u32,
    /// Every rule must read false for this many ledgers before `reopen`.
    pub reopen_ledgers: u32,
    /// Share of the remaining position a staged exit takes.
    pub stage_bps: u32,
    /// Minimum ledgers between two staged exits from one adapter.
    pub stage_interval: u32,
    /// Bounty for the caller of a confirmed exit, as a share of the position
    /// that left; paid as that share of every token that came back.
    pub bounty_bps: u32,
    /// Hard cap on that bounty, in underlying units.
    pub bounty_cap: i128,
    /// Fee on yield above the high water mark, paid to the maintainer in shares.
    pub fee_bps: u32,
    /// After a full exit, move what came back to the next screened adapter
    /// (never after a shared-risk rule such as a Blend backstop queue).
    pub move_on_exit: bool,
    /// Largest share of the vault's value one adapter may hold, in bps
    /// (10000 = no cap). New money is spread evenly across open adapters up
    /// to this cap, so an attack on one pool can take at most this share.
    pub max_share_bps: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdapterState {
    pub status: u32,
    /// Ledger each currently firing rule was first seen.
    pub first_seen: Map<Symbol, u32>,
    pub last_obs: u32,
    /// Ledger since which no rule has fired (0 while a rule fires).
    pub clear_since: u32,
    pub last_stage: u32,
    /// A rule marked as shared risk confirmed here: new deposits wait in the
    /// vault, for every adapter, until this one reopens.
    pub shared_hold: bool,
}

/// One exit, kept on chain so any page can export it as a statement.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub id: u32,
    pub adapter: Address,
    pub target: Address,
    pub ledger: u32,
    pub timestamp: u64,
    pub severity: u32,
    /// The confirmed rules with their readings.
    pub signals: Vec<Signal>,
    pub share_bps: u32,
    pub tokens: Vec<Address>,
    pub amounts: Vec<i128>,
    pub position_out: i128,
    /// Position value left in the protocol after this exit.
    pub position_left: i128,
    /// Bounty in underlying units of the position; the caller got this share
    /// of each returned token.
    pub bounty: i128,
    pub caller: Address,
    pub moved: i128,
}

/// What a page or widget needs to show one adapter.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdapterView {
    pub adapter: Address,
    pub target: Address,
    pub status: u32,
    pub limit: i128,
    /// -1 when the protocol could not be read.
    pub value: i128,
    pub readable: bool,
    pub signals: Vec<Signal>,
    pub first_seen: Map<Symbol, u32>,
    pub clear_since: u32,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum VaultError {
    NotAllowed = 1,
    ZeroAmount = 2,
    FirstDepositTooSmall = 3,
    AdapterUnreadable = 4,
    InsufficientLiquidity = 5,
    BadConfig = 6,
    NotReady = 7,
    BadIndex = 8,
    NoShares = 9,
}

/// An exit bounty held back until the danger has lasted: paid to `caller` at
/// the first poke from `due` on if one of `rules` still reads true on that
/// adapter, otherwise returned to the depositors. A one-ledger spike forces
/// at most an exit that a keeper reopens, and pays nobody.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingBounty {
    pub receipt: u32,
    pub adapter: u32,
    pub caller: Address,
    pub tokens: Vec<Address>,
    pub amounts: Vec<i128>,
    pub rules: Vec<Symbol>,
    pub due: u32,
}
