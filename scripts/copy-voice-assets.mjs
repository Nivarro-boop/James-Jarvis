// Kopiert die WASM-Dateien der lokalen Stimme (Piper) und Spracherkennung nach public/, damit die App
// sie selbst ausliefert und zur Laufzeit keinen Code von fremden Servern lädt.
import { copyFileSync, existsSync, mkdirSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const ort = "node_modules/@huggingface/transformers/node_modules/onnxruntime-web/dist";
// Die Rechenbibliothek der lokalen Spracherkennung (Whisper) gehört zur App, nicht zu einem CDN.
const files = [
  ["node_modules/@diffusionstudio/piper-wasm/build/piper_phonemize.wasm", "voice/piper_phonemize.wasm"],
  ["node_modules/@diffusionstudio/piper-wasm/build/piper_phonemize.data", "voice/piper_phonemize.data"],
  [`${ort}/ort-wasm-simd-threaded.asyncify.mjs`, "whisper/ort-wasm-simd-threaded.asyncify.mjs"],
  [`${ort}/ort-wasm-simd-threaded.asyncify.wasm`, "whisper/ort-wasm-simd-threaded.asyncify.wasm"],
];

for (const [from, name] of files) {
  const source = join(root, from);
  if (!existsSync(source)) {
    console.error(`Fehlt: ${from}. Bitte "npm ci" ausführen.`);
    process.exit(1);
  }
  const out = join(root, "public", name);
  mkdirSync(dirname(out), { recursive: true });
  if (existsSync(out) && statSync(out).size === statSync(source).size) continue;
  copyFileSync(source, out);
}
