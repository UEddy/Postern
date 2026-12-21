# Postern: invariants and threat model

This is the brief an auditor starts from. Postern is unaudited. The invariants below are what the contracts must keep true. Each one names the test that checks it today, or, for the two that no test can show (7 and 8), how it was checked; the property-style test `accounting_holds_under_random_sequences` runs 12 random sequences of deposits, withdrawals, yield, exits and reopens against the first three. Each invariant is written so that a prover for Soroban (Certora's Sunbeam, for example) can take it as a rule. That proof is part of the audit stage in the [plan for mainnet](../README.md#plans-for-mainnet).

## Invariants

**Money**

1. **Solvent.** What all holders can claim (`value_of` summed over holders, plus the maintainer's fee shares) never exceeds what the vault holds: idle cash plus each adapter's `position_value`. Checked by `accounting_holds_under_random_sequences`.
2. **No dilution by donation.** Tokens sent to the vault or an adapter without a deposit never change anyone's share of the vault. The vault keeps internal balances, and the first deposit locks 1,000 shares. Checked by `donation_into_adapter_is_diluted_by_locked_shares`, `inflation_attack_does_not_steal` and `first_deposit_must_exceed_lock`.
3. **Pro rata.** A withdrawal pays the holder's share of every position, open and exited alike, and the fee only takes yield above the high water mark. Checked by `pro_rata_and_fee_on_yield`, `no_fee_below_high_water_mark` and `withdraw_pulls_from_exited_and_open_adapters`.
4. **Exit tokens go to the holders at the moment of the exit.** Tokens other than the underlying that an exit returns are claims of the holders at that ledger, and later depositors cannot take them. Checked by `exit_basket_is_claimed_pro_rata_and_not_by_later_depositors`.
5. **A way out always exists.** If an adapter cannot be read, `withdraw_now` still pays a holder their share of the idle cash and of every readable position. Checked by `unreadable_adapter_leaves_a_way_out`.

**Control**

6. **Only the vault moves money.** An adapter's `deposit` and `exit` need its owning vault's authorization, and nobody else's. Checked by `only_owner_moves_funds` (Blend adapter).
7. **No admin.** No call changes a vault's tier, adapter set, limits or allowlist after it is deployed, and no call upgrades the code. Checked by reading the contract interface: no such call exists.
8. **Narrow nested authorization.** Where a protocol pulls tokens inside its own call, the adapter authorizes exactly that one transfer to that one contract (`authorize_as_current_contract`), for that amount. Checked by reading the code: each of the six calls (the vault and the Blend, Aquarius, Upshift and DeFindex adapters and the DeFindex strategy) authorizes one call, a `transfer` (a `burn` of LP shares in the Aquarius adapter) with the exact sender, receiver or holder and amount.

**Exits and bounties**

9. **No single-read exit, except a firm rule.** A rule must read true at two observations at least `hold_ledgers` apart before an exit. Firm rules (code change, swapped oracle, pause, a price jump past `price_firm_bps`) exit on the first read. Checked by `single_read_never_exits`, `a_full_rule_still_waits_the_hold` and `firm_rule_exits_on_the_first_read_and_still_holds_the_bounty`.
10. **A bounty is paid only for danger that lasts.** The exit bounty is held for `hold_ledgers` and paid only if the rule still reads true then; otherwise it goes back to the holders. It is capped at `bounty_cap`. Checked by `spikes_that_do_not_last_pay_no_bounty`, `a_firm_rule_that_vanishes_pays_nobody`, `bounty_cap_holds` and `reopen_returns_a_held_bounty`.
11. **Reopen only after quiet.** A pool reopens only once every rule has read false for `reopen_ledgers`, and a rule that fires again restarts the count. Checked by `reopen_needs_quiet_period` and `rule_that_flips_back_restarts_quiet_period`.
12. **Caps hold.** No adapter holds more than its limit, the tier's `max_share_bps` of the vault, or its own `room`. Checked by `deposits_are_spread_evenly_up_to_limits`, `share_of_value_cap_leaves_the_rest_idle` and `an_adapters_own_room_is_respected`.

**Storage**

13. **Nothing a holder owns can expire.** Depositor balances, adapter state and receipts are persistent and extended on every write; an archived balance comes back intact. Checked by `ttl_archive_restore`.

## Threat model (STRIDE)

| Threat | Where | What stops it | What is left |
|---|---|---|---|
| **Spoofing:** someone calls an adapter as if they were the vault | adapter `deposit`, `exit` | owner auth (invariant 6) | none known |
| **Spoofing:** a look-alike token or pool | vault constructor, screen | underlying and pools are fixed at deploy; the Blend screen pins the pool's code (`code_allow`) and checks the oracle's max age | a vault deployed with the wrong addresses; checked by whoever deploys it |
| **Tampering:** a poisoned oracle price | Blend `price` rule | rate-limited reference; a jump past `price_firm_bps` exits on the first read; the screen refuses oracles with no max age | a poisoned round that a pool's oracle accepts and an attacker uses before anyone reads (the YieldBlox window was about 9.5 minutes) |
| **Tampering:** a protocol upgrades its code or swaps its oracle | every adapter | each adapter stores the protocol's Wasm hash (the Blend adapter also its oracle's) and exits on the first read of a change | an upgrade and drain inside one transaction |
| **Tampering:** liquidity parked for one reading to fake or hide a drain | Blend, Aquarius, Soroswap `drain` | stored readings move at most a step per interval | none known |
| **Repudiation:** an exit nobody can explain | vault | every exit writes a receipt (rule, readings, ledger, share, tokens) and an `exit` event | none |
| **Information disclosure** | all | everything is public on chain by design; no secrets are stored | the wallet keeps its users' identities off chain |
| **Denial of service:** a protocol that reverts on read or exit | `poke`, `withdraw` | an unreadable protocol is a full signal; one stuck exit never blocks the rest of a `poke`; `withdraw_now` (invariant 5) | money in a paused protocol stays there until it reopens |
| **Denial of service:** keepers stop | keeper | anyone can poke and earn the bounty; two keepers on separate hosts from stage 3 of the mainnet plan | a gap with no reads during an attack |
| **Denial of service:** state expires | storage | TTL extended on every write; Protocol 23 restores archived entries automatically (invariant 13) | none known |
| **Elevation of privilege:** bounty farming by switching a signal on and off | vault | hold rule and held bounty (invariants 9 and 10) | a forced exit costs the holders the yield of the idle time until reopen |
| **Elevation of privilege:** an admin of the protocol below | protocol | admin and manager changes are signals (Upshift, DeFindex); the screen warns on code that can claw back (BLNT V3) | an admin acting inside one transaction |

## Out of scope for the contracts

The protocols' own bugs, the wallet's front end and key handling, and KYC, which stays with the integrating wallet.
