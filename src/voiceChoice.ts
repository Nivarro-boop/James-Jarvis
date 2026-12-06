// Welche Stimme liest vor?
// Reine Funktionen, damit sie ohne Fenster testbar sind.

import type { VoiceGender } from "./speech";

/** Die eigene Stimme James ist Standard. "auto" und fehlende Werte stammen aus älteren Einstellungen. */
export const DEFAULT_ENGINE = "james";

export type LocalVoice = VoiceGender | "hd" | "jonas" | "lena" | "martin" | "james" | "jana";

/** Lokales Stimmmodell für diese Einstellungen, oder null für Windows- bzw. OpenAI-Stimme. */
export function localVoice(settings: { tts_engine?: string; voice_gender?: string }): LocalVoice | null {
  const engine = settings.tts_engine || DEFAULT_ENGINE;
  if (engine === "martin") return "martin";
  if (engine === "james" || engine === "auto") return settings.voice_gender === "female" ? "jana" : "james";
  if (engine === "canora") return settings.voice_gender === "female" ? "lena" : "jonas";
  if (engine === "piper_hd") return "hd";
  if (engine === "piper") return settings.voice_gender === "female" ? "female" : "male";
  return null;
}

/** Stimmen der Google-Sprachausgabe (Gemini), wie in src-tauri/src/google_tts.rs. */
export const GOOGLE_VOICES = ["Kore", "Charon", "Aoede", "Leda", "Puck", "Fenrir", "Orus", "Zephyr", "Sulafat", "Achird",
  "Algieba", "Despina", "Gacrux", "Iapetus", "Schedar", "Umbriel", "Vindemiatrix", "Sadaltager"] as const;

/** Eine Auswahl im Stimmenmenü, abgebildet auf tts_engine und voice_gender. */
export const VOICE_CHOICES = [
  { id: "james", label: "James · eigene deutsche Stimme, lokal (Standard)", engine: "james", gender: "male" },
  { id: "jana", label: "Jana · eigene deutsche Stimme, lokal, weiblich", engine: "james", gender: "female" },
  { id: "qwen_male", label: "Qwen3 Ryan · Grafikkarte, sehr natürlich, langsam", engine: "qwen", gender: "male" },
  { id: "qwen_female", label: "Qwen3 Serena · Grafikkarte, weiblich, langsam", engine: "qwen", gender: "female" },
  { id: "martin", label: "Martin · lokal, natürlich", engine: "martin", gender: "male" },
  { id: "canora_male", label: "Jonas · lokal, natürlich", engine: "canora", gender: "male" },
  { id: "canora_female", label: "Lena · lokal, natürlich, weiblich", engine: "canora", gender: "female" },
  { id: "piper_hd", label: "Thorsten HD · lokal, älter", engine: "piper_hd", gender: "male" },
  { id: "piper_male", label: "Thorsten · lokal, schnell", engine: "piper", gender: "male" },
  { id: "piper_female", label: "Kerstin · lokal, weiblich, schnell", engine: "piper", gender: "female" },
  { id: "system", label: "Windows-Stimme", engine: "system", gender: "" },
  { id: "openai", label: "OpenAI-Stimme · online, kostenpflichtig", engine: "openai", gender: "" },
  { id: "google_female", label: "Google-Stimme Kore · online, Gemini-Schlüssel", engine: "google", gender: "female" },
  { id: "google_male", label: "Google-Stimme Charon · online, Gemini-Schlüssel", engine: "google", gender: "male" },
] as const;

export function voiceChoice(settings: { tts_engine?: string; voice_gender?: string }): string {
  const engine = settings.tts_engine || DEFAULT_ENGINE;
  if (engine === "qwen") return settings.voice_gender === "female" ? "qwen_female" : "qwen_male";
  if (engine === "martin") return "martin";
  if (engine === "james" || engine === "auto") return settings.voice_gender === "female" ? "jana" : "james";
  if (engine === "canora") return settings.voice_gender === "female" ? "canora_female" : "canora_male";
  if (engine === "piper_hd") return "piper_hd";
  if (engine === "piper") return settings.voice_gender === "female" ? "piper_female" : "piper_male";
  if (engine === "openai") return "openai";
  if (engine === "google") return settings.voice_gender === "male" ? "google_male" : "google_female";
  return "system";
}
