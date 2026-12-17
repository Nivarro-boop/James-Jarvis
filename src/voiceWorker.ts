import { recognizeMini } from "./miniSpeech";
// Rechnet Spracherkennung und lokale Stimmen außerhalb des Fensters. voiceHost.ts startet diesen Worker bei Bedarf
// und beendet ihn nach einer Pause: Erst dann gibt WebView2 den Speicher der Modelle an Windows zurück
// (WebAssembly-Speicher wächst nur und schrumpft nie, solange die Seite lebt).

import { loadLocalStt, recognize, setVoiceGpu } from "./localStt";
import { localVoiceDownload, localVoiceSynthesize } from "./localTts";
import type { LocalVoice } from "./voiceChoice";

export type VoiceRequest = { id: number; op: string; args: unknown[] };
export type VoiceReply = { id: number; result?: unknown; error?: string; progress?: number };

const scope = self as unknown as {
  onmessage: ((event: MessageEvent<VoiceRequest>) => void) | null;
  postMessage(message: VoiceReply): void;
};

const progress = (id: number) => (part: number) => scope.postMessage({ id, progress: part });

async function handle({ id, op, args }: VoiceRequest): Promise<unknown> {
  switch (op) {
    case "gpu": setVoiceGpu(args[0] === true); return undefined;
    case "stt.load": await loadLocalStt(progress(id)); return undefined;
    case "mini.recognize": return recognizeMini(args[0] as Float32Array);
    case "stt.recognize": return recognize(args[0] as Float32Array);
    case "tts.download": await localVoiceDownload(args[0] as LocalVoice, progress(id)); return undefined;
    case "tts.synthesize": return localVoiceSynthesize(args[0] as string, args[1] as LocalVoice, args[2] as number);
    // Aufwärmen: Modell laden und einen kurzen Satz rechnen, damit die erste Antwort schnell klingt.
    case "tts.warm": await localVoiceSynthesize("Hallo.", args[0] as LocalVoice, 1); return undefined;
    default: throw new Error(`Unbekannte Aufgabe: ${op}`);
  }
}

scope.onmessage = event => {
  const { id } = event.data;
  handle(event.data).then(
    result => scope.postMessage({ id, result }),
    error => scope.postMessage({ id, error: error instanceof Error ? error.message : String(error) }),
  );
};
