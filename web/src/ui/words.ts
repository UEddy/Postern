// Plain words for every rule and reason the contracts emit.
export const REASON: Record<string, string> = {
  not_active: "The pool is not Active, so new money stays out.",
  oracle_no_max_age: "The pool's oracle does not enforce a maximum price age.",
  oracle_age_too_long: "The pool's oracle accepts prices older than this tier allows.",
  collateral_unpriced: "The oracle has no current price for a collateral asset.",
  thin_collateral: "Collateral outside the deep-market list is more than 5% of what can be borrowed.",
  killed: "Swaps or deposits are switched off in this pool.",
  empty: "The pool holds no reserves.",
  off_peg: "A stable pair quotes more than 3% away from 1:1.",
  paused: "The vault is paused, so redeeming is blocked.",
  admin_pending: "A new admin has been proposed for the vault.",
  strategy_paused: "One of the vault's strategies is paused.",
  no_code: "The vault has no contract code.",
  issuer_freeze: "A token's issuer has frozen this contract's balance.",
};

export const SHORT: Record<string, string> = {
  not_active: "not active",
  oracle_no_max_age: "oracle has no max age",
  oracle_age_too_long: "oracle age too long",
  collateral_unpriced: "collateral unpriced",
  thin_collateral: "thin collateral",
  killed: "switched off",
  empty: "empty",
  off_peg: "off peg",
  paused: "paused",
  admin_pending: "admin change pending",
  strategy_paused: "strategy paused",
  no_code: "no code",
  issuer_freeze: "issuer freeze",
};

export const WARNING: Record<string, string> = {
  single_oracle_source: "One price source behind the oracle",
  operator_reported_aum: "Part of the money is in operator wallets",
  withdraw_needs_strategy_unwind: "Withdrawals unwind the vault's strategies",
};

export const RULE: Record<string, { name: string; unit: "bps" | "raw" | "none"; what: string }> = {
  status: { name: "Pool status", unit: "raw", what: "The pool left Active." },
  q4w: { name: "Backstop queue", unit: "bps", what: "Backstop depositors queued to withdraw." },
  util: { name: "Utilization", unit: "bps", what: "Most of the pool is lent out." },
  brate: { name: "Supply rate fell", unit: "none", what: "Bad debt was spread over suppliers." },
  oracle_swap: { name: "Oracle changed", unit: "none", what: "The pool now reads another oracle." },
  wasm: { name: "Code changed", unit: "none", what: "The pool's Wasm hash changed." },
  oracle_wasm: { name: "Oracle code changed", unit: "none", what: "The oracle's Wasm hash changed." },
  price: { name: "Price jump", unit: "bps", what: "A watched price moved past the limit against its reference." },
  oracle: { name: "Stale price", unit: "none", what: "The oracle returned no current price." },
  unreadable: { name: "Unreadable", unit: "none", what: "The protocol could not be read." },
  killed: { name: "Kill switch", unit: "none", what: "Swaps or deposits were switched off." },
  drift: { name: "Off peg", unit: "bps", what: "A stable pair drifted from 1:1." },
  drain: { name: "Reserves draining", unit: "bps", what: "Reserves fell fast since the last reading." },
  a_ramp: { name: "Amplifier ramp", unit: "none", what: "The stable pool's A is changing." },
  pps: { name: "Share price fell", unit: "bps", what: "The vault's price per share dropped." },
  paused: { name: "Paused", unit: "none", what: "The vault is paused." },
  admin: { name: "Admin change", unit: "none", what: "The vault's admin changed or is changing." },
  operator: { name: "Operator change", unit: "none", what: "The vault's operator changed." },
  idle: { name: "Low idle cash", unit: "bps", what: "Too little cash to cover exits." },
};

export const SEVERITY: Record<number, string> = { 1: "staged", 2: "full" };
