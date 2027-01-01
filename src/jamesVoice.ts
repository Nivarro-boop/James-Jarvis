// Eigene Stimme „James“: läuft komplett auf diesem PC.
// Grundlage ist das mehrsprachige Modell Supertonic 3 (Supertone, OpenRAIL-M-Lizenz). Eigen sind:
// - das Stimmprofil: James ist eine Mischung mehrerer Grundstimmen, keine Grundstimme selbst,
// - die deutsche Textaufbereitung (deutschText.ts): Zahlen, Abkürzungen, englische Wörter, Kürzel,
// - die Satzpausen, die gleichmäßige Lautheit und der saubere Ein- und Ausklang (polishedWav).
// Kein Text verlässt den PC; die Modelldateien werden einmal von Hugging Face geladen.

import { hasGpu, releaseWhenIdle } from "./localStt";
import { pauseAfter, polishedWav } from "./kokoroText";
import { deutscheAussprache } from "./deutschText";
import { breath, canBeFine, measured, mixProfile, modelText, phraseSpeed, seededNoise, speechChunks, textIds, voiceTone, type Profile, type StyleJson } from "./jamesModel";

const REPO = "Supertone/supertonic-3";
/** Feste Modellversion: ein späterer Upload ändert die Stimme nicht unbemerkt. */
const REVISION = "3cadd1ee6394adea1bd021217a0e650ede09a323";
const CACHE = "james-eigene-stimme";
const MODELS = ["duration_predictor", "text_encoder", "vector_estimator", "vocoder"] as const;
const GRUNDSTIMMEN = ["M1", "M2", "M3", "M4", "M5", "F1", "F2", "F3", "F4", "F5"] as const;
type Grundstimme = typeof GRUNDSTIMMEN[number];

/**
 * Die eigenen Stimmen: Anteile der Grundstimmen am Stimmprofil (Summe 1).
 * Ausgewählt nach Messung (Tonhöhe, Spannweite, Verständlichkeit per Whisper):
 * James liegt warm in mittlerer Lage (um 124 Hz). M1 bringt die Satzmelodie, M5 die Tiefe; der negative
 * Anteil nimmt das Flache von M4 heraus (Spannweite 10,4 statt 7,3 Halbtöne). Nach Hörproben gewählt.
 */
export const EIGENE_STIMMEN = {
  james: { label: "James", mix: { M1: 0.9, M5: 0.3, M4: -0.2 } as Partial<Record<Grundstimme, number>> },
};
export type EigeneStimme = keyof typeof EIGENE_STIMMEN;

/** Grundtempo des Modells (Empfehlung von Supertone). Das Sprechtempo der Einstellungen wirkt darauf. */
export const JAMES_SPEED = 1.05;

const fileUrl = (file: string) => `https://huggingface.co/${REPO}/resolve/${REVISION}/${file}`;
const modelFile = (name: string) => `onnx/${name}.onnx`;
const styleFile = (name: Grundstimme) => `voice_styles/${name}.json`;

async function cachedFile(file: string, onProgress?: (loaded: number, total: number) => void): Promise<Response> {
  const store = await caches.open(CACHE);
  const hit = await store.match(fileUrl(file));
  if (hit) return hit;
  const response = await fetch(fileUrl(file));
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
  const blob = new Blob(chunks as BlobPart[]);
  if (total && blob.size !== total) throw new Error("Die Datei ist unvollständig.");
  await store.put(fileUrl(file), new Response(blob));
  return new Response(blob);
}

function neededFiles(voice: EigeneStimme): string[] {
  return ["onnx/tts.json", "onnx/unicode_indexer.json", ...MODELS.map(modelFile),
    ...Object.keys(EIGENE_STIMMEN[voice].mix).map(name => styleFile(name as Grundstimme))];
}

export async function jamesStored(voice: EigeneStimme): Promise<boolean> {
  try {
    const store = await caches.open(CACHE);
    for (const file of neededFiles(voice)) if (!await store.match(fileUrl(file))) return false;
    return true;
  } catch { return false; }
}

export async function jamesRemove(): Promise<void> {
  loading = null;
  profiles.clear();
  await caches.delete(CACHE).catch(() => false);
}

type Ort = typeof import("onnxruntime-web/webgpu");
type Session = import("onnxruntime-web/webgpu").InferenceSession;
type Loaded = {
  ort: Ort; dp: Session; encoder: Session; estimator: Session; vocoder: Session;
  indexer: number[]; sampleRate: number; chunkSize: number; latentDim: number; steps: number;
};
let loading: Promise<Loaded> | null = null;
const profiles = new Map<EigeneStimme, Promise<Profile>>();

