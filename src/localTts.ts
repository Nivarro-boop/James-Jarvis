// Eine Schnittstelle für alle Stimmen, die auf diesem PC sprechen: Martin, Canora (Lena, Jonas) und Piper.

import { canoraDownload, canoraRemove, canoraStored, canoraSynthesize, canoraWarmUp, CANORA_VOICES, type CanoraVoice } from "./canoraVoice";
import { martinDownload, martinRemove, martinStored, martinSynthesize, martinWarmUp } from "./martinVoice";
import { piperDownload, piperRemove, piperStored, piperSynthesize, piperVoice, piperWarmUp } from "./piperVoice";
import type { LocalVoice } from "./voiceChoice";

const isCanora = (voice: LocalVoice): voice is CanoraVoice => voice in CANORA_VOICES;

/** true = die Stimme setzt das Sprechtempo selbst um; abgespielt wird dann in normaler Geschwindigkeit. */
export const nativeRate = (voice: LocalVoice) => voice === "martin";
export const localVoiceLabel = (voice: LocalVoice) => voice === "martin" ? "Martin" : isCanora(voice) ? CANORA_VOICES[voice].label : piperVoice(voice).label;
export const localVoiceStored = (voice: LocalVoice) => voice === "martin" ? martinStored() : isCanora(voice) ? canoraStored(voice) : piperStored(voice);
export const localVoiceDownload = (voice: LocalVoice, onProgress?: (part: number) => void) =>
  voice === "martin" ? martinDownload(onProgress) : isCanora(voice) ? canoraDownload(voice, onProgress) : piperDownload(voice, onProgress);
export const localVoiceRemove = (voice: LocalVoice) => voice === "martin" ? martinRemove() : isCanora(voice) ? canoraRemove(voice) : piperRemove(voice);
/** `rate` gilt nur für Martin; dort spricht das Modell selbst im gewünschten Tempo. */
export const localVoiceSynthesize = (text: string, voice: LocalVoice, rate = 1) =>
  voice === "martin" ? martinSynthesize(text, rate) : isCanora(voice) ? canoraSynthesize(text, voice) : piperSynthesize(text, voice);
export const localVoiceWarmUp = (voice: LocalVoice) => voice === "martin" ? martinWarmUp() : isCanora(voice) ? canoraWarmUp(voice) : piperWarmUp(voice);
