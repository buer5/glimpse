import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/global.css";
import { SkydiveBarApp } from "./SkydiveBarApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <SkydiveBarApp />
  </StrictMode>,
);
