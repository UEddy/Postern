import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/base.css";
import "./widget.css";
import { Widget } from "./Widget.tsx";

// ?bare=1 drops the outer frame when a host page draws its own.
if (new URLSearchParams(location.search).get("bare") === "1") document.documentElement.classList.add("bare");

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Widget />
  </StrictMode>,
);
