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
console.log(`ledger ${snap.ledger}: ${snap.blend.length} Blend-family pools (${pass} pass), ${snap.aquarius.length} Aquarius pools; errors ${snap.blendErrors.length + snap.aquaErrors.length}`);
