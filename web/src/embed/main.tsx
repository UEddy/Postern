import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import dep from "../../../deployments/testnet.json";
import "../styles/base.css";
import "../index/page.css";
import "./embed.css";
import { Mark } from "../ui/Mark.tsx";

const vault = (dep as any).contracts.vault as string;
const src = `./widget.html?vault=${vault}&bare=1`;
const snippet = `<iframe
  src="https://YOUR-HOST/widget.html?vault=${vault}"
  title="Ripcord vault"
  width="472" height="900"
  style="border:0"></iframe>`;

function Embed() {
  return (
    <div className="page">
      <header className="topbar">
        <a className="brand" href="./index.html">
          <Mark size={30} />
          <span className="wordmark">Ripcord</span>
        </a>
        <nav>
          <a href="./index.html">Pull map</a>
          <a href="./embed.html" aria-current="page">
            Widget
          </a>
        </nav>
        <div className="netpill mono">Testnet</div>
      </header>

      <section className="embed">
        <div className="embed-copy">
          <p className="eyebrow">For wallets and treasuries</p>
          <h1 className="display">
            One iframe.
            <br />
            <span className="red">A way out</span> for every deposit.
          </h1>
          <div className="bsa">
            <div>
              <span className="mono">Before</span>
              <p>A user earns yield in a lending pool. The pool goes on ice overnight. The people who got out were the ones awake and watching.</p>
            </div>
            <div>
              <span className="mono red">The shift</span>
              <p>The wallet routes the deposit through a Ripcord vault. Its rules are fixed at deploy and read the protocols' own contracts.</p>
            </div>
            <div>
              <span className="mono">After</span>
              <p>When a danger sign holds, anyone can pull the cord. The exit lands on chain with a receipt the user can export.</p>
            </div>
          </div>
          <p className="eyebrow" style={{ marginTop: 32 }}>
            Embed it
          </p>
          <pre className="code mono">{snippet}</pre>
          <p className="muted small">
            The vault on the right is live on Stellar testnet. Connect Freighter set to Testnet, or press "Try with a
            burner key" and then "Get 1,000 test dUSDC". Ripcord is non-custodial infrastructure: the wallet that embeds
            it owns its users, its KYC and its disclosures.
          </p>
        </div>
        <div className="device">
          <div className="device-bar">
            <span className="mono">Earn</span>
            <span className="mono muted">your wallet</span>
          </div>
          <iframe src={src} title="Ripcord vault" />
        </div>
      </section>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Embed />
  </StrictMode>,
);
