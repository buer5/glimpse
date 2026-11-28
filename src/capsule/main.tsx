import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/global.css";
import { CapsuleApp } from "./CapsuleApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <CapsuleApp />
  </StrictMode>
);
