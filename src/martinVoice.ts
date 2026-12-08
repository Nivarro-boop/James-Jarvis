// Stimme „Martin“: deutsches Kokoro-Modell (kikiri-german-martin, ONNX-Export von Godelaune).
// Eigene Ablaufsteuerung mit ONNX Runtime: mit Grafikkarte über WebGPU, sonst auf der CPU.
// Kein Text verlässt den PC; Modell und Stimmprofil werden einmal von Hugging Face geladen.

import { espeakIpa } from "./piperVoice";
import { kokoroVocab } from "./canoraVoice";
import { hasGpu, releaseWhenIdle } from "./localStt";
import { kokoroPhonemes, pauseAfter, phonemeChunks, polishedWav } from "./kokoroText";

const REPO = "Godelaune/Kokoro-82M-ONNX-German-Martin";
/** Feste Modellversion: ein späterer Upload ändert die Stimme nicht unbemerkt. */
const REVISION = "a1cba7fbf0e72fbae38f0a3a48ce0dc8e6077804";
const MODEL_FILE = "kokoro-martin.onnx";
const VOICE_FILE = "voices-martin.npz";
const STYLE_SIZE = 256;
const CACHE = "james-martin";
/** Empfohlenes Tempo laut Modellkarte. */
export const MARTIN_SPEED = 1.125;

const fileUrl = (file: string) => `https://huggingface.co/${REPO}/resolve/${REVISION}/${file}`;

/** Lädt eine Datei mit Fortschritt in den App-Cache, falls sie dort noch fehlt. */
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

export async function martinStored(): Promise<boolean> {
  try {
    const store = await caches.open(CACHE);
    return !!(await store.match(fileUrl(MODEL_FILE))) && !!(await store.match(fileUrl(VOICE_FILE)));
  } catch { return false; }
}

export async function martinRemove(): Promise<void> {
  loading = null;
  await caches.delete(CACHE).catch(() => false);
}

