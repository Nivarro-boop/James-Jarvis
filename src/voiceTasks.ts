// Die Aufgaben des Sprach-Workers: Spracherkennung und lokale Stimmen. Sie laufen normalerweise im Worker
// (voiceWorker.ts). Lässt sich der Worker nicht starten oder hängt er, rechnet voiceHost.ts sie im Fenster.

import { loadLocalStt, recognize, setVoiceGpu } from "./localStt";
import { localVoiceDownload, localVoiceSynthesize } from "./localTts";
import type { LocalVoice } from "./voiceChoice";
import { recognizeMini } from "./miniSpeech";

export async function runVoiceTask(op: string, args: unknown[], progress?: (part: number) => void): Promise<unknown> {
  switch (op) {
    case "gpu": setVoiceGpu(args[0] === true); return undefined;
    case "stt.load": await loadLocalStt(progress); return undefined;
    case "mini.recognize": return recognizeMini(args[0] as Float32Array);
    // Erst laden (mit Fortschritt, falls das Modell noch heruntergeladen wird), dann erkennen.
    case "stt.recognize": await loadLocalStt(progress); return recognize(args[0] as Float32Array);
    case "tts.download": await localVoiceDownload(args[0] as LocalVoice, progress); return undefined;
    case "tts.synthesize": return localVoiceSynthesize(args[0] as string, args[1] as LocalVoice, args[2] as number);
    // Aufwärmen: Modell laden und einen kurzen Satz rechnen, damit die erste Antwort schnell klingt.
    case "tts.warm": await localVoiceSynthesize("Hallo.", args[0] as LocalVoice, 1); return undefined;
    default: throw new Error(`Unbekannte Aufgabe: ${op}`);
  }
}
