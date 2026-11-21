// Welche Stimme liest vor, und ab wann darf ein noch wachsender Antworttext vorgelesen werden?
// Reine Funktionen, damit sie ohne Fenster testbar sind.

import type { VoiceGender } from "./speech";

/** Die lokale Stimme Martin ist Standard. "auto" und fehlende Werte stammen aus älteren Einstellungen. */
export const DEFAULT_ENGINE = "martin";

export type LocalVoice = VoiceGender | "hd" | "jonas" | "lena" | "martin";

/** Lokales Stimmmodell für diese Einstellungen, oder null für Windows- bzw. OpenAI-Stimme. */
export function localVoice(settings: { tts_engine?: string; voice_gender?: string }): LocalVoice | null {
  const engine = settings.tts_engine || DEFAULT_ENGINE;
  if (engine === "martin" || engine === "auto") return "martin";
  if (engine === "canora") return settings.voice_gender === "female" ? "lena" : "jonas";
  if (engine === "piper_hd") return "hd";
  if (engine === "piper") return settings.voice_gender === "female" ? "female" : "male";
  return null;
}

/** Eine Auswahl im Stimmenmenü, abgebildet auf tts_engine und voice_gender. */
export const VOICE_CHOICES = [
  { id: "qwen_male", label: "Qwen3 Ryan · Grafikkarte, sehr natürlich, langsam", engine: "qwen", gender: "male" },
  { id: "qwen_female", label: "Qwen3 Serena · Grafikkarte, weiblich, langsam", engine: "qwen", gender: "female" },
  { id: "martin", label: "Martin · lokal, natürlich (Standard)", engine: "martin", gender: "male" },
  { id: "canora_male", label: "Jonas · lokal, natürlich", engine: "canora", gender: "male" },
  { id: "canora_female", label: "Lena · lokal, natürlich, weiblich", engine: "canora", gender: "female" },
  { id: "piper_hd", label: "Thorsten HD · lokal, älter", engine: "piper_hd", gender: "male" },
  { id: "piper_male", label: "Thorsten · lokal, schnell", engine: "piper", gender: "male" },
  { id: "piper_female", label: "Kerstin · lokal, weiblich, schnell", engine: "piper", gender: "female" },
  { id: "system", label: "Windows-Stimme", engine: "system", gender: "" },
  { id: "openai", label: "OpenAI-Stimme · kostenpflichtig", engine: "openai", gender: "" },
] as const;

export function voiceChoice(settings: { tts_engine?: string; voice_gender?: string }): string {
  const engine = settings.tts_engine || DEFAULT_ENGINE;
  if (engine === "qwen") return settings.voice_gender === "female" ? "qwen_female" : "qwen_male";
  if (engine === "martin" || engine === "auto") return "martin";
  if (engine === "canora") return settings.voice_gender === "female" ? "canora_female" : "canora_male";
  if (engine === "piper_hd") return "piper_hd";
  if (engine === "piper") return settings.voice_gender === "female" ? "piper_female" : "piper_male";
  if (engine === "openai") return "openai";
  return "system";
}

const ABBREVIATION = /(?:^|[\s(])(?:\d+|[a-zA-ZäöüÄÖÜ]|ca|bzw|usw|ggf|evtl|inkl|Nr|Dr|Std|Min|vs|etc|Mo|Di|Mi|Do|Fr|Sa|So)\.$/;

/**
 * Ende des Abschnitts, der schon vorgelesen werden kann: hinter dem letzten Satzende oder
 * Zeilenumbruch, nie innerhalb eines offenen Codeblocks. Liefert `from`, wenn noch nichts
 * vollständig ist.
 */
export function speakableEnd(text: string, from: number): number {
  let end = from;
  const boundary = /[.!?…:;](?=\s)|\n/g;
  boundary.lastIndex = from;
  for (let match = boundary.exec(text); match; match = boundary.exec(text)) {
    const cut = match.index + match[0].length;
    // "z. B.", "Nr." oder "21. November" sind kein Satzende.
    if (match[0] === "." && ABBREVIATION.test(text.slice(Math.max(0, cut - 8), cut))) continue;
    // Eine gerade Zahl von Zaunzeilen davor heißt: kein Codeblock ist offen.
    const fences = text.slice(0, cut).match(/^[ \t]*(?:`{3,}|~{3,})/gm)?.length ?? 0;
    if (fences % 2 === 0) end = cut;
  }
  return end;
}