/** Erstes Float32-Feld aus einer NumPy-Zip-Datei (.npz), gespeichert oder komprimiert. */
export async function readNpz(buffer: ArrayBuffer): Promise<Float32Array> {
  const view = new DataView(buffer);
  if (view.getUint32(0, true) !== 0x04034b50) throw new Error("Das Stimmprofil ist kein gültiges Archiv.");
  const method = view.getUint16(8, true);
  let size = view.getUint32(18, true);
  const nameLength = view.getUint16(26, true);
  const extraLength = view.getUint16(28, true);
  const start = 30 + nameLength + extraLength;
  // Bei Streaming-Archiven steht die Größe erst im zentralen Verzeichnis.
  if (size === 0 || size === 0xffffffff) size = buffer.byteLength - start;
  let data = new Uint8Array(buffer, start, Math.min(size, buffer.byteLength - start));
  if (method === 8) {
    const stream = new Blob([data as BlobPart]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
    data = new Uint8Array(await new Response(stream).arrayBuffer());
  } else if (method !== 0) throw new Error("Das Stimmprofil nutzt eine unbekannte Kompression.");
  // .npy: Kennung, Version, Kopflänge, Kopf (Python-Dict), danach die Werte.
  if (data[0] !== 0x93 || String.fromCharCode(...data.slice(1, 6)) !== "NUMPY") throw new Error("Das Stimmprofil ist ungültig.");
  const npy = new DataView(data.buffer, data.byteOffset, data.byteLength);
  const headerLength = data[6] === 1 ? npy.getUint16(8, true) : npy.getUint32(8, true);
  const offset = (data[6] === 1 ? 10 : 12) + headerLength;
  const header = new TextDecoder().decode(data.slice(offset - headerLength, offset));
  if (!header.includes("<f4")) throw new Error("Das Stimmprofil hat ein unbekanntes Zahlenformat.");
  const values = data.slice(offset);
  return new Float32Array(values.buffer, values.byteOffset, Math.floor(values.byteLength / 4));
}

type Ort = typeof import("onnxruntime-web/webgpu");
type Loaded = { ort: Ort; session: import("onnxruntime-web/webgpu").InferenceSession; style: Float32Array; vocab: Record<string, number> };
let loading: Promise<Loaded> | null = null;
/** Nach drei Minuten ohne Vorlesen kommt das Stimmmodell aus dem Speicher; es lädt beim nächsten Mal neu. */
const martinIdle = releaseWhenIdle(3 * 60_000, () => {
  queue = queue.then(async () => {
    const current = loading;
    loading = null;
    await current?.then(l => l.session.release()).catch(() => {});
  });
});

function load(onProgress?: (part: number) => void): Promise<Loaded> {
  if (!loading) loading = (async () => {
    const sizes = new Map<string, [number, number]>();
    const report = (file: string) => (loaded: number, total: number) => {
      sizes.set(file, [loaded, total]);
      let l = 0, t = 0;
      for (const [a, b] of sizes.values()) { l += a; t += b; }
      if (t) onProgress?.(Math.min(1, l / t));
    };
    const [model, voice, vocab, gpu, module] = await Promise.all([
      cachedFile(MODEL_FILE, report(MODEL_FILE)).then(r => r.arrayBuffer()),
      cachedFile(VOICE_FILE, report(VOICE_FILE)).then(r => r.arrayBuffer()),
      kokoroVocab(),
      hasGpu(),
      import("onnxruntime-web/webgpu"),
    ]);
    const ort = ((module as unknown as { default?: Ort }).default ?? module) as Ort;
    const style = await readNpz(voice);
    if (style.length < 510 * STYLE_SIZE) throw new Error("Das Stimmprofil ist unvollständig.");
    const session = await ort.InferenceSession.create(new Uint8Array(model), {
      executionProviders: gpu ? ["webgpu", "wasm"] : ["wasm"],
      graphOptimizationLevel: "all",
    });
    return { ort, session, style, vocab };
  })().catch(error => { loading = null; throw error; });
  return loading;
}

export async function martinDownload(onProgress?: (part: number) => void): Promise<void> {
  await load(onProgress);
  martinIdle();
}

let queue: Promise<unknown> = Promise.resolve();

/** Spricht einen Text und liefert die Abschnitte als 24-kHz-Samples samt Pause nach jedem Abschnitt. */
export function martinSamples(text: string, speed = MARTIN_SPEED): Promise<{ parts: Float32Array[]; pauses: number[] }> {
  const run = async () => {
    const [{ ort, session, style, vocab }, ipa] = await Promise.all([load(), espeakIpa(text)]);
    const chunks = phonemeChunks(kokoroPhonemes(ipa, vocab));
    if (!chunks.length) throw new Error("Kein sprechbarer Text.");
    // Ältere Kokoro-Exporte nennen die Eingabe "tokens", neuere "input_ids".
    const idsName = session.inputNames.includes("tokens") ? "tokens" : "input_ids";
    const parts: Float32Array[] = [];
    for (const chunk of chunks) {
      const ids = [0, ...[...chunk].map(ch => vocab[ch]), 0];
      const row = Math.min(Math.max(ids.length - 2, 0), 509) * STYLE_SIZE;
      const result = await session.run({
        [idsName]: new ort.Tensor("int64", BigInt64Array.from(ids, id => BigInt(id)), [1, ids.length]),
        style: new ort.Tensor("float32", style.slice(row, row + STYLE_SIZE), [1, STYLE_SIZE]),
        speed: new ort.Tensor("float32", Float32Array.of(speed), [1]),
      });
      parts.push(result[session.outputNames[0]].data as Float32Array);
    }
    return { parts, pauses: chunks.map(pauseAfter) };
  };
  const result = queue.then(run, run);
  queue = result.catch(() => {});
  void result.finally(martinIdle).catch(() => {});
  return result;
}

/** Spricht einen Text und liefert WAV-Audio. `rate` = Sprechtempo der Einstellungen; das Modell selbst
 * spricht schneller oder langsamer, statt die Aufnahme zu beschleunigen (klingt natürlicher). */
export async function martinSynthesize(text: string, rate = 1): Promise<Blob> {
  const speed = Math.min(2, Math.max(0.6, MARTIN_SPEED * (Number.isFinite(rate) && rate > 0 ? rate : 1)));
  const { parts, pauses } = await martinSamples(text, speed);
  return polishedWav(parts, 24000, pauses);
}

export function martinWarmUp(): void {
  void martinSamples("Hallo.").catch(() => {});
}
