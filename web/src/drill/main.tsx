import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/base.css";
import "./drill.css";
import { DrillPage } from "./Drill.tsx";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <DrillPage />
  </StrictMode>,
);
