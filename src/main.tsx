import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { useStore } from "./store";
import "./tailwind.css";
import "./styles.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);

// Startbild (steht in index.html): kurz zeigen, dann mit einer Farbwelle ausblenden,
// sobald James bereit ist. Danach gleiten Leiste, Kopf und Inhalt gestaffelt herein.
const SHOW_AT_LEAST_MS = 240;
const SHOW_AT_MOST_MS = 6000;
const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
let finished = false;
let readyTimer: number | undefined;
let unsubscribe: (() => void) | undefined;

function finishSplash() {
  if (finished) return;
  finished = true;
  window.clearTimeout(readyTimer);
  window.clearTimeout(fallbackTimer);
  unsubscribe?.();
  const root = document.documentElement;
  const splash = document.getElementById("splash");
  root.classList.remove("booting");
  if (reducedMotion) {
    splash?.remove();
    return;
  }
  root.classList.add("entering");
  splash?.classList.add("out");
  window.setTimeout(() => splash?.remove(), 350);
  window.setTimeout(() => root.classList.remove("entering"), 560);
}

const fallbackTimer = window.setTimeout(finishSplash, SHOW_AT_MOST_MS);
const whenReady = () => {
  const delay = reducedMotion ? 0 : SHOW_AT_LEAST_MS - performance.now();
  if (delay <= 0) finishSplash();
  else if (readyTimer === undefined) readyTimer = window.setTimeout(finishSplash, delay);
};
const initialState = useStore.getState();
if (initialState.ready || initialState.error) whenReady();
else {
  unsubscribe = useStore.subscribe(state => {
    if (state.ready || state.error) whenReady();
  });
}
