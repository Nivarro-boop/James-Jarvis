// Lautschrift für Kokoro-Stimmen: reine Funktionen, ohne Fenster testbar.

const MAX_PHONEMES = 400;

/**
 * espeak-ng-Zeichen, die Kokoro nicht kennt, auf das nächste bekannte Zeichen abbilden. "dz" bleibt
 * zwei Zeichen: Im Deutschen ist es ein d und ein z an einer Wortfuge (Grundsatz).
 */
const SYMBOL_MAP: [string, string][] = [
  ["t͡s", "ʦ"], ["t͡ʃ", "ʧ"], ["d͡ʒ", "ʤ"], ["t͡ɕ", "ʨ"], ["d͡ʑ", "ʥ"],
  ["ts", "ʦ"], ["tʃ", "ʧ"], ["dʒ", "ʤ"], ["tɕ", "ʨ"], ["dʑ", "ʥ"],
  ["ʏ", "y"], ["ʀ", "r"], ["g", "ɡ"], ["ɫ", "l"], ["l̩", "əl"], ["n̩", "ən"], ["m̩", "əm"],
  ["̩", ""], ["̯", ""],
];

/** Lautschrift für Kokoro: bekannte Zeichen, ein Leerzeichen nach Satzzeichen, keine doppelten Leerzeichen. */
export function kokoroPhonemes(ipa: string, vocab: Record<string, number>): string {
  // Das espeak-WebAssembly gibt den Laut in „Burg“ (ʊ + vokalisiertes r) als „??“ aus.
  // Ein Fragezeichen mitten im Wort würde Kokoro als Satzende lesen.
  let text = ipa.normalize("NFC").replace(/(?<=\S)\?\?/g, "ʊɐ");
  for (const [from, to] of SYMBOL_MAP) text = text.split(from).join(to);
  text = text.replace(/([;:,.!?…])(?=\S)/g, "$1 ");
  return [...text].filter(ch => ch in vocab).join("").replace(/\s+/g, " ").trim();
}

/** Teilt lange Lautschrift an Satzzeichen, damit jeder Aufruf unter der Modellgrenze bleibt. */
export function phonemeChunks(phonemes: string, max = MAX_PHONEMES): string[] {
  const pieces = phonemes.match(/[^.!?…;:,]+[.!?…;:,]*\s*/g) ?? [];
  const chunks: string[] = [];
  let current = "";
  for (const piece of pieces) {
    if (current && (current + piece).length > max) { chunks.push(current.trim()); current = ""; }
    if (piece.length > max) {
      for (let i = 0; i < piece.length; i += max) chunks.push(piece.slice(i, i + max).trim());
      continue;
    }
    current += piece;
  }
  if (current.trim()) chunks.push(current.trim());
  return chunks.filter(Boolean);
}

/**
 * Setzt gesprochene Abschnitte zu einem WAV zusammen: Stille an den Rändern kürzen, kurze
 * Ein- und Ausblendung gegen Knackser, einheitlicher Pegel und eine natürliche Pause nach
 * jedem Abschnitt.
 */
export function polishedWav(parts: Float32Array[], rate: number, pauseSeconds = 0.22): Blob {
  const threshold = 0.01;
  const pad = Math.round(rate * 0.03);
  const fade = Math.round(rate * 0.008);
  const trimmed = parts.map(part => {
    let start = 0, end = part.length;
    while (start < end && Math.abs(part[start]) < threshold) start++;
    while (end > start && Math.abs(part[end - 1]) < threshold) end--;
    const piece = part.slice(Math.max(0, start - pad), Math.min(part.length, end + pad));
    for (let i = 0; i < Math.min(fade, piece.length); i++) {
      piece[i] *= i / fade;
      piece[piece.length - 1 - i] *= i / fade;
    }
    return piece;
  }).filter(piece => piece.length > 0);
  let peak = 0;
  for (const piece of trimmed) for (let i = 0; i < piece.length; i++) peak = Math.max(peak, Math.abs(piece[i]));
  const gain = peak > 0 ? Math.min(3, 0.9 / peak) : 1;
  const gap = Math.round(rate * pauseSeconds);
  const length = trimmed.reduce((sum, piece) => sum + piece.length, 0) + gap * Math.max(0, trimmed.length - 1);
  const buffer = new ArrayBuffer(44 + length * 2);
  const view = new DataView(buffer);
  const ascii = (offset: number, text: string) => { for (let i = 0; i < text.length; i++) view.setUint8(offset + i, text.charCodeAt(i)); };
  ascii(0, "RIFF"); view.setUint32(4, 36 + length * 2, true); ascii(8, "WAVE"); ascii(12, "fmt ");
  view.setUint32(16, 16, true); view.setUint16(20, 1, true); view.setUint16(22, 1, true);
  view.setUint32(24, rate, true); view.setUint32(28, rate * 2, true); view.setUint16(32, 2, true); view.setUint16(34, 16, true);
  ascii(36, "data"); view.setUint32(40, length * 2, true);
  let offset = 44;
  trimmed.forEach((piece, index) => {
    if (index > 0) offset += gap * 2;
    for (let i = 0; i < piece.length; i++, offset += 2) {
      const sample = Math.max(-1, Math.min(1, piece[i] * gain));
      view.setInt16(offset, sample < 0 ? sample * 0x8000 : sample * 0x7fff, true);
    }
  });
  return new Blob([buffer], { type: "audio/wav" });
}
