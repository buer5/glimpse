import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/global.css";
import "../styles/app.css";
import { installContextMenu } from "../shared/contextMenu";
import { openLinksInBrowser } from "../shared/links";
import { WorkspaceApp } from "./WorkspaceApp";

openLinksInBrowser();
installContextMenu();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <WorkspaceApp />
  </StrictMode>
);
