// Spracherkennung und lokale Stimmen rechnen je in einem eigenen Worker (voiceWorker.ts), nicht im Fenster.
// Nach drei Minuten ohne Aufgabe beendet James den Worker; so geben die Modelle ihren Speicher (mehrere
// hundert MB) wirklich frei. Die nächste Aufgabe startet ihn neu und lädt das Modell aus dem Cache.

import { cleanTranscript } from "./localStt";
import { localVoiceRemove as removeVoiceFiles } from "./localTts";
import type { LocalVoice } from "./voiceChoice";
import type { VoiceReply } from "./voiceWorker";

const IDLE_MS = 3 * 60_000;
/** So lange darf der Worker bei offenen Aufgaben schweigen (keine Antwort, kein Fortschritt). Danach gilt er als hängend. */
const STALL_MS = 120_000;

type Job = { resolve(value: unknown): void; reject(error: Error): void; progress?: (part: number) => void };

let gpuAllowed = false;
let nextId = 1;

/** Der Worker ist abgestürzt, ließ sich nicht starten oder hing. Die Aufgabe läuft dann im Fenster weiter. */
class WorkerFailure extends Error {}

/** Rechnet eine Aufgabe im Fenster, wie James es vor den Workern tat (Version 1.1.0). */
async function inWindow(op: string, args: unknown[], progress?: (part: number) => void): Promise<unknown> {
  const { runVoiceTask } = await import("./voiceTasks");
  await runVoiceTask("gpu", [gpuAllowed]);
  return runVoiceTask(op, args, progress);
}

class VoiceWorker {
  private worker: Worker | null = null;
  private jobs = new Map<number, Job>();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private watchdog: ReturnType<typeof setTimeout> | undefined;
  /** true = der Worker funktioniert auf diesem PC nicht; bis zum nächsten Start rechnet James im Fenster. */
  private failed = false;

  constructor(private readonly name: string) {}

  async call<T>(op: string, args: unknown[] = [], progress?: (part: number) => void): Promise<T> {
    if (this.failed) return await inWindow(op, args, progress) as T;
    try {
      return await this.post<T>(op, args, progress);
    } catch (error) {
      if (!(error instanceof WorkerFailure)) throw error;
      this.failed = true;
      console.warn(`${this.name}: ${error.message} James rechnet jetzt im Fenster.`);
      return await inWindow(op, args, progress) as T;
    }
  }

  /** Grafikkarte erlaubt oder nicht; ein laufender Worker übernimmt es sofort. */
  gpu(): void {
    this.worker?.postMessage({ id: 0, op: "gpu", args: [gpuAllowed] });
  }

  /** Worker sofort beenden; offene Aufgaben scheitern. */
  stop(error: Error = new Error("Die Sprachberechnung wurde beendet.")): void {
    clearTimeout(this.timer);
    clearTimeout(this.watchdog);
    this.worker?.terminate();
    this.worker = null;
    for (const job of this.jobs.values()) job.reject(error);
    this.jobs.clear();
  }

  private post<T>(op: string, args: unknown[], progress?: (part: number) => void): Promise<T> {
    let worker: Worker;
    try { worker = this.start(); }
    catch (error) { return Promise.reject(new WorkerFailure(`Der Sprach-Worker startet nicht (${String(error)}).`)); }
    clearTimeout(this.timer);
    const id = nextId++;
    return new Promise<T>((resolve, reject) => {
      this.jobs.set(id, { resolve: resolve as (value: unknown) => void, reject, progress });
      this.watch();
      worker.postMessage({ id, op, args });
    });
  }

  private start(): Worker {
    if (this.worker) return this.worker;
    const worker = new Worker(new URL("./voiceWorker.ts", import.meta.url), { type: "module" });
    worker.onmessage = (event: MessageEvent<VoiceReply>) => {
      this.watch();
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
      this.stop(new WorkerFailure(event.message || "Die Sprachberechnung ist abgestürzt."));
    };
    worker.onmessageerror = () => this.stop(new WorkerFailure("Der Sprach-Worker lieferte unlesbare Daten."));
    this.worker = worker;
    this.gpu();
    return worker;
  }

  /** Jede Nachricht des Workers stellt die Uhr neu; schweigt er bei offenen Aufgaben zu lange, wird er beendet. */
  private watch(): void {
    clearTimeout(this.watchdog);
    if (this.jobs.size === 0) return;
    this.watchdog = setTimeout(() => this.stop(new WorkerFailure("Der Sprach-Worker antwortet nicht.")), STALL_MS);
  }

  private idle(): void {
    clearTimeout(this.timer);
    if (this.jobs.size === 0) {
      clearTimeout(this.watchdog);
      this.timer = setTimeout(() => this.stop(), IDLE_MS);
    }
  }
}

const stt = new VoiceWorker("Spracherkennung");
const tts = new VoiceWorker("Stimme");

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
