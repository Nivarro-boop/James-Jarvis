// Reine Hilfsfunktionen der eigenen Stimme (ohne Fenster testbar): Text im Modellformat,
// Zeichen-IDs, Abschnitte und das Mischen der Grundstimmen zum eigenen Stimmprofil.

/** Längster Abschnitt je Modelldurchlauf (Zeichen). Kürzere Abschnitte klingen gleichmäßiger. */
const MAX_CHUNK = 180;
/** Kurze Sätze werden bis zu dieser Länge zu einem Abschnitt zusammengefasst. */
const PACK_CHUNK = 140;

/** Kleine Tempoänderungen im Dauerprädiktor behalten die Tonhöhe bei. */
export function phraseSpeed(text: string, speed: number): number {
  const factor = /\?["“”»«)]*$/.test(text) ? 0.965 : text.length < 24 ? 0.975 : 1;
  return Math.max(0.7, Math.min(1.6, speed * factor));
}

/** Nach einem langen Gedanken atmet man länger als nach einem kurzen Satz. */
export function breath(text: string): number {
  return Math.max(0.8, Math.min(1.2, 0.78 + text.length / 380));
}

/** Rechenzeit je Zeichen für die schnelle Fassung (ms), laufend gemessen. */
let msPerChar = 17;
export function measured(text: string, ms: number, fine: boolean): void {
  if (text.length < 20 || !(ms > 0)) return;
  msPerChar += (ms / text.length / (fine ? 2 : 1) - msPerChar) * 0.3;
}
/** Reicht der fertige Ton, um diesen Text doppelt so fein zu rechnen, ohne dass eine Lücke entsteht? */
export function canBeFine(text: string, secondsAhead: number): boolean {
  return secondsAhead * 1000 > text.length * msPerChar * 2 * 1.4;
}

/** Sanfter Hochpass gegen Rumpeln, etwas mehr Körper und Präsenz für Konsonanten.
 * Die abschließende Lautheitsanpassung und Spitzenbegrenzung übernimmt polishedWav. */
export function voiceTone(samples: Float32Array, rate: number): Float32Array {
  const alpha = (hz: number) => 1 - Math.exp(-2 * Math.PI * hz / rate);
  const low = alpha(50), body = alpha(280), mid = alpha(1450), high = alpha(4800);
  let bass = 0, warmth = 0, lower = 0, upper = 0;
  const output = new Float32Array(samples.length);
  for (let i = 0; i < samples.length; i++) {
    bass += low * (samples[i] - bass);
    const signal = samples[i] - bass;
    warmth += body * (signal - warmth);
    lower += mid * (signal - lower);
    upper += high * (signal - upper);
    output[i] = signal + 0.16 * warmth + 0.21 * (upper - lower);
  }
  return output;
}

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
export function speechChunks(text: string, max = MAX_CHUNK, pack = PACK_CHUNK): string[] {
  if (!Number.isSafeInteger(max) || max < 2) throw new RangeError("Ein Sprachabschnitt braucht Platz für mindestens zwei UTF-16-Codeeinheiten.");
  const packLimit = Math.min(max, pack);
  const sentences = text.match(/[^.!?…]+(?:[.!?…]+["'“”’»«)\]}]*|$)/g)?.map(s => s.trim()).filter(Boolean) ?? [];
  const chunks: string[] = [];
  // Kurze Sätze gemeinsam sprechen: Das Modell findet dann selbst eine durchgehende Satzmelodie.
  // Nach einer Frage beginnt ein neuer Abschnitt, damit die Frage hörbar endet.
  const add = (piece: string) => {
    const last = chunks[chunks.length - 1];
    if (last && !/\?[.!?…]*["'“”’»«)\]}]*$/.test(last) && last.length + piece.length + 1 <= packLimit) chunks[chunks.length - 1] = `${last} ${piece}`;
    else chunks.push(piece);
  };
  for (let sentence of sentences) {
    while (sentence.length > max) {
      const head = sentence.slice(0, max + 1);
      const pause = Math.max(head.lastIndexOf(", "), head.lastIndexOf("; "), head.lastIndexOf(": "));
      const word = head.lastIndexOf(" ");
      let cut = pause > max / 3 ? pause + 1 : word > 0 ? word : max;
      if (/[\uD800-\uDBFF]/.test(sentence[cut - 1]) && /[\uDC00-\uDFFF]/.test(sentence[cut])) cut--;
      chunks.push(sentence.slice(0, cut).trim());
      sentence = sentence.slice(cut).trim();
    }
    if (sentence) add(sentence);
  }
  return chunks;
}

/**
 * Gleichbleibende Startwerte statt Zufall: Jeder Abschnitt beginnt mit demselben Rauschen.
 * So klingt James von Satz zu Satz gleich und derselbe Text immer gleich (Pseudozufall mulberry32,
 * normalverteilt per Box-Muller).
 */
export function seededNoise(length: number, seed = 0x4a414d45): Float32Array {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const out = new Float32Array(length);
  for (let i = 0; i < length; i += 2) {
    const r = Math.sqrt(-2 * Math.log(Math.max(1e-4, next())));
    const angle = 2 * Math.PI * next();
    out[i] = r * Math.cos(angle);
    if (i + 1 < length) out[i + 1] = r * Math.sin(angle);
  }
  return out;
}
