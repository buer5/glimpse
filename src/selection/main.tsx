import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/global.css";
import { SelectionApp } from "./SelectionApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <SelectionApp />
  </StrictMode>,
);
