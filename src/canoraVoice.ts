// Natürlichere deutsche Stimmen (Canora German: Lena und Jonas, Kokoro-Architektur).
// Läuft wie die Spracherkennung im App-Fenster, mit Grafikkarte über WebGPU. Kein Text verlässt
// den PC; nur Modell und Stimmprofil werden einmal von Hugging Face geladen.
//
// Die Lautschrift kommt von espeak-ng (dasselbe WebAssembly wie bei Piper) und wird wie im
// Lautschrift-Modul des Modells auf die Kokoro-Zeichen abgebildet.

import { espeakIpa } from "./piperVoice";
import { hasGpu, progressTracker, transformersRuntime } from "./localStt";
import { kokoroPhonemes, pauseAfter, phonemeChunks, polishedWav } from "./kokoroText";

const REPO = "empiriolabsai/canora-german";
/** Feste Modellversion: ein späterer Upload ändert die Stimme nicht unbemerkt. */
const REVISION = "79ea6b0b07126a37c4983ea082e5af2a329c9039";
const SAMPLE_RATE = 24000;
const STYLE_SIZE = 256;

export const CANORA_VOICES = {
  jonas: { label: "Jonas" },
  lena: { label: "Lena" },
} as const;
export type CanoraVoice = keyof typeof CANORA_VOICES;

const fileUrl = (file: string) => `https://huggingface.co/${REPO}/resolve/${REVISION}/${file}`;
const MODEL_FILE = "onnx/model.onnx";
const CACHE = "james-canora";

async function cache(): Promise<Cache> { return caches.open(CACHE); }

/** Kleine Dateien (Wortschatz, Stimmprofil) selbst zwischenspeichern. */
async function cachedFile(file: string): Promise<Response> {
  const store = await cache();
  const hit = await store.match(fileUrl(file));
  if (hit) return hit;
  const response = await fetch(fileUrl(file));
  if (!response.ok) throw new Error(`Download fehlgeschlagen (HTTP ${response.status}).`);
  await store.put(fileUrl(file), response.clone());
  return response;
}

/** Liegen Modell und Stimmprofil vollständig auf dem PC? */
export async function canoraStored(voice: CanoraVoice): Promise<boolean> {
  try {
    const model = await (await caches.open("transformers-cache")).match(fileUrl(MODEL_FILE));
    const store = await cache();
    return !!model && !!(await store.match(fileUrl(`voices/${voice}.bin`))) && !!(await store.match(fileUrl("config.json")));
  } catch { return false; }
}

type Loaded = {
  model: (inputs: Record<string, unknown>) => Promise<{ waveform: { data: Float32Array } }>;
  Tensor: new (type: string, data: unknown, dims: number[]) => unknown;
  vocab: Record<string, number>;
};
let loading: Promise<Loaded> | null = null;
const styles = new Map<CanoraVoice, Promise<Float32Array>>();

/** Kokoro-Lautschrift-Wortschatz (bei allen Kokoro-Modellen gleich). */
export async function kokoroVocab(): Promise<Record<string, number>> {
  const config = await (await cachedFile("config.json")).json() as { vocab?: Record<string, number> };
  if (!config.vocab) throw new Error("Die Stimme hat keinen gültigen Lautschrift-Wortschatz.");
  return config.vocab;
}

function loadModel(onProgress?: (part: number) => void): Promise<Loaded> {
  if (!loading) loading = (async () => {
    const { StyleTextToSpeech2Model, Tensor } = await transformersRuntime();
    const vocab = await kokoroVocab();
    const gpu = await hasGpu();
    const model = await StyleTextToSpeech2Model.from_pretrained(REPO, {
      revision: REVISION,
      dtype: "fp32",
      device: gpu ? "webgpu" : "wasm",
      progress_callback: progressTracker(onProgress),
    });
    return { model: model as unknown as Loaded["model"], Tensor: Tensor as unknown as Loaded["Tensor"], vocab };
  })().catch(error => { loading = null; throw error; });
  return loading;
}

function loadStyle(voice: CanoraVoice): Promise<Float32Array> {
  let style = styles.get(voice);
  if (!style) {
    style = cachedFile(`voices/${voice}.bin`).then(r => r.arrayBuffer()).then(buffer => {
      if (buffer.byteLength !== 510 * STYLE_SIZE * 4) throw new Error("Das Stimmprofil ist unvollständig.");
      return new Float32Array(buffer);
    });
    style.catch(() => styles.delete(voice));
    styles.set(voice, style);
  }
  return style;
}

/** Lädt Modell und Stimmprofil einmalig (rund 330 MB). `onProgress` erhält 0 bis 1. */
export async function canoraDownload(voice: CanoraVoice, onProgress?: (part: number) => void): Promise<void> {
  await Promise.all([loadModel(onProgress), loadStyle(voice)]);
}

export async function canoraRemove(voice: CanoraVoice): Promise<void> {
  styles.delete(voice);
  await (await cache()).delete(fileUrl(`voices/${voice}.bin`)).catch(() => false);
}

let queue: Promise<unknown> = Promise.resolve();

/** Spricht einen Text und liefert WAV-Audio. `speed` 1 ist normal; wie bei Martin auf 0,6 bis 2 begrenzt. */
export function canoraSynthesize(text: string, voice: CanoraVoice, rate = 1): Promise<Blob> {
  const speed = Math.min(2, Math.max(0.6, Number.isFinite(rate) && rate > 0 ? rate : 1));
  const run = async () => {
    const [{ model, Tensor, vocab }, style, ipa] = await Promise.all([loadModel(), loadStyle(voice), espeakIpa(text)]);
    const chunks = phonemeChunks(kokoroPhonemes(ipa, vocab));
    if (!chunks.length) throw new Error("Kein sprechbarer Text.");
    const parts: Float32Array[] = [];
    for (const chunk of chunks) {
      const ids = [0, ...[...chunk].map(ch => vocab[ch]), 0];
      const row = Math.min(Math.max(ids.length - 2, 0), 509) * STYLE_SIZE;
      const { waveform } = await model({
        input_ids: new Tensor("int64", BigInt64Array.from(ids, id => BigInt(id)), [1, ids.length]),
        style: new Tensor("float32", style.slice(row, row + STYLE_SIZE), [1, STYLE_SIZE]),
        speed: new Tensor("float32", Float32Array.of(speed), [1]),
      });
      parts.push(waveform.data);
    }
    return polishedWav(parts, SAMPLE_RATE, chunks.map(pauseAfter));
  };
  const result = queue.then(run, run);
  queue = result.catch(() => {});
  return result;
}

/** Lädt das Modell im Hintergrund, damit der erste Satz schneller kommt. */
export function canoraWarmUp(voice: CanoraVoice): void {
  void canoraSynthesize("Hallo.", voice).catch(() => {});
}
