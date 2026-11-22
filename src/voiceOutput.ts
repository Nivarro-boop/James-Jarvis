// Vorlesen: Systemstimme, lokale Neural-Stimme (Piper) oder OpenAI-Stimme. Sätze kommen
// einzeln; sie werden sofort erzeugt und in der richtigen Reihenfolge abgespielt.

import { cancelSystemSpeech, speakText, type VoiceGender } from "./speech";

/** Liefert Audio: Base64-MP3 (OpenAI) oder fertige Audiodaten (lokale Stimme). */
export type Synthesize = (text: string) => Promise<string | Blob>;

let epoch = 0;
let chain: Promise<void> = Promise.resolve();
let synthesisQueue: Promise<void> = Promise.resolve();
let pending = 0;
let stopCurrentAudio: (() => void) | null = null;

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
  synthesisQueue = Promise.resolve();
  stopCurrentAudio?.();
  cancelSystemSpeech();
}

export function base64ToBlob(data: string, type: string): Blob {
  const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
  return new Blob([bytes], { type });
}

function play(blob: Blob, mine: number, rate: number): Promise<void> {
  return new Promise((resolve, reject) => {
    if (mine !== epoch) { resolve(); return; }
    const audio = new Audio();
    const url = URL.createObjectURL(blob);
    const dispose = () => {
      audio.onended = null;
      audio.onerror = null;
      audio.pause();
      audio.removeAttribute("src");
      URL.revokeObjectURL(url);
      if (stopCurrentAudio === stop) stopCurrentAudio = null;
    };
    const stop = () => { dispose(); resolve(); };
    const fail = (error: unknown) => {
      if (stopCurrentAudio !== stop) return;
      dispose();
      reject(error);
    };
    stopCurrentAudio = stop;
    audio.onended = stop;
    audio.onerror = () => fail(new Error("Audio konnte nicht abgespielt werden."));
    audio.playbackRate = rate;
    audio.src = url;
    void audio.play().catch(fail);
  });
}

/**
 * Hängt einen Satz an. Mit `synthesize` (OpenAI) wird er sofort geladen und nach den
 * vorherigen Sätzen abgespielt. Scheitert das Laden, liest die Systemstimme ihn vor
 * und `onError` erhält den Grund.
 */
export function queueSpeech(text: string, options: { rate?: number; voiceURI?: string; gender?: VoiceGender; synthesize?: Synthesize; nativeRate?: boolean; onActivity?: () => void; onError?: (error: unknown) => void }): void {
  const { rate = 1, voiceURI = "", gender = "", synthesize, nativeRate = false, onActivity, onError } = options;
  if (!synthesize) { speakText(text, voiceURI, false, onActivity, gender, undefined, rate); return; }
  const mine = epoch;
  pending++;
  onActivity?.();
  const loaded = synthesisQueue
    .then(() => mine === epoch ? synthesize(text) : undefined)
    .then(data => typeof data === "string" ? base64ToBlob(data, "audio/mpeg") : data)
    .then(blob => ({ blob }), (error: unknown) => ({ error }));
  synthesisQueue = loaded.then(() => {});
  chain = chain.then(async () => {
    const result = await loaded;
    if (mine !== epoch) return;
    try {
      if ("error" in result) throw result.error;
      if (!result.blob?.size) throw new Error("Die Stimme hat keine Audiodaten geliefert.");
      // Liefert die Stimme ihr Tempo schon selbst, läuft die Aufnahme in normaler Geschwindigkeit.
      await play(result.blob, mine, nativeRate ? 1 : rate);
    } catch (error) {
      if (mine !== epoch) return;
      onError?.(error);
      await new Promise<void>(resolve => speakText(text, voiceURI, false, onActivity, gender, resolve, rate));
    }
  }).finally(() => {
    if (mine === epoch) pending = Math.max(0, pending - 1);
    onActivity?.();
  });
}
