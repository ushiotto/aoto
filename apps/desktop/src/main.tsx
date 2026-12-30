import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles.css";
import "./styles/index.css";

const root = document.querySelector("#root");
if (!root) throw new Error("index.html に #root がありません");

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
