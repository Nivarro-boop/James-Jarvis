// Kopiert die WASM-Dateien der lokalen Stimme (Piper) nach public/voice, damit die App
// sie selbst ausliefert und zur Laufzeit keinen Code von fremden Servern lädt.
import { copyFileSync, existsSync, mkdirSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const target = join(root, "public", "voice");
const files = [
  ["node_modules/@diffusionstudio/piper-wasm/build/piper_phonemize.wasm", "piper_phonemize.wasm"],
  ["node_modules/@diffusionstudio/piper-wasm/build/piper_phonemize.data", "piper_phonemize.data"],
];

mkdirSync(target, { recursive: true });
for (const [from, name] of files) {
  const source = join(root, from);
  if (!existsSync(source)) {
    console.error(`Fehlt: ${from}. Bitte "npm ci" ausführen.`);
    process.exit(1);
  }
  const out = join(target, name);
  if (existsSync(out) && statSync(out).size === statSync(source).size) continue;
  copyFileSync(source, out);
}