function load(onProgress?: (part: number) => void, voice: EigeneStimme = "james"): Promise<Loaded> {
  if (!loading) loading = (async () => {
    const sizes = new Map<string, [number, number]>();
    const report = (file: string) => (loaded: number, total: number) => {
      sizes.set(file, [loaded, total]);
      let l = 0, t = 0;
      for (const [a, b] of sizes.values()) { l += a; t += b; }
      if (t) onProgress?.(Math.min(1, l / t));
    };
    // Die Stimmprofile gleich mitladen, damit der Fortschritt alles umfasst.
    void profile(voice, report);
    const [config, indexer, gpu, module, ...models] = await Promise.all([
      cachedFile("onnx/tts.json", report("tts.json")).then(r => r.json()),
      cachedFile("onnx/unicode_indexer.json", report("unicode_indexer.json")).then(r => r.json() as Promise<number[]>),
      hasGpu(),
      import("onnxruntime-web/webgpu"),
      ...MODELS.map(name => cachedFile(modelFile(name), report(name)).then(r => r.arrayBuffer())),
    ]);
    const ort = ((module as unknown as { default?: Ort }).default ?? module) as Ort;
    const options = { executionProviders: gpu ? ["webgpu", "wasm"] : ["wasm"], graphOptimizationLevel: "all" as const, logSeverityLevel: 3 as const };
    // Nacheinander: WebGPU erlaubt nur eine Sitzungserstellung zur selben Zeit.
    const sessions: Session[] = [];
    for (const model of models as ArrayBuffer[]) sessions.push(await ort.InferenceSession.create(new Uint8Array(model), options));
    const [dp, encoder, estimator, vocoder] = sessions;
    const sampleRate = Number(config?.ae?.sample_rate) || 44100;
    const compress = Number(config?.ttl?.chunk_compress_factor) || 6;
    return {
      ort, dp, encoder, estimator, vocoder, indexer, sampleRate,
      chunkSize: (Number(config?.ae?.base_chunk_size) || 512) * compress,
      latentDim: (Number(config?.ttl?.latent_dim) || 24) * compress,
      // Mehr Schritte klingen sauberer. Mit Grafikkarte kostet das kaum Zeit, auf der CPU schon.
      steps: gpu ? 12 : 8,
    };
  })().catch(error => { loading = null; throw error; });
  return loading;
}

function profile(voice: EigeneStimme, report?: (file: string) => (loaded: number, total: number) => void): Promise<Profile> {
  let work = profiles.get(voice);
  if (!work) {
    work = Promise.all(Object.entries(EIGENE_STIMMEN[voice].mix).map(async ([name, weight]) => ({
      style: await cachedFile(styleFile(name as Grundstimme), report?.(name)).then(r => r.json() as Promise<StyleJson>),
      weight: weight ?? 0,
    }))).then(mixProfile);
    work.catch(() => profiles.delete(voice));
    profiles.set(voice, work);
  }
  return work;
}

export async function jamesDownload(voice: EigeneStimme, onProgress?: (part: number) => void): Promise<void> {
  await Promise.all([load(onProgress, voice), profile(voice)]);
  jamesIdle();
}

async function speakChunk(m: Loaded, voice: Profile, text: string, speed: number): Promise<Float32Array> {
  const { ort } = m;
  const ids = textIds(modelText(text), m.indexer);
  if (ids.length < 10) throw new Error("Kein sprechbarer Text.");
  const idTensor = new ort.Tensor("int64", BigInt64Array.from(ids, id => BigInt(id)), [1, ids.length]);
  const textMask = new ort.Tensor("float32", new Float32Array(ids.length).fill(1), [1, 1, ids.length]);
  const styleTtl = new ort.Tensor("float32", voice.ttl, voice.ttlDims);
  const styleDp = new ort.Tensor("float32", voice.dp, voice.dpDims);
  const { duration } = await m.dp.run({ text_ids: idTensor, style_dp: styleDp, text_mask: textMask });
  const seconds = Math.max(0.2, Number((duration.data as Float32Array)[0]) / speed);
  const { text_emb: textEmb } = await m.encoder.run({ text_ids: idTensor, style_ttl: styleTtl, text_mask: textMask });
  const frames = Math.max(1, Math.ceil(Math.floor(seconds * m.sampleRate) / m.chunkSize));
  let latent = seededNoise(m.latentDim * frames);
  const latentMask = new ort.Tensor("float32", new Float32Array(frames).fill(1), [1, 1, frames]);
  const total = new ort.Tensor("float32", Float32Array.of(m.steps), [1]);
  for (let step = 0; step < m.steps; step++) {
    const result = await m.estimator.run({
      noisy_latent: new ort.Tensor("float32", latent, [1, m.latentDim, frames]),
      text_emb: textEmb, style_ttl: styleTtl, latent_mask: latentMask, text_mask: textMask,
      current_step: new ort.Tensor("float32", Float32Array.of(step), [1]), total_step: total,
    });
    latent = Float32Array.from(result.denoised_latent.data as Float32Array);
  }
  const { wav_tts: wav } = await m.vocoder.run({ latent: new ort.Tensor("float32", latent, [1, m.latentDim, frames]) });
  const samples = wav.data as Float32Array;
  // Nur die vorhergesagte Sprechdauer behalten; dahinter liegt höchstens Rauschen.
  return samples.slice(0, Math.min(samples.length, Math.ceil(seconds * m.sampleRate) + Math.round(m.sampleRate * 0.05)));
}

