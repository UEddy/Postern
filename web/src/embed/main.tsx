import { StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";
import dep from "../../../deployments/testnet.json";
import "../styles/base.css";
import "./embed.css";
import { ThemeToggle } from "../ui/Theme.tsx";
import { Wordmark } from "../ui/Mark.tsx";
import { DRILL } from "../lib/drill.ts";

const vault = (dep as any).contracts.vault as string;
const snippet = `<iframe src="https://YOUR-HOST/widget.html?vault=${vault}" width="420" height="640" style="border:0"></iframe>`;

function Embed() {
  const [copied, setCopied] = useState(false);
  return (
    <div className="embed">
      <header className="bar">
        <Wordmark />
        <span className="bar-r">
          {DRILL && (
            <a className="textlink" href="./drill.html">
              Run the drill
            </a>
          )}
          <a className="textlink" href="./pools.html">
            See every pool
          </a>
          <ThemeToggle />
        </span>
      </header>
      <section className="stage">
        <div className="copy">
          <h1 className="display">
            One iframe.
            <br />
            <span>A way out.</span>
          </h1>
          <p>Embed the vault in your app, on testnet today.</p>
          <button
            className="textlink"
            onClick={() => {
              navigator.clipboard?.writeText(snippet);
              setCopied(true);
              setTimeout(() => setCopied(false), 1600);
            }}
          >
            {copied ? "Copied" : "Copy the embed code"}
          </button>
        </div>
        <div className="phone">
          <iframe
            src={`./widget.html?vault=${vault}&bare=1`}
            title="Postern vault"
          />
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
