// Lokale neuronale Stimme (Piper). Läuft als WebAssembly auf diesem PC: kein Text verlässt
// den Rechner. Nur das Stimmmodell wird einmal von Hugging Face geladen und im Speicher
// der App (OPFS) abgelegt.
//
// Eigene, schlanke Ablaufsteuerung statt der Sitzung aus piper-tts-web: Die Lautschrift
// wird einmal geladen und wiederverwendet, die Rechnung läuft in einem Worker (die
// Oberfläche bleibt flüssig) und nutzt mehrere Kerne, wenn das Fenster isoliert ist.

import type { VoiceGender } from "./speech";

const HF_BASE = "https://huggingface.co/diffusionstudio/piper-voices/resolve/main";

/** Deutsche Piper-Stimmen. Für Frauen gibt es nur Modelle in einfacher Qualität. */
export const PIPER_VOICES = {
  hd: { id: "de_DE-thorsten-high", path: "de/de_DE/thorsten/high", label: "Thorsten HD" },
  male: { id: "de_DE-thorsten-medium", path: "de/de_DE/thorsten/medium", label: "Thorsten" },
  female: { id: "de_DE-kerstin-low", path: "de/de_DE/kerstin/low", label: "Kerstin" },
} as const;

export function piperVoice(gender: VoiceGender | "hd") {
  if (gender === "hd") return PIPER_VOICES.hd;
  return gender === "female" ? PIPER_VOICES.female : PIPER_VOICES.male;
}

async function piperFolder(create = false): Promise<FileSystemDirectoryHandle> {
  return (await navigator.storage.getDirectory()).getDirectoryHandle("piper", { create });
}

/** Dateinamen im App-Speicher (dieselben wie bei piper-tts-web, damit alte Downloads gelten). */
function modelFiles(gender: VoiceGender | "hd") {
  const weights = piperVoice(gender).id + ".onnx";
  return { weights, config: weights + ".json" };
}

/** Ist das Stimmmodell vollständig auf dem Rechner? Abgebrochene Downloads zählen nicht. */
export async function piperStored(gender: VoiceGender | "hd"): Promise<boolean> {
  try {
    const dir = await piperFolder();
    const { weights, config } = modelFiles(gender);
    const [model, settings] = await Promise.all([weights, config].map(async name => (await dir.getFileHandle(name)).getFile()));
    if (model.size < 1_000_000) return false;
    const parsed = JSON.parse(await settings.text());
    return typeof parsed?.audio?.sample_rate === "number";
  } catch { return false; }
}

/** Lädt eine Datei mit Fortschritt; Fehlerseiten des Servers werden nie gespeichert. */
async function fetchChecked(url: string, onProgress?: (loaded: number, total: number) => void): Promise<Blob> {
  const response = await fetch(url);
  if (!response.ok || !response.body) throw new Error(`Download fehlgeschlagen (HTTP ${response.status}).`);
  const total = Number(response.headers.get("Content-Length") ?? 0);
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let loaded = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    loaded += value.length;
    onProgress?.(loaded, total);
  }
  return new Blob(chunks as BlobPart[]);
}

async function writeFile(dir: FileSystemDirectoryHandle, name: string, data: Blob) {
  const writable = await (await dir.getFileHandle(name, { create: true })).createWritable();
  try { await writable.write(data); await writable.close(); }
  catch (error) { await writable.abort().catch(() => {}); throw error; }
}

/** Lädt das Stimmmodell (60 bis 110 MB) einmalig. `onProgress` erhält 0 bis 1. */
export async function piperDownload(gender: VoiceGender | "hd", onProgress?: (part: number) => void): Promise<void> {
  const voice = piperVoice(gender);
  const { weights, config } = modelFiles(gender);
  const base = `${HF_BASE}/${voice.path}/${voice.id}.onnx`;
  const settings = await fetchChecked(`${base}.json`);
  JSON.parse(await settings.text());
  const model = await fetchChecked(base, (loaded, total) => { if (total) onProgress?.(Math.min(1, loaded / total)); });
  if (model.size < 1_000_000) throw new Error("Das Stimmmodell ist unvollständig.");
  const dir = await piperFolder(true);
  // Erst das Modell, dann die Beschreibung: piperStored erkennt so nur vollständige Paare.
  await writeFile(dir, weights, model);
  await writeFile(dir, config, settings);
  if (!(await piperStored(gender))) throw new Error("Die Stimme konnte nicht gespeichert werden.");
}

export async function piperRemove(gender: VoiceGender | "hd"): Promise<void> {
  if (engine?.id === piperVoice(gender).id) engine = null;
  const dir = await piperFolder().catch(() => null);
  if (!dir) return;
  for (const name of Object.values(modelFiles(gender))) await dir.removeEntry(name).catch(() => {});
}

