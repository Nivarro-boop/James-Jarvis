/** Invalidates asynchronous microphone work as soon as a recording is stopped. */
export class CaptureEpoch {
  private value = 0;
  start(): number { return ++this.value; }
  cancel(): void { this.value++; }
  isCurrent(value: number): boolean { return value === this.value; }
}

const WAKE_WINDOW_MS = 12_000;

/** Accept a command after the wake word, or during the short follow-up window. */
export function interpretWake(text: string, armedUntil: number, now: number): { command: string; armedUntil: number } {
  const cleaned = text.trim();
  const match = /\b(?:hey\s+)?jarvis\b[\s,.:!?-]*/i.exec(cleaned);
  if (match) {
    const command = cleaned.slice(match.index + match[0].length).trim();
    return { command, armedUntil: command ? 0 : now + WAKE_WINDOW_MS };
  }
  if (now < armedUntil && cleaned) return { command: cleaned, armedUntil: 0 };
  return { command: "", armedUntil: now < armedUntil ? armedUntil : 0 };
}

/** Loudest level (RMS, 0 to 1) below which a wake-word recording counts as silence. */
export const SILENCE_RMS = 0.01;

/**
 * A silent wake-word recording stays on the device and is not transcribed.
 * Without a working level meter the decision is impossible, so the recording
 * is sent as before.
 */
export function isSilent(peak: number, meterWorks: boolean): boolean {
  return meterWorks && peak < SILENCE_RMS;
}

export type VoicePhase = "idle" | "opening" | "recording" | "transcribing";

/** The state that the orb and the status line show. */
export function displayState(state: string, voice: VoicePhase, speaking: boolean): string {
  if (state === "thinking") return "thinking";
  if (voice === "recording") return "hearing";
  if (voice === "transcribing") return "transcribing";
  if (voice === "opening") return "listening";
  if (speaking) return "speaking";
  return state;
}
