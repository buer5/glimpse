import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/global.css";
import { PanelApp } from "./PanelApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <PanelApp />
  </StrictMode>
);
