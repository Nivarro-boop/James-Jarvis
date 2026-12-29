export type EnduranceLimits = { minutes: number; tokens: number };
export type EnduranceProgress = {
  limits: EnduranceLimits; provider: string; phase: string;
  rounds: number; tools: number; tokens_used: number; elapsed: number;
  plan: string; draft: string; summary?: string;
};

/** Obergrenze, kein Ziel: James hört auf, sobald das Ergebnis steht und geprüft ist. */
export const DEFAULT_ENDURANCE: EnduranceLimits = { minutes: 60, tokens: 500_000 };
export const DURATIONS = [5, 15, 30, 60, 120, 240];
export const TOKEN_BUDGETS = [50_000, 100_000, 250_000, 500_000, 1_000_000, 2_000_000];

export function enduranceArgument(text: string): string | null {
  const match = /^\/ausdauer(?:\s+([\s\S]*))?$/i.exec(text.trim());
  return match ? match[1]?.trim() ?? "" : null;
}

// Nur eine ausdrückliche Anrede am Satzanfang wählt den Modus für genau diese Aufnahme.
export function spokenEndurance(text: string): string | null {
  const task = /^im ausdauer[ -]?modus\s*[,.:–-]?\s+(.+)$/i.exec(text.trim())?.[1].trim();
  return task && /[\p{L}\p{N}]/u.test(task) ? task : null;
}

export function durationLabel(minutes: number) {
  return minutes % 60 === 0 ? `${minutes / 60} Std.` : `${minutes} Min.`;
}

export function elapsedLabel(seconds: number) {
  const whole = Math.max(0, Math.floor(seconds));
  const pad = (n: number) => String(n).padStart(2, "0");
  const hours = Math.floor(whole / 3600);
  return `${hours ? hours + ":" : ""}${pad(Math.floor(whole / 60) % 60)}:${pad(whole % 60)}`;
}

export const tokenLabel = (n: number) => n.toLocaleString("de-DE");
