// Rechnet Spracherkennung und lokale Stimmen außerhalb des Fensters. voiceHost.ts startet diesen Worker bei Bedarf
// und beendet ihn nach einer Pause: Erst dann gibt WebView2 den Speicher der Modelle an Windows zurück
// (WebAssembly-Speicher wächst nur und schrumpft nie, solange die Seite lebt).

import { runVoiceTask } from "./voiceTasks";

export type VoiceRequest = { id: number; op: string; args: unknown[] };
export type VoiceReply = { id: number; result?: unknown; error?: string; progress?: number };

const scope = self as unknown as {
  onmessage: ((event: MessageEvent<VoiceRequest>) => void) | null;
  postMessage(message: VoiceReply): void;
};

scope.onmessage = event => {
  const { id, op, args } = event.data;
  runVoiceTask(op, args, part => scope.postMessage({ id, progress: part })).then(
    result => scope.postMessage({ id, result }),
    error => scope.postMessage({ id, error: error instanceof Error ? error.message : String(error) }),
  );
};
