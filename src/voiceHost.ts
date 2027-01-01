// Spracherkennung und die Stimme James rechnen in der Desktop-App nativ im Rust-Kern (nativeStt, nativeVoice);
// nur ohne ihn, wie die übrigen lokalen Stimmen, in einem eigenen Worker (voiceWorker.ts), nicht im Fenster.
// Nach ein bis drei Minuten ohne Aufgabe beendet James den Worker; so geben die Modelle ihren Speicher (mehrere
// hundert MB) wirklich frei. Die nächste Aufgabe startet ihn neu und lädt das Modell aus dem Cache.

import { cleanTranscript } from "./localStt";
import { getBackend, isDesktop } from "./backend";
import { isEigen, localVoiceRemove as removeVoiceFiles, localVoiceStored as voiceFilesStored } from "./localTts";
import { jamesNativeSynthesize } from "./jamesVoice";
import { secondsAhead } from "./voiceOutput";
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
  /** true = nicht nach einer Pause beenden (James hört gerade auf „Hey James“ oder Klatschen). */
  private keep = false;
  private idleMs = IDLE_MS;

  setIdleMs(ms: number): void {
    if (this.idleMs === ms) return;
    this.idleMs = ms;
    this.idle();
  }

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

  /** Läuft der Worker (Modell vermutlich geladen)? Dann die Pause neu beginnen lassen, statt neu zu rechnen. */
  touch(): boolean {
    if (!this.worker || this.failed) return false;
    this.idle();
    return true;
  }

  /** Hält das Modell geladen, solange James im Hintergrund zuhört; sonst gilt wieder die Pause. */
  keepLoaded(on: boolean): void {
    this.keep = on;
    if (on) clearTimeout(this.timer);
    else this.idle();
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
      if (!this.keep && this.worker) this.timer = setTimeout(() => this.stop(), this.idleMs);
    }
  }
}

let keepRequest = 0;
const stt = new VoiceWorker("Spracherkennung");
const tts = new VoiceWorker("Stimme");

/** Grafikkarte für Stimme und Spracherkennung nur im Speichermodus „Normal“. */
export function setVoiceMemoryMode(mode: string | undefined): void {
  tts.setIdleMs(mode === "extra" ? 60_000 : IDLE_MS);
  const allowed = mode === "normal";
  if (gpuAllowed === allowed) return;
  gpuAllowed = allowed;
  stt.gpu();
  tts.gpu();
}

/** Lädt das Erkennungsmodell (z. B. als Download in den Einstellungen). */
export function loadLocalStt(onProgress?: (part: number) => void): Promise<void> {
  return stt.call<void>("stt.load", [], onProgress);
}

/**
 * Während „Hey James“ oder Klatschen zuhört, bleibt die Spracherkennung geladen und wird sofort vorgeladen.
 * Sonst müsste nach drei Minuten Ruhe jedes „Hey James“ erst das Modell neu laden (mehrere Sekunden).
 */
export function keepSttLoaded(on: boolean): void {
  const request = ++keepRequest;
  // Freigeben braucht keine Einrichtung: Ohne gestartete native Erkennung lädt sie hier nichts herunter.
  if (!on && !native) { stt.keepLoaded(false); return; }
  void (async () => {
    const useNative = await nativeStt();
    // Während der Vorbereitung kann das Mikrofon bereits wieder aus sein.
    if (request !== keepRequest) return;
    if (useNative) {
      const backend = await getBackend();
      if (request === keepRequest) await backend.sttNativeKeep(on).catch(() => {});
      return;
    }
    stt.keepLoaded(on);
    if (on) void stt.call<void>("stt.load").catch(() => {});
  })();
}

/** Beim Start einer Aufnahme: die genaue Erkennung laden, während noch gesprochen wird. */
export function warmStt(): void {
  void nativeStt().then(async ready => { if (ready) await (await getBackend()).sttNativeWarm(); }).catch(() => {});
}

/** Base64 beliebiger Bytes; in Stücken, damit große Dateien den Aufrufstapel nicht sprengen. */
export function bytesBase64(bytes: Uint8Array): string {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}

/** Base64 der rohen Float32-Werte (Little Endian, wie auf jedem Windows-PC). */
function pcmBase64(audio: Float32Array): string {
  return bytesBase64(new Uint8Array(audio.buffer, audio.byteOffset, audio.byteLength));
}

let native: Promise<boolean> | null = null;
/** Nach einem Fehler (etwa offline) erst nach dieser Zeit erneut versuchen; bis dahin rechnet der Sprach-Worker. */
const NATIVE_RETRY_MS = 60_000;
let nativeFailedAt = -Infinity;
/**
 * Native Erkennung im Rust-Kern (rund zehnmal schneller als im Fenster, ohne das Fenster zu bremsen). Beim ersten
 * Mal übernimmt sie Whisper Base aus dem Zwischenspeicher der Oberfläche; das genauere Small lädt der Kern danach
 * im Hintergrund und nutzt es, sobald es da ist.
 * false = nicht verfügbar; dann rechnet der Sprach-Worker wie bisher.
 */
