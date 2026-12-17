// Spracherkennung und lokale Stimmen rechnen je in einem eigenen Worker (voiceWorker.ts), nicht im Fenster.
// Nach drei Minuten ohne Aufgabe beendet James den Worker; so geben die Modelle ihren Speicher (mehrere
// hundert MB) wirklich frei. Die nächste Aufgabe startet ihn neu und lädt das Modell aus dem Cache.

import { cleanTranscript } from "./localStt";
import { localVoiceRemove as removeVoiceFiles } from "./localTts";
import type { LocalVoice } from "./voiceChoice";
import type { VoiceReply } from "./voiceWorker";

const IDLE_MS = 3 * 60_000;

type Job = { resolve(value: unknown): void; reject(error: Error): void; progress?: (part: number) => void };

let gpuAllowed = false;
let nextId = 1;

class VoiceWorker {
  private worker: Worker | null = null;
  private jobs = new Map<number, Job>();
  private timer: ReturnType<typeof setTimeout> | undefined;

  call<T>(op: string, args: unknown[] = [], progress?: (part: number) => void): Promise<T> {
    const worker = this.start();
    clearTimeout(this.timer);
    const id = nextId++;
    return new Promise<T>((resolve, reject) => {
      this.jobs.set(id, { resolve: resolve as (value: unknown) => void, reject, progress });
      worker.postMessage({ id, op, args });
    });
  }

  /** Grafikkarte erlaubt oder nicht; ein laufender Worker übernimmt es sofort. */
  gpu(): void {
    this.worker?.postMessage({ id: 0, op: "gpu", args: [gpuAllowed] });
  }

  /** Worker sofort beenden; offene Aufgaben scheitern. */
  stop(error = new Error("Die Sprachberechnung wurde beendet.")): void {
    clearTimeout(this.timer);
    this.worker?.terminate();
    this.worker = null;
    for (const job of this.jobs.values()) job.reject(error);
    this.jobs.clear();
  }

  private start(): Worker {
    if (this.worker) return this.worker;
    const worker = new Worker(new URL("./voiceWorker.ts", import.meta.url), { type: "module" });
    worker.onmessage = (event: MessageEvent<VoiceReply>) => {
      const { id, result, error, progress } = event.data;
      const job = this.jobs.get(id);
      if (!job) return;
      if (progress !== undefined) { job.progress?.(progress); return; }
      this.jobs.delete(id);
      if (error !== undefined) job.reject(new Error(error));
      else job.resolve(result);
      this.idle();
    };
    worker.onerror = event => {
      event.preventDefault();
      this.stop(new Error(event.message || "Die Sprachberechnung ist abgestürzt."));
    };
    this.worker = worker;
    this.gpu();
    return worker;
  }

  private idle(): void {
    clearTimeout(this.timer);
    if (this.jobs.size === 0) this.timer = setTimeout(() => this.stop(), IDLE_MS);
  }
}

const stt = new VoiceWorker();
const tts = new VoiceWorker();

/** Grafikkarte für Stimme und Spracherkennung nur im Speichermodus „Normal“. */
export function setVoiceGpu(allowed: boolean): void {
  gpuAllowed = allowed;
  stt.gpu();
  tts.gpu();
}

/** Lädt das Erkennungsmodell (z. B. als Download in den Einstellungen). */
export function loadLocalStt(onProgress?: (part: number) => void): Promise<void> {
  return stt.call<void>("stt.load", [], onProgress);
}

/** Aufnahme als 16-kHz-Mono, wie Whisper sie erwartet. */
async function decode(blob: Blob): Promise<Float32Array> {
  const context = new AudioContext({ sampleRate: 16000 });
  try {
    const buffer = await context.decodeAudioData(await blob.arrayBuffer());
    if (buffer.numberOfChannels === 1) return buffer.getChannelData(0);
    const mono = new Float32Array(buffer.length);
    for (let c = 0; c < buffer.numberOfChannels; c++) {
      const channel = buffer.getChannelData(c);
      for (let i = 0; i < mono.length; i++) mono[i] += channel[i] / buffer.numberOfChannels;
    }
    return mono;
  } finally { void context.close(); }
}

export async function transcribeLocally(blob: Blob): Promise<string> {
  const audio = await decode(blob);
  return cleanTranscript(await stt.call<string>("stt.recognize", [audio]));
}

export function localVoiceDownload(voice: LocalVoice, onProgress?: (part: number) => void): Promise<void> {
  return tts.call<void>("tts.download", [voice], onProgress);
}

export function localVoiceSynthesize(text: string, voice: LocalVoice, rate = 1): Promise<Blob> {
  return tts.call<Blob>("tts.synthesize", [text, voice, rate]);
}

/** Lädt die Stimme im Hintergrund, damit die erste Antwort nicht warten muss. */
export function localVoiceWarmUp(voice: LocalVoice): void {
  void tts.call("tts.warm", [voice]).catch(() => {});
}

/** Löscht die Dateien einer Stimme; ein geladenes Modell wird vorher beendet. */
export async function localVoiceRemove(voice: LocalVoice): Promise<void> {
  tts.stop();
  await removeVoiceFiles(voice);
}

/** Je Mini-Fenster ein eigener, abbrechbarer Offline-Erkenner. */
export function miniDictation() {
  const worker = new VoiceWorker();
  let stopped = false;
  return {
    async recognize(blob: Blob) {
      const audio = await decode(blob);
      if (stopped) throw new Error("Diktat abgebrochen.");
      return worker.call<string>("mini.recognize", [audio]);
    },
    close() { stopped = true; worker.stop(); },
  };
}
