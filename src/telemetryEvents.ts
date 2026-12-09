// Was die Nutzungsstatistik zählen darf, ohne App-Abhängigkeiten (auch in Tests nutzbar).

/** Bereiche, die die Oberfläche melden darf; gleiche Liste wie `UI_AREAS` im Rust-Kern. */
const EVENT = /^(open|learn|voice|feature):[a-z0-9_]{1,40}$/;

export function validEvent(event: string): boolean {
  return EVENT.test(event);
}

/** Was gezählt wird, in Worten für Zustimmung und Einstellungen. */
export const TELEMETRY_FACTS = [
  "Wie oft James startet und antwortet",
  "Welche Funktionen und Werkzeuge du nutzt (nur ihr Name, z. B. „Wetter“)",
  "Welche Art KI und Stimme eingestellt ist (z. B. „auf diesem PC“)",
  "Wie viele Fehler auftreten, ohne Fehlertext",
  "App-Version und Betriebssystem",
] as const;

export const TELEMETRY_NEVER = "Nie dabei: Gesprächsinhalte, Dateien, Namen, Orte, Schlüssel oder Anmeldungen.";
