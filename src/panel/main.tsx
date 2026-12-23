import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/global.css";
import "../styles/app.css";
import "../styles/panel.css";
import { installContextMenu } from "../shared/contextMenu";
import { openLinksInBrowser } from "../shared/links";
import { PanelApp } from "./PanelApp";

openLinksInBrowser();
installContextMenu();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <PanelApp />
  </StrictMode>
);
