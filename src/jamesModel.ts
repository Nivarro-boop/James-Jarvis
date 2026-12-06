// Reine Hilfsfunktionen der eigenen Stimme (ohne Fenster testbar): Text im Modellformat,
// Zeichen-IDs, Abschnitte und das Mischen der Grundstimmen zum eigenen Stimmprofil.

/** Längster Abschnitt je Modelldurchlauf (Zeichen). Kürzere Abschnitte klingen gleichmäßiger. */
const MAX_CHUNK = 180;

export type StyleTensor = { dims: number[]; data: unknown };
export type StyleJson = { style_ttl: StyleTensor; style_dp: StyleTensor };
export type Profile = { ttl: Float32Array; ttlDims: number[]; dp: Float32Array; dpDims: number[] };

const flat = (data: unknown): number[] => Array.isArray(data) ? (data as unknown[]).flat(Infinity as 1) as number[] : [];

/**
 * Mischt Grundstimmen zu einem eigenen Stimmprofil: gewichteter Mittelwert der Stil-Vektoren.
 * So entsteht eine neue, eigene Klangfarbe zwischen den Grundstimmen.
 */
export function mixProfile(styles: { style: StyleJson; weight: number }[]): Profile {
  if (!styles.length) throw new Error("Kein Stimmprofil.");
  const total = styles.reduce((sum, s) => sum + s.weight, 0) || 1;
  const first = styles[0].style;
  const ttl = new Float32Array(flat(first.style_ttl.data).length);
  const dp = new Float32Array(flat(first.style_dp.data).length);
  for (const { style, weight } of styles) {
    const share = weight / total;
    const t = flat(style.style_ttl.data), d = flat(style.style_dp.data);
    if (t.length !== ttl.length || d.length !== dp.length) throw new Error("Die Grundstimmen passen nicht zusammen.");
    for (let i = 0; i < ttl.length; i++) ttl[i] += t[i] * share;
    for (let i = 0; i < dp.length; i++) dp[i] += d[i] * share;
  }
  return { ttl, ttlDims: [1, ...first.style_ttl.dims.slice(1)], dp, dpDims: [1, ...first.style_dp.dims.slice(1)] };
}

/**
 * Text so, wie das Modell ihn erwartet (wie in Supertones Beispielcode): zerlegte Unicode-Zeichen,
 * vereinheitlichte Satzzeichen, Satzende-Zeichen und das Sprachkennzeichen <de>.
 */
export function modelText(text: string): string {
  let out = text.normalize("NFKD")
    .replace(/[–‑—]/g, "-")
    .replace(/_/g, " ")
    .replace(/[“”„«»]/g, "\"")
    .replace(/[‘’‚´`]/g, "'")
    .replace(/[[\]|/#→←]/g, " ")
    .replace(/[♥☆♡©\\]/g, "")
    .replace(/@/g, " at ")
    .replace(/\s+([,.!?;:'])/g, "$1")
    .replace(/""+/g, "\"").replace(/''+/g, "'")
    .replace(/\s+/g, " ")
    .trim();
  if (!/[.!?;:,'")\]}…]$/.test(out)) out += ".";
  return `<de>${out}</de>`;
}

/** Zeichen-IDs für das Modell. Zeichen ohne ID fallen weg, statt als Störgeräusch gelesen zu werden. */
export function textIds(text: string, indexer: number[]): number[] {
  const ids: number[] = [];
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    const id = code < indexer.length ? indexer[code] : -1;
    if (id >= 0) ids.push(id);
  }
  return ids;
}

/** Teilt einen Text in Sätze und lange Sätze an Kommas, höchstens `max` Zeichen je Abschnitt. */
export function speechChunks(text: string, max = MAX_CHUNK): string[] {
  const sentences = text.match(/[^.!?…]+(?:[.!?…]+["')\]]*|$)/g)?.map(s => s.trim()).filter(Boolean) ?? [];
  const chunks: string[] = [];
  for (let sentence of sentences) {
    while (sentence.length > max) {
      const head = sentence.slice(0, max);
      const pause = Math.max(head.lastIndexOf(", "), head.lastIndexOf("; "), head.lastIndexOf(": "));
      const cut = pause > max / 3 ? pause + 1 : Math.max(head.lastIndexOf(" "), 1);
      chunks.push(sentence.slice(0, cut).trim());
      sentence = sentence.slice(cut).trim();
    }
    if (sentence) chunks.push(sentence);
  }
  return chunks;
}
