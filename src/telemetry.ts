// Anonyme Nutzungsstatistik: Die Oberfläche meldet nur, welche Funktion benutzt wurde (z. B. „open:models“).
// Der Rust-Kern zählt nur mit Zustimmung und lässt nur feste Bereiche und einfache Namen zu.

import { getBackend } from "./backend";
import { useStore } from "./store";
import { validEvent } from "./telemetryEvents";

export { TELEMETRY_FACTS, TELEMETRY_NEVER, validEvent } from "./telemetryEvents";

/** Zählt eine benutzte Funktion. Ohne Zustimmung passiert nichts. */
export function track(event: string): void {
  if (!validEvent(event) || useStore.getState().settings.telemetry !== "on") return;
  void getBackend().then(b => b.telemetryTrack(event)).catch(() => {});
}
