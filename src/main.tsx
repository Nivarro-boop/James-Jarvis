import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { useStore } from "./store";
import "./styles.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);

// Startbild (steht in index.html): kurz zeigen, dann mit einer Farbwelle ausblenden,
// sobald James bereit ist. Danach gleiten Leiste, Kopf und Inhalt gestaffelt herein.
const SHOW_AT_LEAST_MS = 1100;
const SHOW_AT_MOST_MS = 6000;
let finished = false;
function finishSplash() {
  if (finished) return;
  finished = true;
  const root = document.documentElement;
  const splash = document.getElementById("splash");
  root.classList.remove("booting");
  root.classList.add("entering");
  splash?.classList.add("out");
  window.setTimeout(() => splash?.remove(), 900);
  window.setTimeout(() => root.classList.remove("entering"), 1900);
}
const whenReady = () => window.setTimeout(finishSplash, Math.max(0, SHOW_AT_LEAST_MS - performance.now()));
if (useStore.getState().ready) whenReady();
else {
  const unsubscribe = useStore.subscribe(state => {
    if (state.ready || state.error) { unsubscribe(); whenReady(); }
  });
}
window.setTimeout(finishSplash, SHOW_AT_MOST_MS);
