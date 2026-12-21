# Integrating Postern

Three ways a wallet or treasury app can put its users' deposits behind Postern. All three run on Stellar testnet today with the contracts in `deployments/testnet.json`. Postern is unaudited: nothing here is meant for real funds yet.

## 1. Embed the vault (one iframe)

```html
<iframe src="https://trypostern.vercel.app/widget.html?vault=VAULT_ID&bare=1"
        width="420" height="640" style="border:0"></iframe>
```

- `vault` picks the Postern vault (defaults to the testnet demo vault).
- `bare=1` drops the widget's own frame when your page draws one.
- The widget connects Freighter on testnet, or makes a throwaway test key in the browser tab, and shows deposit, withdraw, the split by pool and every exit receipt.

The page `embed.html` shows the widget inside a phone frame and copies this snippet.

## 2. Call the vault from your own app

The vault is a Soroban contract (`contracts/vault`). The calls a wallet needs:

| Call | Auth | What it does |
|---|---|---|
| `deposit(from, amount) -> shares` | `from` | Takes `amount` of the underlying. It goes to open adapters that pass their entry screen and fire no rule when read in this call; the rest waits in the vault. |
| `deposit_light(from, amount) -> shares` | `from` | For calls from inside another protocol's transaction (the DeFindex strategy uses it), where reading every rule again would pass Soroban's budget: money goes only to adapters a poke found quiet within `max_gap_ledgers`, and otherwise waits in the vault. |
| `deploy_idle() -> amount` | none | Reads every adapter's rules now and puts waiting money to work. |
| `withdraw(owner, shares) -> amount` | `owner` | Burns shares and pays their value in the underlying. |
| `withdraw_now(owner, shares) -> amount` | `owner` | Only while an adapter cannot be read (`withdraw` stops then): pays the owner's share of the idle cash and of every readable position, and leaves their share of the unreadable one with the other holders. |
| `pending_bounties()` | none | Exit bounties held until the danger has lasted. |
| `unreadable() -> count` | none | How many adapters cannot be read right now. A wallet can show `withdraw_now` when this is above 0. |
| `claim(user) -> amounts` | `user` | Pays out exit tokens other than the underlying (for example the XLM side of an Aquarius exit), listed by `basket()`. |
| `value_of(user)`, `shares(user)`, `owed(user, token)` | none | What a user holds and is owed. `value_of` is after the fee on yield not yet charged, so it is what a full withdrawal pays now. |
| `adapters()`, `receipt_count()`, `receipt(id)` | none | Where the money is, what each adapter reads now, and every exit receipt. |
| `poke(caller) -> exits` | `caller` | Anyone can call it. It reads every adapter, advances the hold counters and exits on confirmed rules; the caller earns the capped bounty, held for another `hold_ledgers` and paid only if the rule still reads true then. |
| `poke_for(caller, pay_to) -> exits` | `caller` | `poke` for a contract acting for someone else: the bounty is held for, and paid to, `pay_to`. The DeFindex strategy's `harvest` uses it, so the harvester who made the exit is paid directly. |

Events, with topics `("postern", name)`: `deposit` (from, amount, shares), `withdraw` (owner, amount, shares), `exit` (adapter, receipt, severity, position out, bounty), `bounty` (receipt, caller, paid: whether the held bounty went to the caller or back to the depositors), `reopen` (adapter, ledger). A wallet can watch `exit` to tell its users their money left a pool and why.

Who calls `poke`: anyone. A wallet can run it on a timer from any funded account; it earns the bounty when an exit fires. `demo/testnet/src/keeper.ts` (`npm run keeper`) is such a keeper for testnet: it pokes while a rule fires and at least every half `max_gap_ledgers` when quiet (so DeFindex deposits have a recent reading), calls `deploy_idle` when waiting money can go out, reopens a pool once it has been quiet long enough and calls `update` hourly.

## 3. Hold Postern inside a DeFindex vault

A wallet that only wants to guard the DeFindex vaults its users are already in does not need this: a Postern vault whose DeFindex adapter holds shares of that vault guards the money where it is ([how a wallet adopts it](../README.md#how-a-wallet-adopts-it)). This section is for a wallet that wants DeFindex itself to allocate to a guarded position.

`contracts/defindex-strategy` implements DeFindex's strategy interface on top of a Postern vault, so a wallet built on DeFindex can create a DeFindex vault with Postern as one of its strategies. DeFindex fixes a vault's strategies when the vault is created (its mainnet vault code has no call to add one), so an existing DeFindex vault cannot add it. `npm run create-vault` (in `demo/testnet`) is the one command a wallet runs for this: it deploys a Postern strategy on a Postern vault and creates a new DeFindex vault holding it, through DeFindex's own testnet factory, for the Postern vault's asset. `npm run defindex` does the same and then deposits, invests through the strategy, harvests and withdraws everything. A harvest call settles exits; the bounty for an exit it makes is held for that harvester and paid to them directly. Deposits through DeFindex go out on the keeper's last recent reading of the rules (`deposit_light`), so keep a keeper poking the Postern vault. In `make testnet`, a harvest call on the strategy (open to anyone; a demo key makes it) is the call that exits the Blend pool while DeFindex money sits in it.

## Deploying your own vault

The constructor takes the underlying asset, a fixed tier (hold ledgers, staged exit share, bounty and its cap, fee, and `max_share_bps`, the largest share of the vault one adapter may hold), the adapters with a position limit each, a maintainer for the fee, and an optional depositor allowlist for treasury instances. Each adapter is deployed first with the vault as its owner. `demo/testnet/src/live.ts` deploys a full set on testnet: three Blend pools, three adapters and a vault.

## Limits to tell your users

- Exits can only take what the protocol lets out: a Blend pool above 100% utilization, an Upshift vault's queued part, or a paused vault cannot pay out at once. Postern exits as early as its rules allow; it cannot force a withdrawal the protocol refuses.
- New deposits are spread evenly across open adapters, each up to its limit, `max_share_bps` of the vault and its own `room` (a Blend adapter keeps each position under a share of the pool's free liquidity). Money no adapter has room for waits idle.
- Firm signals (a code change, a pause, an admin change and the like) exit on the first `poke`; other signals wait out `hold_ledgers`.
- An exit needs someone to call `poke`. The bounty pays for that, but nothing on chain calls it by itself.
- `reopen` puts idle money back into the pool it reopens; money meant for other pools waits for `deploy_idle` or a fresh poke.
- The README's "What is mocked or unfinished" section lists everything else.
