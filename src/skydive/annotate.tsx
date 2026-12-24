import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./annotate.css";
import { AnnotateApp } from "./AnnotateApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <AnnotateApp />
  </StrictMode>
);
