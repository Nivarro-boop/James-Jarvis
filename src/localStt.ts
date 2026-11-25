// Lokale Spracherkennung (Whisper) im App-Fenster. Die Aufnahme verlässt den PC nicht;
// nur das Modell wird einmal von Hugging Face geladen und danach aus dem Cache genommen.
// Mit Grafikkarte (WebGPU) läuft das genauere Modell, sonst das kleinere auf der CPU.

/** Erkennung auf diesem PC statt bei OpenAI. */
export const LOCAL_TRANSCRIPTION = "local";

type Transcriber = (audio: Float32Array, options: Record<string, unknown>) => Promise<{ text: string } | { text: string }[]>;

let loading: Promise<Transcriber> | null = null;

export async function hasGpu(): Promise<boolean> {
  try { return !!(await (navigator as unknown as { gpu?: { requestAdapter(): Promise<unknown> } }).gpu?.requestAdapter()); }
  catch { return false; }
}

/** transformers.js mit der mitgelieferten Rechenbibliothek statt eines fremden CDN. Es ist dieselbe Datei wie für die
 *  Stimme Martin (beide nutzen onnxruntime-web/webgpu), damit die App sie nur einmal enthält. */
export async function transformersRuntime() {
  // ?url erst hier laden: Die Node-Tests importieren dieses Modul ohne Vite.
  const [module, { default: wasm }] = await Promise.all([
    import("@huggingface/transformers"),
    import("onnxruntime-web/ort-wasm-simd-threaded.asyncify.wasm?url"),
  ]);
  module.env.allowLocalModels = false;
  const onnx = module.env.backends.onnx as { wasm?: { wasmPaths?: unknown } };
  if (onnx.wasm) onnx.wasm.wasmPaths = { wasm };
  return module;
}

/** Fortschritt über alle Dateien eines Downloads, 0 bis 1. */
export function progressTracker(onProgress?: (part: number) => void) {
  const files = new Map<string, [number, number]>();
  return (event: { status?: string; file?: string; loaded?: number; total?: number }) => {
    if (event.status !== "progress" || !event.file || !event.total) return;
    files.set(event.file, [event.loaded ?? 0, event.total]);
    let loaded = 0, total = 0;
    for (const [l, t] of files.values()) { loaded += l; total += t; }
    onProgress?.(Math.min(1, loaded / total));
  };
}

/** Lädt das Erkennungsmodell einmal. `onProgress` erhält 0 bis 1 während des ersten Downloads. */
export function loadLocalStt(onProgress?: (part: number) => void): Promise<Transcriber> {
  if (!loading) loading = (async () => {
    const { pipeline } = await transformersRuntime();
    const gpu = await hasGpu();
    const run = await pipeline("automatic-speech-recognition", gpu ? "onnx-community/whisper-small" : "onnx-community/whisper-base", {
      device: gpu ? "webgpu" : "wasm",
      dtype: gpu ? { encoder_model: "fp32", decoder_model_merged: "q4" } : "q8",
      progress_callback: progressTracker(onProgress),
    });
    return run as unknown as Transcriber;
  })().catch(error => { loading = null; throw error; });
  return loading;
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

/** Whisper erfindet bei Stille gern Abspanntexte; solche Ergebnisse gelten als leer. */
export function cleanTranscript(text: string): string {
  const trimmed = text.replace(/\s+/g, " ").trim();
  if (/^(?:(?:danke|vielen dank) f(?:ü|ue)rs? zu(?:schauen|sehen|hören)|(?:www\.)?amara\.org)[.!…]*$/i.test(trimmed)) return "";
  if (/^untertitel (?:im auftrag (?:des|der) (?:zdf|ard|swr|ndr|wdr)|(?:der|von) amara(?:\.org)?(?:-community)?)(?:,? \d{4})?[.!…]*$/i.test(trimmed)) return "";
  if (/^[\s.,!?…*()[\]-]*$/.test(trimmed)) return "";
  return trimmed;
}

export async function transcribeLocally(blob: Blob): Promise<string> {
  const [run, audio] = await Promise.all([loadLocalStt(), decode(blob)]);
  // The recorder allows 45 seconds. Whisper processes 30-second windows.
  const result = await run(audio, { language: "german", task: "transcribe", chunk_length_s: 30, stride_length_s: 5 });
  return cleanTranscript((Array.isArray(result) ? result[0]?.text : result.text) ?? "");
}

/** Kann James zuhören? Lokal braucht es keinen Schlüssel, OpenAI schon. */
export function canListen(settings: { mic_enabled?: boolean; transcription_model?: string }, secrets: Record<string, boolean>): boolean {
  return !!settings.mic_enabled && (settings.transcription_model === LOCAL_TRANSCRIPTION || !!secrets.openai);
}