// ---------- Rechenkern ----------

type Ort = typeof import("onnxruntime-web/wasm");
interface ModelConfig {
  audio: { sample_rate: number };
  espeak: { voice: string };
  inference: { noise_scale: number; length_scale: number; noise_w: number };
  speaker_id_map?: Record<string, number>;
}
interface Engine {
  id: string;
  ready: Promise<{ ort: Ort; session: import("onnxruntime-web/wasm").InferenceSession; config: ModelConfig }>;
}

/** Merkt sich, dass mehrere Kerne hier nicht starten; danach rechnet die Stimme mit einem Kern. */
const SINGLE_CORE = "james.piper.singleCore";

function threads(): number {
  if (!globalThis.crossOriginIsolated) return 1;
  try { if (localStorage.getItem(SINGLE_CORE) === "1") return 1; } catch { /* ohne Speicher: mehrere Kerne */ }
  return Math.max(1, Math.min(4, (navigator.hardwareConcurrency || 2) - 1));
}

let runtime: Promise<Ort> | null = null;
function loadRuntime(): Promise<Ort> {
  if (!runtime) runtime = import("onnxruntime-web/wasm").then(module => {
    const ort = ((module as unknown as { default?: Ort }).default ?? module) as Ort;
    ort.env.wasm.numThreads = threads();
    // Ein Worker rechnet; das Fenster bleibt während des Sprechens bedienbar.
    ort.env.wasm.proxy = true;
    return ort;
  }).catch(error => { runtime = null; throw error; });
  return runtime;
}

type Phonemize = (text: string, voice: string) => { ids: number[]; ipa: string }[];
let phonemizer: Promise<Phonemize> | null = null;
/** espeak-ng als WebAssembly; einmal geladen und für jeden Satz wiederverwendet. */
function loadPhonemizer(): Promise<Phonemize> {
  if (!phonemizer) phonemizer = (async () => {
    const { createPiperPhonemize } = await import("piper-phonemize");
    const lines: string[] = [];
    const module = await createPiperPhonemize({
      print: (line: string) => { lines.push(line); },
      printErr: () => {},
      locateFile: (url: string) => url.endsWith(".wasm") ? "/voice/piper_phonemize.wasm" : url.endsWith(".data") ? "/voice/piper_phonemize.data" : url,
    });
    return (text: string, voice: string) => {
      lines.length = 0;
      module.callMain(["-l", voice, "--input", JSON.stringify([{ text }]), "--espeak_data", "/espeak-ng-data"]);
      return lines.map(line => JSON.parse(line) as { phoneme_ids?: number[]; phonemes?: string[] })
        .map(row => ({ ids: row.phoneme_ids ?? [], ipa: (row.phonemes ?? []).join("") }))
        .filter(row => row.ids.length > 0);
    };
  })().catch(error => { phonemizer = null; throw error; });
  return phonemizer;
}

let engine: Engine | null = null;

function startEngine(gender: VoiceGender | "hd"): Engine {
  const id = piperVoice(gender).id;
  const ready = (async () => {
    const dir = await piperFolder();
    const { weights, config } = modelFiles(gender);
    const [ort, settings, model] = await Promise.all([
      loadRuntime(),
      dir.getFileHandle(config).then(handle => handle.getFile()).then(file => file.text()).then(text => JSON.parse(text) as ModelConfig),
      dir.getFileHandle(weights).then(handle => handle.getFile()).then(file => file.arrayBuffer()),
      loadPhonemizer(),
    ]);
    const session = await ort.InferenceSession.create(new Uint8Array(model), { executionProviders: ["wasm"], graphOptimizationLevel: "all" });
    return { ort, session, config: settings };
  })();
  const started: Engine = { id, ready };
  ready.catch(() => { if (engine === started) engine = null; });
  return started;
}

async function ensureEngine(gender: VoiceGender | "hd") {
  const id = piperVoice(gender).id;
  if (engine?.id !== id) {
    if (!(await piperStored(gender))) throw new Error("Die lokale Stimme ist noch nicht heruntergeladen.");
    if (engine?.id !== id) {
      const previous = engine;
      engine = startEngine(gender);
      void previous?.ready.then(old => old.session.release()).catch(() => {});
    }
  }
  const current = engine!;
  // Startet die Rechnung mit mehreren Kernen nicht, bleibt sie hängen; beim nächsten Start
  // nutzt die Stimme dann nur einen Kern.
  const multi = threads() > 1;
  try { return await withDeadline(current.ready, multi ? 40_000 : 90_000); }
  catch (error) {
    if (multi) try { localStorage.setItem(SINGLE_CORE, "1"); } catch { /* nur für diese Sitzung */ }
    if (engine === current) engine = null;
    throw error;
  }
}

