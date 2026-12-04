// Das sichtbare Gespräch: reine Funktionen, damit sie ohne Fenster testbar sind.

import type { AttachmentSummary } from "./attachmentLogic";

export interface ChatMessage {
  id: number;
  role: "user" | "assistant";
  text: string;
  /** Antwortrunde, zu der ein Assistententext gehört. */
  turn?: number;
  attachments?: AttachmentSummary[];
}

/** So viele Zeilen des Gesprächs bleiben sichtbar. */
export const MAX_MESSAGES = 60;
let nextMessageId = 1;

export function appendMessage(messages: ChatMessage[], message: Omit<ChatMessage, "id">): ChatMessage[] {
  return [...messages, { ...message, id: nextMessageId++ }].slice(-MAX_MESSAGES);
}

/** Updates the answer of a turn while it streams, or starts it. */
export function assistantMessage(messages: ChatMessage[], turn: number, change: (old: string) => string): ChatMessage[] {
  const last = messages[messages.length - 1];
  if (last?.role === "assistant" && last.turn === turn) {
    return [...messages.slice(0, -1), { ...last, text: change(last.text) }];
  }
  return appendMessage(messages, { role: "assistant", text: change(""), turn });
}

/** Begrüßung im leeren Fenster, passend zur Tageszeit. */
export function greeting(hour: number, name?: string): string {
  const base = hour >= 5 && hour < 11 ? "Guten Morgen" : hour >= 11 && hour < 18 ? "Guten Tag" : hour >= 18 && hour < 23 ? "Guten Abend" : "Hallo";
  const who = (name ?? "").trim();
  return who ? `${base}, ${who}.` : `${base}.`;
}

/** Bisherige eigene Fragen, neueste zuerst und ohne direkte Wiederholungen. */
export function sentTexts(messages: ChatMessage[]): string[] {
  const texts: string[] = [];
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i];
    if (m.role === "user" && m.text !== texts[texts.length - 1]) texts.push(m.text);
  }
  return texts;
}

/** Eine einfache Rechnung wie „12 * 3,5“ für die Demo; sonst null. */
export function simpleCalc(text: string): { expr: string; result: string } | null {
  const m = /(-?\d+(?:[.,]\d+)?)\s*([+\-*/x×:])\s*(-?\d+(?:[.,]\d+)?)/.exec(text);
  if (!m) return null;
  const a = Number(m[1].replace(",", "."));
  const b = Number(m[3].replace(",", "."));
  const op = m[2] === "x" || m[2] === "×" ? "*" : m[2] === ":" ? "/" : m[2];
  const value = op === "+" ? a + b : op === "-" ? a - b : op === "*" ? a * b : a / b;
  if (!Number.isFinite(value)) return null;
  return { expr: `${m[1]} ${op} ${m[3]}`, result: String(Math.round(value * 1e6) / 1e6).replace(".", ",") };
}

/** Das sichtbare Gespräch als Klartext zum Kopieren. */
export function conversationText(messages: ChatMessage[]): string {
  return messages
    .filter((m) => m.text.trim())
    .map((m) => `${m.role === "user" ? "Du" : "James"}: ${m.text.trim()}`)
    .join("\n\n");
}

/** Zeilen eines gespeicherten Gesprächs als sichtbare Nachrichten. */
export function messagesFrom(lines: { role: string; text: string }[]): ChatMessage[] {
  let messages: ChatMessage[] = [];
  lines.forEach((line, index) => {
    messages = appendMessage(messages, line.role === "user"
      ? { role: "user", text: line.text }
      // Negative Runden kollidieren nicht mit den Runden neuer Antworten.
      : { role: "assistant", text: line.text, turn: -1 - index });
  });
  return messages;
}

/** Sehr lange Adressen können Daten aus dem Gespräch tragen; vor dem Öffnen nachfragen. */
export const LONG_LINK = 200;
export function linkWarning(href: string): string | null {
  if (href.length <= LONG_LINK) return null;
  let host = "unbekannt";
  try { host = new URL(href).host; } catch { /* Adresse wird vom Rust-Kern ohnehin geprüft */ }
  return `Dieser Link ist ungewöhnlich lang (${href.length} Zeichen) und kann Inhalte aus dem Gespräch an ${host} übertragen.

Trotzdem öffnen?`;
}
