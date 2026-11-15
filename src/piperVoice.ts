// Lokale neuronale Stimme (Piper). Läuft als WebAssembly im Fenster: kein Text verlässt
// den Rechner. Nur das Stimmmodell wird einmal von Hugging Face geladen und im
// Speicher der App (OPFS) abgelegt.

import type { VoiceGender } from "./speech";

/** Deutsche Piper-Stimmen. Für Frauen gibt es nur Modelle in einfacher Qualität. */
export const PIPER_VOICES = {
  male: { id: "de_DE-thorsten-medium", label: "Thorsten (Mann)" },
  female: { id: "de_DE-kerstin-low", label: "Kerstin (Frau)" },
} as const;

export function piperVoice(gender: VoiceGender) {
  return gender === "female" ? PIPER_VOICES.female : PIPER_VOICES.male;
}

// onnxruntime-web bringt Lader und .wasm im Bündel der App mit (kein fremder Server);
// ohne Pfadangabe nutzt es genau diese Dateien.
const WASM_PATHS = {
  onnxWasm: undefined as unknown as string,
  piperData: "/voice/piper_phonemize.data",
  piperWasm: "/voice/piper_phonemize.wasm",
};

type Library = typeof import("@mintplex-labs/piper-tts-web");
let library: Promise<Library> | null = null;
function load(): Promise<Library> {
  if (!library) library = import("@mintplex-labs/piper-tts-web").catch((e) => { library = null; throw e; });
  return library;
}

/** Ist das Stimmmodell schon auf dem Rechner? */
export async function piperStored(gender: VoiceGender): Promise<boolean> {
  try { return (await (await load()).stored()).includes(piperVoice(gender).id); }
  catch { return false; }
}

/** Lädt das Stimmmodell (rund 60 MB). `onProgress` erhält 0 bis 1. */
export async function piperDownload(gender: VoiceGender, onProgress?: (part: number) => void): Promise<void> {
  const tts = await load();
  await tts.download(piperVoice(gender).id, (p) => { if (p.total) onProgress?.(p.loaded / p.total); });
  // download() schreibt im Hintergrund; warten, bis das Modell wirklich abgelegt ist.
  for (let i = 0; i < 100 && !(await piperStored(gender)); i++) await new Promise((r) => setTimeout(r, 200));
  if (!(await piperStored(gender))) throw new Error("Die Stimme konnte nicht gespeichert werden.");
}

export async function piperRemove(gender: VoiceGender): Promise<void> {
  const tts = await load();
  await tts.remove(piperVoice(gender).id);
  if (session?.id === piperVoice(gender).id) session = null;
}

let session: { id: string; ready: Promise<{ predict(text: string): Promise<Blob> }> } | null = null;
// Das Modell rechnet einen Satz nach dem anderen.
let queue: Promise<unknown> = Promise.resolve();

async function ensureSession(gender: VoiceGender) {
  const id = piperVoice(gender).id;
  if (!(await piperStored(gender))) throw new Error("Die lokale Stimme ist noch nicht heruntergeladen (Einstellungen → Sprache).");
  if (session?.id !== id) {
    const tts = await load();
    // Die Bibliothek merkt sich genau eine Sitzung; für eine andere Stimme neu anlegen.
    tts.TtsSession._instance = null;
    const ready = tts.TtsSession.create({ voiceId: id, wasmPaths: WASM_PATHS });
    session = { id, ready };
    ready.catch(() => { if (session?.ready === ready) session = null; });
  }
  return session!.ready;
}

function enqueue<T>(run: () => Promise<T>): Promise<T> {
  const result = queue.then(run, run);
  queue = result.catch(() => {});
  return result;
}

/** Spricht einen Text und liefert WAV-Audio. Setzt ein geladenes Modell voraus. */
export function piperSynthesize(text: string, gender: VoiceGender): Promise<Blob> {
  return enqueue(async () => (await ensureSession(gender)).predict(text));
}

/**
 * Lädt das Modell schon vor der ersten Antwort in den Speicher, damit der erste Satz
 * nicht mehrere Sekunden wartet. Ohne heruntergeladenes Modell passiert nichts.
 */
export function piperWarmUp(gender: VoiceGender): void {
  void enqueue(async () => { if (await piperStored(gender)) await ensureSession(gender); }).catch(() => {});
}
