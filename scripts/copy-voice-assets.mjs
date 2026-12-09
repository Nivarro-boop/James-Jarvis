// Kopiert die WASM-Dateien der Lautschrift (Piper) nach public/, damit die App sie selbst ausliefert und zur Laufzeit
// keinen Code von fremden Servern lädt. Die Rechenbibliothek der Spracherkennung bündelt Vite (siehe src/localStt.ts).
import { copyFileSync, existsSync, mkdirSync, rmSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const files = [
  ["node_modules/@diffusionstudio/piper-wasm/build/piper_phonemize.wasm", "voice/piper_phonemize.wasm"],
  ["node_modules/@diffusionstudio/piper-wasm/build/piper_phonemize.data", "voice/piper_phonemize.data"],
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

// Ältere Stände kopierten die Rechenbibliothek nach public/whisper; sie landete sonst doppelt in dist.
rmSync(join(root, "public", "whisper"), { recursive: true, force: true });