let queue: Promise<unknown> = Promise.resolve();
/** Nach drei Minuten ohne Vorlesen kommen die vier Stimmmodelle aus dem Speicher. */
const jamesIdle = releaseWhenIdle(3 * 60_000, () => {
  queue = queue.then(async () => {
    const current = loading;
    loading = null;
    await current?.then(m => Promise.all([m.dp, m.encoder, m.estimator, m.vocoder].map(s => s.release()))).catch(() => {});
  });
});

type Spoken = { samples: Float32Array; sampleRate: number };

/** Deutsche Aussprache, Abschnitte, Klang und Pausen: gleich, egal ob das Fenster oder der Rust-Kern rechnet. */
async function compose(text: string, speed: number, say: (chunk: string, speed: number) => Promise<Spoken>): Promise<{ parts: Float32Array[]; pauses: number[]; sampleRate: number }> {
  const chunks = speechChunks(deutscheAussprache(text));
  if (!chunks.length) throw new Error("Kein sprechbarer Text.");
  const parts: Float32Array[] = [];
  let sampleRate = 44100;
  for (const chunk of chunks) {
    const spoken = await say(chunk, phraseSpeed(chunk, speed));
    sampleRate = spoken.sampleRate;
    parts.push(voiceTone(spoken.samples, sampleRate));
  }
  return { parts, pauses: chunks.map(chunk => pauseAfter(chunk) * breath(chunk) * Math.sqrt(JAMES_SPEED / speed)), sampleRate };
}

const modelSpeed = (rate: number) => Math.min(1.6, Math.max(0.7, JAMES_SPEED * (Number.isFinite(rate) && rate > 0 ? rate : 1)));

/** Antwort des Rust-Kerns: Abtastrate (u32), danach die Samples (f32), Little Endian. */
export function nativeAudio(data: ArrayBuffer): Spoken {
  if (data.byteLength < 8 || data.byteLength % 4) throw new Error("Die native Stimme lieferte keine Audiodaten.");
  return { sampleRate: new DataView(data).getUint32(0, true), samples: new Float32Array(data, 4) };
}

/** Wie `jamesSynthesize`, nur rechnet `speak` (der Rust-Kern) die Audiodaten je Abschnitt. */
export async function jamesNativeSynthesize(text: string, rate: number, speak: (text: string, speed: number, fine: boolean) => Promise<ArrayBuffer>, ahead: () => number = () => 0): Promise<Blob> {
  // Alles ab hier muss fertig sein, bevor der schon fertige Ton endet: also für den ganzen Text entscheiden.
  const fine = canBeFine(text, ahead());
  const { parts, pauses, sampleRate } = await compose(text, modelSpeed(rate), async (chunk, speed) => {
    const start = performance.now();
    const audio = nativeAudio(await speak(modelText(chunk), speed, fine));
    measured(chunk, performance.now() - start, fine);
    return audio;
  });
  return polishedWav(parts, sampleRate, pauses);
}

/** Spricht einen deutschen Text und liefert die Abschnitte samt Pause nach jedem Abschnitt. */
export function jamesSamples(text: string, voice: EigeneStimme, speed = JAMES_SPEED): Promise<{ parts: Float32Array[]; pauses: number[]; sampleRate: number }> {
  const run = async () => {
    const [m, style] = await Promise.all([load(undefined, voice), profile(voice)]);
    return compose(text, speed, async (chunk, tempo) => ({ samples: await speakChunk(m, style, chunk, tempo), sampleRate: m.sampleRate }));
  };
  const result = queue.then(run, run);
  queue = result.catch(() => {});
  void result.finally(jamesIdle).catch(() => {});
  return result;
}

/** WAV-Audio. `rate` = Sprechtempo der Einstellungen; das Modell spricht selbst schneller oder langsamer. */
export async function jamesSynthesize(text: string, voice: EigeneStimme, rate = 1): Promise<Blob> {
  const { parts, pauses, sampleRate } = await jamesSamples(text, voice, modelSpeed(rate));
  return polishedWav(parts, sampleRate, pauses);
}

export function jamesWarmUp(voice: EigeneStimme): void {
  void jamesSamples("Hallo.", voice).catch(() => {});
}
