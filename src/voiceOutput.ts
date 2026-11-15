// Vorlesen: Systemstimme, lokale Neural-Stimme (Piper) oder OpenAI-Stimme. Sätze kommen
// einzeln; sie werden sofort erzeugt und in der richtigen Reihenfolge abgespielt.

import { speakText, type VoiceGender } from "./speech";

/** Liefert Audio: Base64-MP3 (OpenAI) oder fertige Audiodaten (lokale Stimme). */
export type Synthesize = (text: string) => Promise<string | Blob>;

let epoch = 0;
let chain: Promise<void> = Promise.resolve();
let pending = 0;
let current: HTMLAudioElement | null = null;

/** Wahr, solange irgendeine Stimme spricht oder noch Sätze warten. */
export function isSpeaking(): boolean {
  const system = typeof speechSynthesis !== "undefined" && (speechSynthesis.speaking || speechSynthesis.pending);
  return system || pending > 0;
}

/** Stoppt beide Stimmen und verwirft alle wartenden Sätze. */
export function stopVoice(): void {
  epoch++;
  pending = 0;
  chain = Promise.resolve();
  if (current) { current.pause(); current.src = ""; current = null; }
  if (typeof speechSynthesis !== "undefined") speechSynthesis.cancel();
}

function base64ToBlob(data: string, type: string): Blob {
  const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
  return new Blob([bytes], { type });
}

function play(blob: Blob, mine: number): Promise<void> {
  return new Promise((resolve) => {
    if (mine !== epoch) { resolve(); return; }
    const url = URL.createObjectURL(blob);
    const audio = new Audio(url);
    current = audio;
    const done = () => { URL.revokeObjectURL(url); if (current === audio) current = null; resolve(); };
    audio.onended = done;
    audio.onerror = done;
    audio.onpause = () => { if (audio.ended || mine !== epoch) done(); };
    void audio.play().catch(done);
  });
}

/**
 * Hängt einen Satz an. Mit `synthesize` (OpenAI) wird er sofort geladen und nach den
 * vorherigen Sätzen abgespielt. Scheitert das Laden, liest die Systemstimme ihn vor
 * und `onError` erhält den Grund.
 */
export function queueSpeech(text: string, options: { voiceURI?: string; gender?: VoiceGender; synthesize?: Synthesize; onActivity?: () => void; onError?: (error: unknown) => void }): void {
  const { voiceURI = "", gender = "", synthesize, onActivity, onError } = options;
  if (!synthesize) { speakText(text, voiceURI, false, onActivity, gender); return; }
  const mine = epoch;
  pending++;
  onActivity?.();
  const loaded = synthesize(text).then((data) => typeof data === "string" ? base64ToBlob(data, "audio/mpeg") : data, (error) => error as unknown);
  chain = chain.then(async () => {
    const result = await loaded;
    if (mine !== epoch) return;
    if (result instanceof Blob) await play(result, mine);
    else {
      onError?.(result);
      await new Promise<void>((resolve) => speakText(text, voiceURI, false, () => {
        if (!(typeof speechSynthesis !== "undefined" && (speechSynthesis.speaking || speechSynthesis.pending))) resolve();
      }, gender));
    }
  }).finally(() => {
    if (mine === epoch) pending = Math.max(0, pending - 1);
    onActivity?.();
  });
}