export function nativeStt(): Promise<boolean> {
  if (!isDesktop) return Promise.resolve(false);
  if (!native && Date.now() - nativeFailedAt < NATIVE_RETRY_MS) return Promise.resolve(false);
  if (!native) native = (async () => {
    const backend = await getBackend();
    const missing = await backend.sttNativeMissing();
    if (missing.length && typeof caches !== "undefined") {
      // Der Web-Cache spart nur Downloads. Fehlende Dateien besorgt der Rust-Kern.
      const cache = await caches.open("transformers-cache").catch(() => null);
      if (cache) for (const [file, url] of missing) {
        try {
          const hit = await cache.match(url);
          if (hit) await backend.sttNativeImport(file, bytesBase64(new Uint8Array(await hit.arrayBuffer())));
        } catch {
          // Weitere Dateien können trotzdem noch verwendbar sein.
        }
      }
    }
    await backend.sttNativePrepare();
    return true;
  })().catch(error => {
    console.warn(`Native Spracherkennung: ${String(error)} James erkennt im Fenster.`);
    // Nicht für immer aufgeben: Nach der Wartezeit versucht James es erneut (z. B. wieder online).
    native = null;
    nativeFailedAt = Date.now();
    return false;
  });
  return native;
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

/** `quick`: im Rust-Kern das leichtere Whisper Base (zum Erkennen von „Hey James“). Der Sprach-Worker hat nur ein Modell. */
export async function transcribeLocally(blob: Blob, quick = false): Promise<string> {
  const audio = await decode(blob);
  if (await nativeStt()) {
    try { return cleanTranscript(await (await getBackend()).sttNativeRecognize(pcmBase64(audio), quick)); }
    catch (error) { console.warn(`Native Spracherkennung: ${String(error)} Diese Aufnahme erkennt James im Fenster.`); }
  }
  return cleanTranscript(await stt.call<string>("stt.recognize", [audio]));
}

let voiceReady: Promise<boolean> | null = null;
let voiceFailedAt = -Infinity;
const IMPORT_PART = 8 * 1024 * 1024;

function voiceFailed(error: unknown): void {
  console.warn(`Native Stimme: ${String(error)} James spricht vorerst im Fenster.`);
  voiceReady = null;
  voiceFailedAt = Date.now();
}

/** Stimmdateien, die die Oberfläche früher geladen hat, dem Rust-Kern geben. Spart rund 400 MB Download. */
async function importVoice(missing: [string, string][]): Promise<void> {
  if (typeof caches === "undefined") return;
  const backend = await getBackend();
  for (const [file, url] of missing) {
    const hit = await caches.match(url).catch(() => undefined);
    if (!hit) continue;
    const blob = await hit.blob();
    for (let offset = 0; offset < blob.size; offset += IMPORT_PART) {
      const part = new Uint8Array(await blob.slice(offset, offset + IMPORT_PART).arrayBuffer());
      await backend.ttsNativeImport(file, offset, bytesBase64(part));
    }
  }
}

/**
 * Stimme James im Rust-Kern: lädt in rund einer Sekunde statt vieler und bremst das Fenster nicht.
 * false = Dateien fehlen oder der Kern kann es nicht; dann gilt der Sprach-Worker.
 */
function nativeVoice(): Promise<boolean> {
  if (!isDesktop || Date.now() - voiceFailedAt < NATIVE_RETRY_MS) return Promise.resolve(false);
  return voiceReady ??= (async () => {
    const backend = await getBackend();
    let missing = await backend.ttsNativeMissing();
    if (missing.length) {
      await importVoice(missing).catch(error => console.warn(`Stimmdateien übernehmen: ${String(error)}`));
      missing = await backend.ttsNativeMissing();
    }
    // Fehlt noch etwas, beim nächsten Mal neu prüfen.
    if (missing.length) voiceReady = null;
    return missing.length === 0;
  })().catch(error => { voiceFailed(error); return false; });
}

export async function localVoiceStored(voice: LocalVoice): Promise<boolean> {
  return (isEigen(voice) && await nativeVoice()) || voiceFilesStored(voice);
}

export async function localVoiceDownload(voice: LocalVoice, onProgress?: (part: number) => void): Promise<void> {
  if (isEigen(voice) && isDesktop) {
    if (await nativeVoice()) return;
    try {
      await (await getBackend()).ttsNativeDownload(part => onProgress?.(part));
      voiceReady = null;
      voiceFailedAt = -Infinity;
      return;
    } catch (error) { voiceFailed(error); }
  }
  return tts.call<void>("tts.download", [voice], onProgress);
}

export async function localVoiceSynthesize(text: string, voice: LocalVoice, rate = 1): Promise<Blob> {
  if (isEigen(voice) && await nativeVoice()) {
    const backend = await getBackend();
    let failed = false;
    try {
      return await jamesNativeSynthesize(text, rate, (chunk, speed, fine) => backend.ttsNativeSpeak(chunk, speed, fine)
        .catch(error => { failed = true; throw error; }), secondsAhead);
    } catch (error) {
      // Text ohne sprechbaren Inhalt ist kein Fehler des Kerns.
      if (!failed) throw error;
      voiceFailed(error);
    }
  }
  return tts.call<Blob>("tts.synthesize", [text, voice, rate]);
}

/** Lädt die Stimme im Hintergrund, damit die erste Antwort nicht warten muss. */
export function localVoiceWarmUp(voice: LocalVoice): void {
  void (async () => {
    if (isEigen(voice) && await nativeVoice()) {
      try { await (await getBackend()).ttsNativeWarm(); return; }
      catch (error) { voiceFailed(error); }
    }
    // Läuft die Stimme schon, kein Probesatz: Er würde den ersten echten Satz nur aufhalten.
    if (tts.touch()) return;
    await tts.call("tts.warm", [voice]);
  })().catch(() => {});
}

/** Löscht die Dateien einer Stimme; ein geladenes Modell wird vorher beendet. */
export async function localVoiceRemove(voice: LocalVoice): Promise<void> {
  tts.stop();
  if (isEigen(voice) && isDesktop) {
    voiceReady = null;
    await (await getBackend()).ttsNativeRemove();
  }
  await removeVoiceFiles(voice);
}

/** Je Mini-Fenster ein eigener, abbrechbarer Offline-Erkenner. */
export function miniDictation() {
  const worker = new VoiceWorker("Mini-Diktat");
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
