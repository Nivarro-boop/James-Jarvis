import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

// Cross-Origin-Isolation erlaubt der lokalen Stimme mehrere Rechenkerne (SharedArrayBuffer).
// Dieselben Header setzt tauri.conf.json für die fertige App.
const isolation = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
};

// Die Lautschrift (espeak-ng als WebAssembly) liegt in piper-tts-web als eigener Baustein,
// den das Paket nicht exportiert. Der Alias zeigt auf genau diese Datei.
const piperDist = fileURLToPath(new URL("./node_modules/@mintplex-labs/piper-tts-web/dist/", import.meta.url));
const phonemizer = readdirSync(piperDist).find(name => /^piper-[\w-]+\.js$/.test(name) && name !== "piper-tts-web.js");
if (!phonemizer) throw new Error("piper-tts-web: Lautschrift-Baustein fehlt. Bitte npm ci ausführen.");

// Tauri erwartet einen festen Port; der Rust-Kern lädt im Dev-Modus von hier.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
      "piper-phonemize": piperDist + phonemizer,
    },
  },
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    headers: isolation,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  preview: { port: 1421, strictPort: true, host: "127.0.0.1", headers: isolation },
  build: { target: "es2022", outDir: "dist" },
  // Der Sprach-Worker lädt Modelle und Rechenbibliotheken nachträglich; das geht nur als ES-Modul.
  worker: { format: "es" },
});
