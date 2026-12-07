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
  const chunks: string[] = [];
  let rest = phonemes.trim();
  while (rest.length > max) {
    const head = rest.slice(0, max + 1);
    // Eine möglichst späte Satz- oder Teilsatzgrenze hält die Betonung zusammen.
    const sentence = head.match(/.*[.!?…](?= )/)?.[0].length ?? 0;
    const clause = head.match(/.*[;:,](?= )/)?.[0].length ?? 0;
    const word = head.lastIndexOf(" ");
    const cut = sentence >= max / 2 ? sentence
      : clause >= max / 2 ? clause
      : word > 0 ? word : max;
    chunks.push(rest.slice(0, cut));
    rest = rest.slice(cut).trimStart();
  }
  if (rest) chunks.push(rest);
  return chunks;
}

/** Pause nach einem gesprochenen Abschnitt, je nach Satzzeichen an seinem Ende (Sekunden). */
export function pauseAfter(chunk: string): number {
  const end = chunk.trimEnd().replace(/["'“”’»«)\]}]+$/, "").slice(-1);
  if (end === "?") return 0.36;
  if (end === "…") return 0.42;
  if (end === "." || end === "!") return 0.32;
  if (end === ";" || end === ":") return 0.22;
  if (end === ",") return 0.14;
  return 0.08;
}

/** Ziel-Lautheit (RMS) jeder Ausgabe: gleich laut von Satz zu Satz, statt nach der lautesten Spitze. */
const TARGET_RMS = 0.085;

/**
 * Setzt gesprochene Abschnitte zu einem WAV zusammen: Stille an den Rändern kürzen, ohne leise
 * Wortenden (s, f, t) abzuschneiden; kurze Ein- und Ausblendung gegen Knackser; gleichmäßige
 * Lautheit mit weicher Begrenzung; Pausen nach den Satzzeichen und eine kurze Ausklingpause.
 * `pauses` = eine Pause für alle Übergänge oder je Abschnitt die Pause danach, auch am Ende.
 */
export function polishedWav(parts: Float32Array[], rate: number, pauses: number | number[] = 0.22): Blob {
  const threshold = 0.004;
  const lead = Math.round(rate * 0.025);
  const tail = Math.round(rate * 0.11);
  const fade = Math.round(rate * 0.006);
  const kept: { piece: Float32Array; pause: number; lead: number; tail: number }[] = [];
  parts.forEach((part, index) => {
    let start = 0, end = part.length;
    while (start < end && Math.abs(part[start]) < threshold) start++;
    if (start === end) return;
    while (end > start && Math.abs(part[end - 1]) < threshold) end--;
    const left = Math.max(0, start - lead);
    const right = Math.min(part.length, end + tail);
    const piece = part.slice(left, right);
    const edge = Math.min(fade, Math.floor(piece.length / 2));
    for (let i = 0; i < edge; i++) {
      const blend = (1 - Math.cos(Math.PI * i / edge)) / 2;
      piece[i] *= blend;
      piece[piece.length - 1 - i] *= blend;
    }
    kept.push({ piece, pause: Array.isArray(pauses) ? pauses[index] ?? 0.22 : pauses, lead: start - left, tail: right - end });
  });
  if (!kept.length) throw new Error("Die Stimme hat nur Stille erzeugt.");
  // Lautheit über alle Abschnitte gemeinsam messen.
  let sum = 0, count = 0;
  for (const { piece } of kept) for (let i = 0; i < piece.length; i++) {
    if (Math.abs(piece[i]) >= threshold) { sum += piece[i] * piece[i]; count++; }
  }
  const rms = count ? Math.sqrt(sum / count) : 0;
  const gain = rms > 0 ? Math.min(4, TARGET_RMS / rms) : 1;
  // Weiche Begrenzung: leise Teile bleiben linear, Spitzen werden sanft abgerundet statt zu verzerren.
  const limit = (x: number) => Math.abs(x) <= 0.7 ? x : Math.sign(x) * (0.7 + 0.28 * Math.tanh((Math.abs(x) - 0.7) / 0.28));
  const gaps = kept.map(({ pause, tail }, i) =>
    Math.max(0, Math.round(rate * pause) - tail - (kept[i + 1]?.lead ?? 0)));
  const length = kept.reduce((total, { piece }, i) => total + piece.length + gaps[i], 0);
  const buffer = new ArrayBuffer(44 + length * 2);
  const view = new DataView(buffer);
  const ascii = (offset: number, text: string) => { for (let i = 0; i < text.length; i++) view.setUint8(offset + i, text.charCodeAt(i)); };
  ascii(0, "RIFF"); view.setUint32(4, 36 + length * 2, true); ascii(8, "WAVE"); ascii(12, "fmt ");
  view.setUint32(16, 16, true); view.setUint16(20, 1, true); view.setUint16(22, 1, true);
  view.setUint32(24, rate, true); view.setUint32(28, rate * 2, true); view.setUint16(32, 2, true); view.setUint16(34, 16, true);
  ascii(36, "data"); view.setUint32(40, length * 2, true);
  let offset = 44;
  kept.forEach(({ piece }, index) => {
    for (let i = 0; i < piece.length; i++, offset += 2) {
      const sample = limit(piece[i] * gain);
      view.setInt16(offset, sample < 0 ? sample * 0x8000 : sample * 0x7fff, true);
    }
    offset += gaps[index] * 2;
  });
  return new Blob([buffer], { type: "audio/wav" });
}
