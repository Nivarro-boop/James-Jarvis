// Nur beim Bauen. Das fertige Programm spricht mit keinem Modellserver.
// Die Lizenz zu den gebündelten Gewichten liegt in public/licenses/.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const dir = fileURLToPath(new URL("../public/mini-voice/whisper-tiny/", import.meta.url));
const revision = "ff4177021cc41f7db950912b73ea4fdf7d01d8e7";
const assets = {
  "config.json": "46aeea0a406afbeb563fc8e59ca10609203df4299af6a83f73752fef369efd2d",
  "generation_config.json": "f5c67e5a4f7102f8cb4d058bc95da276bbc19eeec997267c3bb0f25ef68facd1",
  "preprocessor_config.json": "a6a76d28c93edb273669eb9e0b0636a2bddbb1272c3261e47b7ca6dfdbac1b8d",
  "tokenizer.json": "27fc476bfe7f17299480be2273fc0608e4d5a99aba2ab5dec5374b4482d1a566",
  "tokenizer_config.json": "2a4c4281cf9f51ac6ccc406fdc711a087afe6530f671fa7b80953edc498275ce",
  "onnx/encoder_model_quantized.onnx": "2af4a414ca47aa30f61246017e5fe82b0a8d229281d1255ba666a2a7f6b84d19",
  "onnx/decoder_model_merged_quantized.onnx": "25e807a962b6349356d0ea5d0dfe530b7e5bf0e2a484aeca0359d03143faddd3",
};
const hash = path => createHash("sha256").update(readFileSync(path)).digest("hex");
for (const [file, digest] of Object.entries(assets)) {
  const path = join(dir, file);
  if (existsSync(path) && hash(path) === digest) continue;
  mkdirSync(dirname(path), { recursive: true });
  const part = path + ".part";
  try {
    execFileSync("curl", ["-fsSL", "--proto", "=https", "--retry", "3", "--max-time", "180",
      "-o", part, `https://huggingface.co/onnx-community/whisper-tiny/resolve/${revision}/${file}`]);
    if (hash(part) !== digest) throw new Error("Falsche Prüfsumme für " + file);
    renameSync(part, path);
  } finally { rmSync(part, { force: true }); }
}
