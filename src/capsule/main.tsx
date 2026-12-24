import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/global.css";
import "../styles/app.css";
import "../styles/float.css";
import { CapsuleApp } from "./CapsuleApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <CapsuleApp />
  </StrictMode>
);
