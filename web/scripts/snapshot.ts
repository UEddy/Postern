// Reads mainnet and writes public/mainnet-snapshot.json, which the page shows
// first and then refreshes live. Read only: nothing is signed or sent.
import { writeFileSync } from "node:fs";
import { Chain } from "../src/lib/chain.ts";
import { scanMainnet } from "../src/lib/mainnet.ts";

const chain = new Chain("mainnet", process.env.MAINNET_RPC_URL);
const snap = await scanMainnet(chain, (m) => console.log(m));
const json = JSON.stringify(snap, (_k, v) => (typeof v === "bigint" ? v.toString() : v), 1);
writeFileSync(new URL("../public/mainnet-snapshot.json", import.meta.url), json + "\n");
const pass = snap.blend.filter((b) => b.screen.pass).length;
const n = (xs?: { screen: { pass: boolean } }[]) => `${xs?.filter((x) => x.screen.pass).length ?? 0} of ${xs?.length ?? 0} pass`;
console.log(
  `ledger ${snap.ledger}: Blend family ${n(snap.blend)}; Aquarius ${snap.aquarius.length} pools; ` +
    `Upshift ${n(snap.upshift)}; DeFindex ${n(snap.defindex)} (of ${snap.defindexCount} vaults); ` +
    `Soroswap ${n(snap.soroswap)} (of ${snap.soroswapCount} pairs); ` +
    `errors ${snap.blendErrors.length + snap.aquaErrors.length + (snap.otherErrors?.length ?? 0)}`,
);
for (const e of snap.otherErrors ?? []) console.log("  error", e.id, e.error.slice(0, 160));
