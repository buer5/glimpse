import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/global.css";
import { WorkspaceApp } from "./WorkspaceApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <WorkspaceApp />
  </StrictMode>
);
