// Das sichtbare Gespräch: reine Funktionen, damit sie ohne Fenster testbar sind.

export interface ChatMessage {
  id: number;
  role: "user" | "assistant";
  text: string;
  /** Antwortrunde, zu der ein Assistententext gehört. */
  turn?: number;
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
