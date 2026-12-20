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
| `deposit(from, amount) -> shares` | `from` | Takes `amount` of the underlying. It goes to open adapters that pass their entry screen and fire no rule; the rest waits in the vault. |
| `withdraw(owner, shares) -> amount` | `owner` | Burns shares and pays their value in the underlying. |
| `withdraw_now(owner, shares) -> amount` | `owner` | Only while an adapter cannot be read (`withdraw` stops then): pays the owner's share of the idle cash and of every readable position, and leaves their share of the unreadable one with the other holders. |
| `pending_bounties()` | none | Exit bounties held until the danger has lasted. |
| `unreadable() -> count` | none | How many adapters cannot be read right now. A wallet can show `withdraw_now` when this is above 0. |
| `claim(user) -> amounts` | `user` | Pays out exit tokens other than the underlying (for example the XLM side of an Aquarius exit), listed by `basket()`. |
| `value_of(user)`, `shares(user)`, `owed(user, token)` | none | What a user holds and is owed. |
| `adapters()`, `receipt_count()`, `receipt(id)` | none | Where the money is, what each adapter reads now, and every exit receipt. |
| `poke(caller) -> exits` | `caller` | Anyone can call it. It reads every adapter, advances the hold counters and exits on confirmed rules; the caller earns the capped bounty, held for another `hold_ledgers` and paid only if the rule still reads true then. |

Events, with topics `("postern", name)`: `deposit` (from, amount, shares), `withdraw` (owner, amount, shares), `exit` (adapter, receipt, severity, position out, bounty), `reopen` (adapter, ledger). A wallet can watch `exit` to tell its users their money left a pool and why.

Who calls `poke`: anyone. A wallet can run it on a timer from any funded account; it earns the bounty when an exit fires. `demo/testnet/src/keeper.ts` (`npm run keeper`) is such a keeper for testnet: it pokes while a rule fires, reopens a pool once it has been quiet long enough and calls `update` hourly.

## 3. Hold Postern inside a DeFindex vault

`contracts/defindex-strategy` implements DeFindex's strategy interface on top of a Postern vault, so a wallet already built on DeFindex can add Postern as one of its vault's strategies. `npm run defindex` (in `demo/testnet`) creates a DeFindex vault through DeFindex's own testnet factory, invests through the strategy, harvests and withdraws everything. In `make testnet`, a harvest call on the strategy (open to anyone; a demo key makes it) is the call that exits the Blend pool while DeFindex money sits in it.

## Deploying your own vault

The constructor takes the underlying asset, a fixed tier (hold ledgers, staged exit share, bounty and its cap, fee, and `max_share_bps`, the largest share of the vault one adapter may hold), the adapters with a position limit each, a maintainer for the fee, and an optional depositor allowlist for treasury instances. Each adapter is deployed first with the vault as its owner. `demo/testnet/src/live.ts` deploys a full set on testnet: three Blend pools, three adapters and a vault.

## Limits to tell your users

- Exits can only take what the protocol lets out: a Blend pool above 100% utilization, an Upshift vault's queued part, or a paused vault cannot pay out at once. Postern exits as early as its rules allow; it cannot force a withdrawal the protocol refuses.
- New deposits are spread evenly across open adapters, each up to its limit, `max_share_bps` of the vault and its own `room` (a Blend adapter keeps each position under a share of the pool's free liquidity). Money no adapter has room for waits idle.
- Firm signals (a code change, a pause, an admin change and the like) exit on the first `poke`; other signals wait out `hold_ledgers`.
- An exit needs someone to call `poke`. The bounty pays for that, but nothing on chain calls it by itself.
- The README's "What is mocked or unfinished" section lists everything else.
