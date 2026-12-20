# A wallet on Postern: the Meru case

This page walks through what Postern would look like inside a real Stellar wallet, using Meru as the example. Meru has not agreed to use Postern and has not seen this page. Every Meru figure below comes from public sources or from Stellar mainnet at ledger 66,094,726 (20 Dec 2026).

## The wallet

Meru is a non-custodial USDC wallet for small businesses and remote workers in Latin America. Its users hold dollars and earn yield on them through Blend ([SDF case study](https://stellar.org/case-studies/meru-wallet-uses-blend-defi-protocol-for-yield)). On mainnet, the two DeFindex vaults named Meru and Meru Earn USDC hold $17.3M of USDC between them. Their strategies supply that USDC to Blend Fixed v2.1, Gami Labs earnUSDC, Sentora USDC and two Precept pools, and one strategy still sits in the YieldBlox pool, which is on ice.

Meru's users are not DeFi traders. They keep their savings or their business's cash in the app and expect it to be there. When a pool that holds that money goes wrong, nobody at 3 AM is going to pull it out by hand.

## What the wallet does to add Postern

1. **Create a guarded vault.** The wallet creates a new DeFindex vault through DeFindex's own factory, with Postern's strategy (`contracts/defindex-strategy`) in it, or calls a Postern vault directly ([docs/INTEGRATE.md](INTEGRATE.md)). DeFindex fixes a vault's strategies when the vault is created, so this is a new vault, not a change to the two Meru vaults.
2. **Run a keeper.** Any funded account can call `poke`. The wallet runs one on a timer, on every oracle round (5 minutes for Reflector). `demo/testnet/src/keeper.ts` does this job on testnet, from GitHub Actions on a 10-minute timer. Its cost is network fees, and it earns the capped bounty when an exit fires and the danger lasts. Anyone else can poke too, so the wallet's keeper is not the only line.
3. **Show three things in the app:** where the money sits, when Postern last read the pools, and a notice when money leaves a pool. The vault emits an `exit` event with the pool, the rule, the readings and the receipt number, and the receipt stays on chain.

Nothing changes for Meru's users' deposit and withdraw buttons. The money goes into the guarded vault instead of an unguarded one.

## What a user sees

**Deposit.** The user moves 2,000 USDC into savings, as today. Postern spreads it across the pools that pass its entry screen, each capped to what the pool could pay back at once. The app can show the split: "60% in Blend Fixed v2.1 · 40% in Gami earnUSDC".

**Every day.** The balance grows with the pools' yield. A line says when the pools were last read: "Checked 4 minutes ago." On testnet the widget shows this today, from each adapter's last reading on chain.

**The bad day.** Say a pool's oracle publishes a poisoned price, as YieldBlox's did on 22 Feb 2026. The next read exits that pool on the first sight of the price. The user gets a notice built from the receipt:

> Your savings left Blend Fixed v2.1 at 00:15 because its price feed showed one asset at 100 times its price. All of it is safe in your Postern vault. Receipt #12.

The replay of that day on its real timeline (`yieldblox_replayed_on_its_real_timeline`, a test in `contracts/adapter-blend`) shows what the notice means in money. A depositor with 250,000 USDC behind Postern, read once at any point between the first poisoned round (00:15:00 UTC) and one ledger before the borrow (00:24:22), gets back 249,974.99 USDC; the other 25 is the bounty for whoever read it. A depositor who supplied the same 250,000 straight to the pool gets nothing back right after the borrow, because Blend refuses a withdrawal once the pool is at its utilisation cap.

**After.** Once the pool has been quiet for the reopen period, anyone can reopen it, and the money goes back in. If the pool stays broken, it stays out and the money waits in the vault or goes to the other pools.

**Statements.** The user, or the business's accountant, can export every exit as a CSV from the receipts list.

## What it costs the user

- **Postern's fee:** a share of yield above the high water mark, set per vault (10% in the demo tier, at most 30%). No fee on principal, none up front, and none while the money sits idle after an exit.
- **The bounty:** at most 25 USDC per exit in the demo tier, paid only if the rule still reads true a hold period later. A one-ledger spike pays nobody.
- **The caps:** each pool takes only what it could pay back at once. Today one vault has room for about $464K in Fixed v2.1 and $224K in earnUSDC; Sentora USDC can take up to its $104.1M, all of it idle. So a wallet Meru's size would earn Sentora's rate on most of its money today, and Fixed v2.1's and earnUSDC's on the first $688K. Every $1M of new free USDC in Fixed v2.1 adds $250K of room.
- **False exits:** an exit with no real danger costs the yield of the time the money waits. The backtest on Fixed v2.1's last seven days of mainnet history found no exit at any size, up to the full 20% of free liquidity. If one did happen, a demo-tier reopen comes after 100 ledgers (about 8 minutes), which at a 10% yield on the full $464K in Fixed v2.1 is about $0.74 of lost yield.

## What it means for the wallet

- **Yield projected at 10%** (Gami's realized rate for earnUSDC on 19 Dec 2026): on Meru's $17.3M, its users earn about $1.73M a year, of which Postern's 10% fee is about $173,000. A wallet that keeps its own margin on yield keeps it.
- **What it avoids:** on YieldBlox's day, more than $10M left that pool in about seven transactions ([BlockSec](https://blocksec.com/blog/yieldblox-dao-incident-on-stellar-oracle-misconfiguration-enabled-a-10m-drain)). In the replay, a guarded depositor keeps 249,974.99 of 250,000 and an unguarded one gets none back right away. For a savings wallet, that is the difference between a notice and a crisis.
- **What it can show its users:** receipts on chain they can check, and a last-read time, instead of a promise.

## What is not done

- Meru has not agreed to anything. This page is the integration path Postern was built for.
- Postern is unaudited. It is not for real funds before an audit.
- No mainnet deployment yet. The watch-only one is `npm run watch-mainnet -- --send` in `demo/testnet`.
- The replay's pool size, USTRY's collateral factor and the ledger numbers are modelled; the prices, the rounds' times, the collateral and the borrow are from the public record. Details are in the README under [the YieldBlox replay](../README.md#the-yieldblox-replay).
- An attack inside one transaction is still out of reach: Postern limits how much one pool can lose beforehand.
