/** Kennzeichen eines Weckers im Erinnerungstext (wie `ALARM_MARK` im Rust-Kern). */
export const ALARM_MARK = "⏰ ";

/** Wecker oder Erinnerung? Liefert den Text ohne Kennzeichen. */
export function splitAlarm(text: string): { alarm: boolean; text: string } {
  return text.startsWith(ALARM_MARK) ? { alarm: true, text: text.slice(ALARM_MARK.length) } : { alarm: false, text };
}

/** So oft klingelt ein Wecker (ms Abstand) und höchstens so lange, falls niemand ihn ausschaltet. */
export const ALARM_REPEAT_MS = 4000;
export const ALARM_MAX_MS = 10 * 60_000;
