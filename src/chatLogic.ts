// Das sichtbare Gespräch: reine Funktionen, damit sie ohne Fenster testbar sind.

import type { AttachmentSummary } from "./attachmentLogic";

export interface ChatMessage {
  id: number;
  role: "user" | "assistant";
  text: string;
  /** Antwortrunde, zu der ein Assistententext gehört. */
  turn?: number;
  ticket?: { query: string; cinema: boolean };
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

/** Beim Durchgehen früherer Fragen bleibt der aktuelle Entwurf erhalten. */
export function movePromptHistory(
  sent: readonly string[], cursor: { position: number; draft: string }, currentText: string, direction: -1 | 1,
): { position: number; draft: string; text: string } | null {
  const position = cursor.position + direction;
  if (position < -1 || position >= sent.length) return null;
  const draft = cursor.position === -1 ? currentText : cursor.draft;
  return { position, draft, text: position === -1 ? draft : sent[position] };
}

/** Zahl mit deutschem Dezimalkomma; „2.500“ ist zweitausendfünfhundert. */
const CALC_NUMBER = String.raw`\d{1,3}(?:\.\d{3})+(?:,\d+)?|\d+(?:[.,]\d+)?`;
const CALC_TERM = String.raw`\(*\s*-?\s*(?:${CALC_NUMBER})(?:\s*\))*`;
const CALC = new RegExp(String.raw`${CALC_TERM}(?:\s*[-+*/x×:^]\s*${CALC_TERM})+`);
const CALC_TOKEN = new RegExp(String.raw`${CALC_NUMBER}|[-+*/x×:^()]`, "g");
const CALC_OP: Record<string, string> = { x: "*", "×": "*", ":": "/" };

const calcNumber = (token: string) =>
  Number(token.includes(",") || /^\d{1,3}(?:\.\d{3})+$/.test(token) ? token.replace(/\./g, "").replace(",", ".") : token);

/**
 * Eine einfache Rechnung wie „12,5 * 4 + 3“ für die Demo; sonst null.
 * Punkt vor Strich, Klammern, Potenz mit ^ und Minus vor Zahlen. Uhrzeiten wie 9:30 sind keine Division.
 */
export function simpleCalc(text: string): { expr: string; result: string } | null {
  const match = CALC.exec(text.replace(/\b\d{1,2}:\d{2}\b/g, " "));
  if (!match) return null;
  const tokens = match[0].match(CALC_TOKEN) ?? [];
  // Eine Klammer aus dem umgebenden Satz gehört nicht zur Rechnung.
  const count = (t: string) => tokens.filter(x => x === t).length;
  while (tokens[0] === "(" && count("(") > count(")")) tokens.shift();
  while (tokens[tokens.length - 1] === ")" && count(")") > count("(")) tokens.pop();
  let pos = 0;
  const unary: boolean[] = [];
  const isOperator = (t: string | undefined) => t !== undefined && "+-*/x×:^".includes(t);
  const sum = (): number => {
    let value = product();
    while (tokens[pos] === "+" || tokens[pos] === "-") value = tokens[pos++] === "+" ? value + product() : value - product();
    return value;
  };
  const product = (): number => {
    let value = sign();
    while (tokens[pos] !== undefined && "*/x×:".includes(tokens[pos])) {
      const op = tokens[pos++];
      value = op === "/" || op === ":" ? value / sign() : value * sign();
    }
    return value;
  };
  const sign = (): number => {
    if (tokens[pos] !== "-") return power();
    unary[pos++] = true;
    return -sign();
  };
  const power = (): number => {
    const base = atom();
    if (tokens[pos] !== "^") return base;
    pos++;
    return base ** sign();
  };
  const atom = (): number => {
    const token = tokens[pos++];
    if (token === "(") {
      const value = sum();
      if (tokens[pos++] !== ")") throw new Error("Klammer fehlt");
      return value;
    }
    if (token === undefined || isOperator(token) || token === ")") throw new Error("Zahl fehlt");
    return calcNumber(token);
  };
  let value: number;
  try {
    value = sum();
  } catch {
    return null;
  }
  if (pos !== tokens.length || !Number.isFinite(value) || !tokens.some((t, i) => isOperator(t) && !unary[i])) return null;
  let expr = "";
  tokens.forEach((token, i) => {
    const tight = i === 0 || token === ")" || tokens[i - 1] === "(" || unary[i - 1];
    expr += (tight ? "" : " ") + (CALC_OP[token] ?? token);
  });
  const result = (Math.round(value * 1e6) / 1e6).toLocaleString("de-DE", { maximumFractionDigits: 6, useGrouping: false });
  return { expr, result };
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
