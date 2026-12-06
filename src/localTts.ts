// Eine Schnittstelle für alle Stimmen, die auf diesem PC sprechen: James und Jana (eigene Stimmen),
// Martin, Canora (Lena, Jonas) und Piper.

import { canoraDownload, canoraRemove, canoraStored, canoraSynthesize, canoraWarmUp, CANORA_VOICES, type CanoraVoice } from "./canoraVoice";
import { EIGENE_STIMMEN, jamesDownload, jamesRemove, jamesStored, jamesSynthesize, jamesWarmUp, type EigeneStimme } from "./jamesVoice";
import { martinDownload, martinRemove, martinStored, martinSynthesize, martinWarmUp } from "./martinVoice";
import { piperDownload, piperRemove, piperStored, piperSynthesize, piperVoice, piperWarmUp } from "./piperVoice";
import type { LocalVoice } from "./voiceChoice";

const isCanora = (voice: LocalVoice): voice is CanoraVoice => voice in CANORA_VOICES;
const isEigen = (voice: LocalVoice): voice is EigeneStimme => voice in EIGENE_STIMMEN;

/** true = die Stimme setzt das Sprechtempo selbst um; abgespielt wird dann in normaler Geschwindigkeit. */
export const nativeRate = (voice: LocalVoice) => voice === "martin" || isCanora(voice) || isEigen(voice);
export const localVoiceLabel = (voice: LocalVoice) => isEigen(voice) ? EIGENE_STIMMEN[voice].label : voice === "martin" ? "Martin" : isCanora(voice) ? CANORA_VOICES[voice].label : piperVoice(voice).label;
export const localVoiceStored = (voice: LocalVoice) => isEigen(voice) ? jamesStored(voice) : voice === "martin" ? martinStored() : isCanora(voice) ? canoraStored(voice) : piperStored(voice);
export const localVoiceDownload = (voice: LocalVoice, onProgress?: (part: number) => void) =>
  isEigen(voice) ? jamesDownload(voice, onProgress) : voice === "martin" ? martinDownload(onProgress) : isCanora(voice) ? canoraDownload(voice, onProgress) : piperDownload(voice, onProgress);
export const localVoiceRemove = (voice: LocalVoice) => isEigen(voice) ? jamesRemove() : voice === "martin" ? martinRemove() : isCanora(voice) ? canoraRemove(voice) : piperRemove(voice);
/** Martin und Canora sprechen im Modelltempo. Bei Piper stellt die Wiedergabe das Tempo ein. */
export const localVoiceSynthesize = (text: string, voice: LocalVoice, rate = 1) =>
  isEigen(voice) ? jamesSynthesize(text, voice, rate) : voice === "martin" ? martinSynthesize(text, rate) : isCanora(voice) ? canoraSynthesize(text, voice, rate) : piperSynthesize(text, voice);
export const localVoiceWarmUp = (voice: LocalVoice) => isEigen(voice) ? jamesWarmUp(voice) : voice === "martin" ? martinWarmUp() : isCanora(voice) ? canoraWarmUp(voice) : piperWarmUp(voice);
