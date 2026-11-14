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

/** Speaks a text. `onActivity` runs whenever speaking starts, ends or fails. */
export function speakText(text: string, voiceURI = "", interrupt = true, onActivity?: () => void): void {
  if (typeof speechSynthesis === "undefined") return;
  if (interrupt) speechSynthesis.cancel();
  const spoken = speechText(text);
  if (!spoken) return;
  const utterance = new SpeechSynthesisUtterance(spoken);
  const voices = speechSynthesis.getVoices();
  const voice = voices.find(v => v.voiceURI === voiceURI) ?? voices.find(v => v.lang.startsWith("de"));
  utterance.lang = voice?.lang ?? "de-DE";
  if (voice) utterance.voice = voice;
  const finished = () => { active.delete(utterance); onActivity?.(); };
  utterance.onstart = () => onActivity?.();
  utterance.onend = finished;
  utterance.onerror = finished;
  active.add(utterance);
  speechSynthesis.speak(utterance);
}
