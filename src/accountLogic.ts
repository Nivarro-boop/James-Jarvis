/** Reine Hilfen für den Konto-Bereich (ohne React, damit testbar). */

/** Was im Konto liegt, in der Reihenfolge der Anzeige: [Art, Einzahl, Mehrzahl]. */
const KINDS: [string, string, string][] = [
  ["conversation", "Gespräch", "Gespräche"],
  ["memory", "Erinnerung", "Erinnerungen"],
  ["note", "Notiz", "Notizen"],
  ["task", "Aufgabe", "Aufgaben"],
  ["skill", "Fähigkeit", "Fähigkeiten"],
];

/** „12 Gespräche · 1 Erinnerung“; leere Arten fehlen. */
export function storedSummary(stored: Record<string, number> | null | undefined): string {
  const parts = KINDS.flatMap(([kind, one, many]) => {
    const count = Math.max(0, Math.floor(Number(stored?.[kind]) || 0));
    return count ? [`${count.toLocaleString("de-AT")} ${count === 1 ? one : many}`] : [];
  });
  return parts.length ? parts.join(" · ") : "Noch nichts gespeichert";
}

/** Zeitpunkt des letzten Abgleichs (Sekunden seit 1970) als kurzer Text. */
export function lastSyncText(seconds: number, nowMs = Date.now()): string {
  if (!seconds || seconds <= 0) return "Noch nie abgeglichen";
  const ago = Math.max(0, Math.round(nowMs / 1000 - seconds));
  if (ago < 60) return "Gerade eben abgeglichen";
  if (ago < 3600) return `Vor ${Math.floor(ago / 60)} Min. abgeglichen`;
  if (ago < 86_400) return `Vor ${Math.floor(ago / 3600)} Std. abgeglichen`;
  const date = new Date(seconds * 1000);
  return `Zuletzt am ${date.toLocaleDateString("de-AT", { day: "2-digit", month: "2-digit", year: "numeric" })} abgeglichen`;
}

/** Hinweis zum Passwort vor dem Senden; leer = in Ordnung. Supabase verlangt mindestens 6 Zeichen, James 8. */
export function passwordProblem(password: string, repeat?: string): string {
  if (password.length < 8) return "Bitte ein Passwort mit mindestens 8 Zeichen wählen.";
  if (password.length > 72) return "Das Passwort darf höchstens 72 Zeichen haben.";
  if (repeat !== undefined && repeat !== password) return "Die beiden Passwörter stimmen nicht überein.";
  return "";
}

export function emailProblem(email: string): string {
  return /^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email.trim()) ? "" : "Bitte eine gültige E-Mail-Adresse eingeben.";
}

/** Anzeige der Projekt-Adresse ohne https://. */
export function projectHost(url: string): string {
  return url.replace(/^https:\/\//, "").replace(/\/$/, "");
}
