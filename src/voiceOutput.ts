// Vorlesen: Systemstimme, lokale Neural-Stimme (Piper) oder OpenAI-Stimme. Sätze kommen
// einzeln; sie werden sofort erzeugt und in der richtigen Reihenfolge abgespielt.

import { cancelSystemSpeech, speakText, type VoiceGender } from "./speech";
import { envelope, levelAt } from "./speechEnvelope";

/** Liefert Audio: Base64-MP3 (OpenAI) oder fertige Audiodaten (lokale Stimme). */
export type Synthesize = (text: string) => Promise<string | Blob>;

let epoch = 0;
let chain: Promise<void> = Promise.resolve();
let synthesisQueue: Promise<void> = Promise.resolve();
let pending = 0;
let stopCurrentAudio: (() => void) | null = null;
/** Der gerade hörbare Satz und sein Lautstärkeverlauf (fehlt, solange er noch berechnet wird). */
let playing: { audio: HTMLAudioElement; levels: Float32Array | null } | null = null;

/** Aktueller Pegel der eigenen Stimme (0 bis 1); 0 bei Systemstimme oder Stille. */
export function outputLevel(): number {
  if (!playing?.levels || playing.audio.paused) return 0;
  return levelAt(playing.levels, playing.audio.currentTime);
}

/** Dekodiert den Satz nur zum Messen; die Wiedergabe läuft unverändert über das Audio-Element. */
async function measure(blob: Blob, target: NonNullable<typeof playing>): Promise<void> {
  if (typeof OfflineAudioContext === "undefined") return;
  try {
    const data = await new OfflineAudioContext(1, 1, 22050).decodeAudioData(await blob.arrayBuffer());
    target.levels = envelope(data.getChannelData(0), data.sampleRate);
  } catch { /* Ohne Verlauf bewegt sich die Kugel nur nach ihrem Zustand. */ }
}

/** Wahr, solange irgendeine Stimme spricht oder noch Sätze warten. */
export function isSpeaking(): boolean {
  const system = typeof speechSynthesis !== "undefined" && (speechSynthesis.speaking || speechSynthesis.pending);
  return system || pending > 0;
}

/** Bis wann der fertige, noch nicht gespielte Ton reicht (performance.now, ms). */
let readyUntil = 0;
/** Sekunden fertiger Ton, die noch vor dem nächsten Satz liegen. */
export function secondsAhead(): number { return pending > 0 ? Math.max(0, readyUntil - performance.now()) / 1000 : 0; }
/** Dauer eines WAV aus Bytes je Sekunde im Kopf; 0 bei anderen Formaten. */
async function wavSeconds(blob: Blob): Promise<number> {
  if (blob.size < 44 || blob.type !== "audio/wav") return 0;
  const bytes = new DataView(await blob.slice(28, 32).arrayBuffer()).getUint32(0, true);
  return bytes ? (blob.size - 44) / bytes : 0;
}

/** Stoppt beide Stimmen und verwirft alle wartenden Sätze. */
export function stopVoice(): void {
  epoch++;
  pending = 0;
  readyUntil = 0;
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
      if (playing === current) playing = null;
    };
    const stop = () => { dispose(); resolve(); };
    const fail = (error: unknown) => {
      if (stopCurrentAudio !== stop) return;
      dispose();
      reject(error);
    };
    const current = { audio, levels: null as Float32Array | null };
    playing = current;
    void measure(blob, current);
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
    .then(async blob => {
      const seconds = blob ? await wavSeconds(blob) : 0;
      if (mine === epoch) readyUntil = Math.max(readyUntil, performance.now()) + seconds * 1000;
      return { blob };
    }).catch((error: unknown) => ({ error }));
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
