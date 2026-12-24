import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/global.css";
import "../styles/app.css";
import "../styles/float.css";
import { SelectionApp } from "./SelectionApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <SelectionApp />
  </StrictMode>,
);
