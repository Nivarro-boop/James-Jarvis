// Chromium can drop an utterance that nothing references before its end event fires.
const active = new Set<object>();

/** Removes Markdown marks and links that a voice would otherwise read aloud. */
export function speechText(text: string): string {
  return text
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/https?:\/\/\S+/g, "")
    .replace(/^\s*(?:[-*+]|#{1,6}|>)\s+/gm, "")
    .replace(/[*`~|]+/g, "")
    .replace(/(?<![\p{L}\p{N}])_+|_+(?![\p{L}\p{N}])/gu, "")
    .replace(/[ \t]{2,}/g, " ")
    .trim();
}

/** Neural voices (Edge/WebView2 "Natural", "Online") sound far less robotic than the old SAPI voices. */
const NATURAL = /natural|neural|online/i;

/** Rank: German natural voice, other natural voice, German voice, rest. */
export function voiceScore(v: { name: string; lang: string }): number {
  const german = v.lang.toLowerCase().startsWith("de");
  const natural = NATURAL.test(v.name);
  return (natural ? 2 : 0) + (german ? 1 : 0) + (german && natural ? 1 : 0);
}

export type VoiceGender = "" | "female" | "male";

// Vornamen der Stimmen von Windows, Edge und Chrome. Die Stimmen selbst nennen kein Geschlecht.
const FEMALE = /\b(katja|hedda|amala|seraphina|louisa|maja|elke|gisela|klarissa|tanja|ingrid|leni|vicki|marlene|anna|petra|zira|aria|jenny|hazel|susan|sonia|libby|michelle|emma|ava)\b|female|weiblich|google deutsch/i;
const MALE = /\b(stefan|conrad|killian|florian|bernd|christoph|kasper|klaus|ralf|jonas|jan|hans|markus|yannick|david|mark|guy|george|ryan|brian|andrew|eric|roger)\b|\bmale\b|männlich/i;

/** Frau, Mann oder unbekannt – am Namen der Stimme erkannt. */
export function voiceGender(name: string): VoiceGender {
  if (FEMALE.test(name)) return "female";
  if (MALE.test(name)) return "male";
  return "";
}

/**
 * The chosen voice. Without a choice (or when it disappeared): the best German voice,
 * of the wanted gender when one exists.
 */
export function pickVoice<T extends { voiceURI: string; name: string; lang: string }>(voices: T[], voiceURI: string, gender: VoiceGender = ""): T | undefined {
  const chosen = voices.find(v => v.voiceURI === voiceURI);
  if (chosen) return chosen;
  const german = voices.filter(v => v.lang.toLowerCase().startsWith("de"));
  const wanted = gender ? german.filter(v => voiceGender(v.name) === gender) : [];
  return [...(wanted.length ? wanted : german)].sort((a, b) => voiceScore(b) - voiceScore(a))[0];
}

const SPOKEN: [RegExp, string][] = [
  [/\bz\.\s?B\./g, "zum Beispiel"],
  [/\bd\.\s?h\./g, "das heißt"],
  [/\bu\.\s?a\./g, "unter anderem"],
  [/\busw\./g, "und so weiter"],
  [/\bbzw\./g, "beziehungsweise"],
  [/\bca\./g, "circa"],
  [/\bggf\./g, "gegebenenfalls"],
  [/\bevtl\./g, "eventuell"],
  [/\binkl\./g, "inklusive"],
  [/\bNr\./g, "Nummer"],
  [/(\d)\s?°\s?C\b/g, "$1 Grad Celsius"],
  [/(\d)\s?°/g, "$1 Grad"],
  [/(\d)\s?km\/h\b/g, "$1 Kilometer pro Stunde"],
  [/(\d)\s?km\b/g, "$1 Kilometer"],
  [/(\d)\s?kg\b/g, "$1 Kilogramm"],
  [/(\d)\s?cm\b/g, "$1 Zentimeter"],
  [/(\d)\s?%/g, "$1 Prozent"],
  [/(\d)\s?€/g, "$1 Euro"],
  [/€\s?(\d[\d.,]*)/g, "$1 Euro"],
  // 10:05 Uhr → 10 Uhr 5; 10:00 Uhr → 10 Uhr
  [/\b(\d{1,2}):00(?:\s?Uhr)?/g, "$1 Uhr"],
  [/\b(\d{1,2}):0?(\d{1,2})(?:\s?Uhr)?/g, "$1 Uhr $2"],
  // Tausenderpunkte würden als Satzende gelesen: 1.730,50 → 1730,50
  [/(?<=\d)\.(?=\d{3}(?:\D|$))/g, ""],
  [/\s[–—-]\s/g, ", "],
  [/\s&\s/g, " und "],
  [/[\u{1F000}-\u{1FAFF}\u{2600}-\u{27BF}\u{FE0F}\u{200D}]/gu, ""],
];

/** Schreibt Abkürzungen, Einheiten und Uhrzeiten so aus, wie man sie spricht. */
export function spokenForm(text: string): string {
  let out = text;
  for (const [pattern, replacement] of SPOKEN) out = out.replace(pattern, replacement);
  return out.replace(/[ \t]{2,}/g, " ").replace(/\s+,/g, ",").trim();
}

/** Voices for the settings list, best first. */
export function sortVoices<T extends { name: string; lang: string }>(voices: T[]): T[] {
  return [...voices].sort((a, b) => voiceScore(b) - voiceScore(a) || a.name.localeCompare(b.name));
}

/** Speaks a text. `onActivity` runs whenever speaking starts, ends or fails. */
export function speakText(text: string, voiceURI = "", interrupt = true, onActivity?: () => void, gender: VoiceGender = "", onFinished?: () => void): void {
  if (typeof speechSynthesis === "undefined") { onFinished?.(); return; }
  if (interrupt) speechSynthesis.cancel();
  const spoken = spokenForm(speechText(text));
  if (!spoken) { onFinished?.(); return; }
  const utterance = new SpeechSynthesisUtterance(spoken);
  const voices = speechSynthesis.getVoices();
  const voice = pickVoice(voices, voiceURI, gender);
  utterance.lang = voice?.lang ?? "de-DE";
  if (voice) utterance.voice = voice;
  // Natural voices sound best at their own pace; old voices a touch faster and less flat.
  if (!voice || !NATURAL.test(voice.name)) {
    utterance.rate = 1.06;
    // Ohne passende Stimme wenigstens die Tonlage in die gewünschte Richtung schieben.
    const actual = voice ? voiceGender(voice.name) : "";
    utterance.pitch = gender && actual && actual !== gender ? (gender === "male" ? 0.7 : 1.35) : 1;
  }
  const finished = () => { active.delete(utterance); onActivity?.(); onFinished?.(); };
  utterance.onstart = () => onActivity?.();
  utterance.onend = finished;
  utterance.onerror = finished;
  active.add(utterance);
  speechSynthesis.speak(utterance);
}
