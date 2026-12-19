import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/base.css";
import "./page.css";
import { PullMap } from "./PullMap.tsx";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <PullMap />
  </StrictMode>,
);
