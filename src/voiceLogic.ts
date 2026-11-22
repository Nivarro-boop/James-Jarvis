/** Invalidates asynchronous microphone work as soon as a recording is stopped. */
export class CaptureEpoch {
  private value = 0;
  start(): number { return ++this.value; }
  cancel(): void { this.value++; }
  isCurrent(value: number): boolean { return value === this.value; }
}

const WAKE_WINDOW_MS = 12_000;

// Die Spracherkennung schreibt den Namen je nach Aussprache unterschiedlich. Whisper hört „Hey James“
// auf Deutsch auch als „Hey Games“ oder „Hey Chames“; diese Formen zählen nur mit Anrede davor.
const GREETING = "(?:hey|hei|hi|hej|he|ey|hallo|okay|ok|o\\.k\\.)";
const NAME = "(?:james|jems|jäms|jeims|jaims|jaimes|jaymes|jamez|dschejms|dschäims|tschejms|tschäms)";
const HEARD = "(?:games|gaims|chames|schems|jamie|jim'?s)";
const WAKE = new RegExp(
  `(?<![\\p{L}\\p{N}])(?:(?:${GREETING}[\\s,!.]+)?${NAME}|${GREETING}[\\s,!.]+${HEARD})(?![\\p{L}\\p{N}])[\\s,.:!?-]*`, "iu");

/** Accept a command after the wake word, or during the short follow-up window. */
export function interpretWake(text: string, armedUntil: number, now: number, captureStart = now): { command: string; armedUntil: number } {
  // Whisper setzt gern Anführungszeichen oder Auslassungspunkte um kurze Sätze.
  const cleaned = text.trim().replace(/^[„"'»«…\s]+|[“"'»«\s]+$/gu, "");
  const match = WAKE.exec(cleaned);
  if (match) {
    const command = cleaned.slice(match.index + match[0].length).trim();
    return { command, armedUntil: command ? 0 : now + WAKE_WINDOW_MS };
  }
  if (captureStart < armedUntil && cleaned) return { command: cleaned, armedUntil: 0 };
  return { command: "", armedUntil: now < armedUntil ? armedUntil : 0 };
}

/** Tracks one utterance. Two consecutive speech frames reject short clicks.
 * A lower release threshold keeps soft syllables attached to the same phrase. */
export class SpeechActivity {
  private floor = 0.0035;
  private frames = 0;
  private consecutive = 0;
  private lastSpeech: number | null = null;
  private previousFrame: number | null = null;
  private meteredMs = 0;
  private peakRms = 0;

  observe(rms: number, time: number): void {
    // The UI normally samples every 80–100 ms. A stalled or suspended meter
    // cannot vouch for what happened during the gap.
    if (this.previousFrame !== null) this.meteredMs += Math.min(120, time - this.previousFrame);
    this.previousFrame = time;
    this.peakRms = Math.max(this.peakRms, rms);
    this.frames++;
    const threshold = this.lastSpeech === null
      ? Math.max(0.009, this.floor * 2.7)
      : Math.max(0.006, this.floor * 1.8);
    if (rms >= threshold) {
      this.consecutive++;
      if (this.consecutive >= 2 || this.lastSpeech !== null) this.lastSpeech = time;
    } else {
      this.consecutive = 0;
      this.floor += (rms - this.floor) * 0.1;
    }
  }

  get detected(): boolean | null {
    if (this.lastSpeech !== null) return true;
    return this.frames >= 3 ? false : null;
  }

  /** Reject a manual recording only near digital silence (−80 dBFS).
   * The higher speech-onset threshold is for detecting pauses. */
  measuredSilence(durationMs: number): boolean {
    return this.frames >= 3 && this.peakRms < 0.0001 && durationMs - this.meteredMs <= 220;
  }

  finished(time: number, pauseMs: number): boolean {
    return this.lastSpeech !== null && time - this.lastSpeech >= pauseMs;
  }
}

export type CaptureMode = "off" | "once" | "wake" | "clap";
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

/**
 * Two short, loud impulses with a pause between them. Works on the peak level of short
 * blocks and never stores audio. The thresholds follow the background noise, and an
 * impulse counts as over once it fell well below its own peak, so room echo is tolerated.
 * Speech and music stay loud for longer and are ignored.
 */
export class DoubleClap {
  private floor = 0.01;
  private onset: number | null = null;
  private onsetPeak = 0;
  private first: number | null = null;
  /** After a long sound, wait for quiet before the next impulse can start. */
  private settling = false;

  sample(peak: number, now: number): boolean {
    const quiet = Math.max(0.04, this.floor * 2.5);
    if (this.settling) {
      if (peak < quiet) this.settling = false;
      return false;
    }
    if (this.onset === null) {
      if (peak >= Math.max(0.12, this.floor * 6)) {
        this.onset = now;
        this.onsetPeak = peak;
        return false;
      }
      this.floor += (peak - this.floor) * (peak < this.floor ? 0.2 : 0.02);
      return false;
    }
    this.onsetPeak = Math.max(this.onsetPeak, peak);
    // Still loud: a clap fades within a fraction of a second.
    if (peak > Math.max(quiet, this.onsetPeak * 0.25)) {
      if (now - this.onset > 200) {
        this.onset = null;
        this.first = null;
        this.settling = true;
      }
      return false;
    }
    const start = this.onset;
    this.onset = null;
    if (now - start > 200) { this.first = null; return false; }
    const gap = this.first === null ? Infinity : start - this.first;
    if (gap < 150) return false;
    if (gap <= 800) { this.first = null; return true; }
    this.first = start;
    return false;
  }
}
