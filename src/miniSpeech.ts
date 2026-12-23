import { cleanTranscript, transformersRuntime } from "./localStt";

// Eigener Worker, damit die lokale Konfiguration unabhängig von den Chat-Stimmen bleibt.
async function openRecognizer() {
  const { env, pipeline } = await transformersRuntime();
  env.localModelPath = "/mini-voice/";
  env.allowLocalModels = true;
  env.allowRemoteModels = false;
  env.useBrowserCache = false;
  return pipeline("automatic-speech-recognition", "whisper-tiny", {
    device: "wasm", dtype: "q8", local_files_only: true,
  });
}

let loading: ReturnType<typeof openRecognizer> | undefined;
export async function recognizeMini(audio: Float32Array): Promise<string> {
  const run = await (loading ??= openRecognizer().catch(error => {
    loading = undefined;
    throw error;
  }));
  const result = await run(audio, { language: "german", task: "transcribe", chunk_length_s: 30, stride_length_s: 5 });
  return cleanTranscript((Array.isArray(result) ? result[0]?.text : result.text) ?? "");
}