/** 16-Bit-WAV; leise Modelle werden behutsam angehoben. */
function wav(parts: Float32Array[], rate: number): Blob {
  const length = parts.reduce((sum, part) => sum + part.length, 0);
  let peak = 0;
  for (const part of parts) for (let i = 0; i < part.length; i++) peak = Math.max(peak, Math.abs(part[i]));
  const gain = peak > 0 ? Math.min(2.5, 0.92 / peak) : 1;
  const buffer = new ArrayBuffer(44 + length * 2);
  const view = new DataView(buffer);
  const ascii = (offset: number, text: string) => { for (let i = 0; i < text.length; i++) view.setUint8(offset + i, text.charCodeAt(i)); };
  ascii(0, "RIFF"); view.setUint32(4, 36 + length * 2, true); ascii(8, "WAVE"); ascii(12, "fmt ");
  view.setUint32(16, 16, true); view.setUint16(20, 1, true); view.setUint16(22, 1, true);
  view.setUint32(24, rate, true); view.setUint32(28, rate * 2, true); view.setUint16(32, 2, true); view.setUint16(34, 16, true);
  ascii(36, "data"); view.setUint32(40, length * 2, true);
  let offset = 44;
  for (const part of parts) {
    for (let i = 0; i < part.length; i++, offset += 2) {
      const sample = Math.max(-1, Math.min(1, part[i] * gain));
      view.setInt16(offset, sample < 0 ? sample * 0x8000 : sample * 0x7fff, true);
    }
  }
  return new Blob([buffer], { type: "audio/wav" });
}

async function synthesize(text: string, gender: VoiceGender | "hd"): Promise<Blob> {
  const [{ ort, session, config }, phonemize] = await Promise.all([ensureEngine(gender), loadPhonemizer()]);
  const sentences = phonemize(text, config.espeak.voice);
  if (!sentences.length) throw new Error("Kein sprechbarer Text.");
  const { noise_scale, length_scale, noise_w } = config.inference;
  const speaker = Object.keys(config.speaker_id_map ?? {}).length > 0;
  const parts: Float32Array[] = [];
  for (const { ids } of sentences) {
    const feeds: Record<string, InstanceType<Ort["Tensor"]>> = {
      input: new ort.Tensor("int64", BigInt64Array.from(ids, value => BigInt(value)), [1, ids.length]),
      input_lengths: new ort.Tensor("int64", BigInt64Array.of(BigInt(ids.length)), [1]),
      scales: new ort.Tensor("float32", Float32Array.of(noise_scale, length_scale, noise_w), [3]),
    };
    if (speaker) feeds.sid = new ort.Tensor("int64", BigInt64Array.of(0n), [1]);
    const result = await session.run(feeds);
    parts.push(result.output.data as Float32Array);
  }
  return wav(parts, config.audio.sample_rate);
}

// Das Modell rechnet einen Abschnitt nach dem anderen.
let queue: Promise<unknown> = Promise.resolve();

function enqueue<T>(run: () => Promise<T>): Promise<T> {
  const result = queue.then(run, run);
  queue = result.catch(() => {});
  return result;
}

async function withDeadline<T>(work: Promise<T>, ms: number): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const expired = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error("Die lokale Stimme antwortet nicht.")), ms);
  });
  try { return await Promise.race([work, expired]); }
  finally { clearTimeout(timer); }
}

/** Spricht einen Text und liefert WAV-Audio. Setzt ein heruntergeladenes Modell voraus. */
export function piperSynthesize(text: string, gender: VoiceGender | "hd"): Promise<Blob> {
  // Großzügige Frist je Zeichen; eine hängende Rechnung blockiert danach keine weiteren Sätze.
  return enqueue(() => withDeadline(synthesize(text, gender), 30_000 + text.length * 200));
}

/**
 * Lädt Modell und Lautschrift vor der ersten Antwort und rechnet einen kurzen Satz,
 * damit der erste echte Satz nicht mehrere Sekunden wartet. Ohne Modell passiert nichts.
 */
export function piperWarmUp(gender: VoiceGender | "hd"): void {
  void enqueue(async () => {
    if (!(await piperStored(gender))) return;
    await withDeadline(synthesize("Hallo.", gender), 120_000);
  }).catch(() => {});
}

/** Lautschrift (IPA) von espeak-ng, wie sie Kokoro-Stimmen brauchen. */
export async function espeakIpa(text: string, voice = "de"): Promise<string> {
  const phonemize = await loadPhonemizer();
  return phonemize(text, voice).map(row => row.ipa).join(" ");
}
