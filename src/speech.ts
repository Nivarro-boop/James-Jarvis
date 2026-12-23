// Lokale Modelle schreiben Rechnungen gern als LaTeX ($$ \frac{120\,\text{km}}{1,5\,\text{h}} $$).
// James zeigt keine Formeln an und liest sie vor, darum wird daraus lesbarer Text: 120 km / 1,5 h.

const SYMBOLS: Record<string, string> = {
  cdot: "·", times: "×", div: "÷", pm: "±", approx: "≈", neq: "≠", ne: "≠", leq: "≤", le: "≤", geq: "≥", ge: "≥",
  to: "→", rightarrow: "→", Rightarrow: "⇒", infty: "∞", pi: "π", alpha: "α", beta: "β", gamma: "γ", delta: "δ",
  Delta: "Δ", lambda: "λ", mu: "μ", sigma: "σ", Sigma: "Σ", theta: "θ", omega: "ω", Omega: "Ω", degree: "°", circ: "°",
  percent: "%", euro: "€", ldots: "…", dots: "…", quad: " ", qquad: " ",
};

/** Innerste geschweifte Klammergruppe ohne weitere Klammern darin. */
const GROUP = "\\{([^{}]*)\\}";

function convert(math: string): string {
  let s = math;
  // Von innen nach außen, bis sich nichts mehr ändert (verschachtelte Brüche).
  for (let i = 0; i < 8; i++) {
    const before = s;
    s = s
      .replace(new RegExp(`\\\\(?:text|mathrm|mathbf|textbf|operatorname|mbox)\\s*${GROUP}`, "g"), "$1")
      .replace(new RegExp(`\\\\[dt]?frac\\s*${GROUP}\\s*${GROUP}`, "g"), (_, a: string, b: string) =>
        `${/[\s+\-]/.test(a.trim()) ? `(${a.trim()})` : a.trim()} / ${/[\s+\-]/.test(b.trim()) ? `(${b.trim()})` : b.trim()}`)
      .replace(new RegExp(`\\\\sqrt\\s*${GROUP}`, "g"), "√($1)")
      .replace(new RegExp(`\\^\\s*${GROUP}`, "g"), (_, e: string) => e.trim() === "\\circ" || e.trim() === "°" ? "°" : `^${e.trim()}`)
      .replace(new RegExp(`_\\s*${GROUP}`, "g"), "_$1");
    if (s === before) break;
  }
  return s
    .replace(/\\left|\\right/g, "")
    .replace(/\\[,;:!]|~/g, " ")
    .replace(/\\%/g, "%")
    .replace(/\\([a-zA-Z]+)/g, (_, name: string) => SYMBOLS[name] ?? name)
    .replace(/[{}]/g, "")
    .replace(/[ \t]{2,}/g, " ")
    .trim();
}

/** Ersetzt LaTeX-Formeln ($$…$$, \[…\], \(…\), $…$) durch lesbaren Text. Code bleibt unberührt. */
export function plainMath(text: string): string {
  if (!/[$\\]/.test(text)) return text;
  return text
    .split(/(```[\s\S]*?(?:```|$)|`[^`\n]*`)/g)
    .map((part, index) => {
      if (index % 2 === 1) return part;
      return part
        .replace(/\$\$([\s\S]+?)\$\$/g, (_, m: string) => convert(m))
        .replace(/\\\[([\s\S]+?)\\\]/g, (_, m: string) => convert(m))
        .replace(/\\\(([\s\S]+?)\\\)/g, (_, m: string) => convert(m))
        // Einzelne $…$ nur, wenn es nach Formel aussieht – „5 $ und 10 $“ bleibt.
        // Wie bei Pandoc: direkt nach dem ersten und vor dem zweiten $ kein Leerzeichen, danach keine Ziffer.
        // So bleiben Beträge wie „1 $ = 0,92 €“ oder „$5 = 4,60 € und $10“ stehen.
        .replace(/\$(?=\S)([^$\n]+?)(?<=\S)\$(?!\d)/g, (whole, m: string) => /\\[a-zA-Z]|[\^_{}=]/.test(m) ? convert(m) : whole);
    })
    .join("");
}

// Chromium can drop an utterance that nothing references before its end event fires.
const active = new Map<SpeechSynthesisUtterance, () => void>();

export function cancelSystemSpeech(): void {
  if (typeof speechSynthesis === "undefined") return;
  speechSynthesis.cancel();
  for (const finish of active.values()) finish();
}

/** Hide fenced blocks while preserving offsets into the original streamed answer. */
function maskCodeBlocks(text: string): string {
  const fenceLine = /^[ \t]*(`{3,}|~{3,})([^\r\n]*)/gm;
  let marker = "";
  let start = 0;
  let copied = 0;
  let result = "";
  for (const match of text.matchAll(fenceLine)) {
    const fence = match[1];
    if (!marker) {
      if (fence[0] === "`" && match[2].includes("`")) continue;
      marker = fence;
      start = match.index;
    } else if (fence.startsWith(marker) && !match[2].trim()) {
      const end = match.index + match[0].length;
      result += text.slice(copied, start) + " ".repeat(end - start);
      copied = end;
      marker = "";
    }
  }
  if (marker) return result + text.slice(copied, start) + " ".repeat(text.length - start);
  return result + text.slice(copied);
}

/** Removes Markdown marks and links that a voice would otherwise read aloud. */
export function speechText(text: string): string {
  return maskCodeBlocks(plainMath(text))
    .replace(/```[^\n]*?(?:```|$)/g, " ")
    .replace(/^[ \t]*\|?[ \t]*:?-{3,}:?[ \t]*(?:\|[ \t]*:?-{3,}:?[ \t]*)+\|?[ \t]*$/gm, "")
    .replace(/^[ \t]*\|(.+)\|[ \t]*$/gm, (_, row: string) => row.split("|").map(cell => cell.trim()).filter(Boolean).join(", "))
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/https?:\/\/\S+/g, "")
    .replace(/^\s*(?:[-*+]|#{1,6}|>)\s+/gm, "")
    .replace(/[*`~|]+/g, "")
    .replace(/(?<![\p{L}\p{N}])_+|_+(?![\p{L}\p{N}])/gu, "")
    .replace(/[ \t]{2,}/g, " ")
    .trim();
}

const ABBREVIATION = /(?:^|[\s(])(?:\d+|[a-zA-ZäöüÄÖÜ]|ca|bzw|usw|ggf|evtl|inkl|zzgl|Nr|Dr|Prof|Std|Min|vs|etc|Mo|Di|Mi|Do|Fr|Sa|So)\.$/;

/** Advances only past complete phrases in prose. Offsets still refer to Markdown. */
function speakableEnd(text: string, from: number): number {
  const pending = maskCodeBlocks(text.slice(from));
  let end = from;
  for (const match of pending.matchAll(/[.!?…]+[„“”"'»«)\]]*(?=\s)|\n/g)) {
    const cut = match.index + match[0].length;
    if (match[0] === "." && ABBREVIATION.test(pending.slice(Math.max(0, cut - 12), cut))) continue;
    end = from + cut;
  }
  return end;
}

/** Ab so vielen Zeichen darf der erste Teil schon an einem Komma enden, damit James früher losspricht. */
const FIRST_CLAUSE_MIN = 40;

/** Ende des letzten Teilsatzes (Komma, Semikolon, Gedankenstrich; nicht vor Zitaten nach einem Doppelpunkt) ab `min` Zeichen nach `from`. */
function clauseEnd(text: string, from: number, min: number): number {
  const pending = maskCodeBlocks(text.slice(from));
  let end = from;
  for (const match of pending.matchAll(/[,;](?=\s)|\s[–—](?=\s)/g)) {
    const cut = match.index + match[0].length;
    if (cut >= min) end = from + cut;
  }
  return end;
}

/** So viel einer Antwort liest James von selbst vor (Zeichen, etwa eine halbe Minute). Den Rest zeigt das Fenster. */
export const SPOKEN_BUDGET = 420;
/** Hinweis am Ende einer nur angelesenen Antwort. */
export const MORE_ON_SCREEN = " Mehr steht im Fenster.";

/** Der Anfang eines Texts bis zum letzten Satzende innerhalb von `room` Zeichen, mindestens der erste Satz. */
function sentencesWithin(text: string, room: number): string {
  let end = 0;
  for (const match of maskCodeBlocks(text).matchAll(/[.!?…]+[„“”"'»«)\]]*(?=\s|$)|\n/g)) {
    const cut = match.index + match[0].length;
    if (match[0] === "." && ABBREVIATION.test(text.slice(Math.max(0, cut - 12), cut))) continue;
    if (cut > room && end > 0) break;
    end = cut;
  }
  return end > 0 ? text.slice(0, end) : text.slice(0, room);
}

/** Tracks the text submitted to the voice for one answer, including its tool steps. */
export class AnswerNarration {
  private text = "";
  private spoken = 0;
  private closed = false;
  /** Lange Antworten werden nur angelesen: Nach `budget` Zeichen kommt nichts mehr dazu. */
  private full = false;
  private readonly budget: number;

  constructor(budget = Infinity) { this.budget = budget; }

  stop() { this.closed = true; }

  grow(text: string): string {
    if (this.closed || this.full) return "";
    this.text = text;
    let end = speakableEnd(text, this.spoken);
    // Der erste Satz einer lokalen KI kann dauern: Dann schon den ersten Teilsatz sprechen.
    if (this.spoken === 0 && end < FIRST_CLAUSE_MIN) end = Math.max(end, clauseEnd(text, 0, FIRST_CLAUSE_MIN));
    if (end - this.spoken < 24) return "";
    if (this.spoken >= this.budget) { this.full = true; return ""; }
    const passage = text.slice(this.spoken, end);
    this.spoken = end;
    return passage;
  }

  finish(announcement: string): string {
    if (this.closed) return "";
    this.closed = true;
    return this.cap(this.rest(announcement));
  }

  /** Nur so viel vom Rest, wie ins Budget passt; ein gekürzter Rest endet mit dem Hinweis aufs Fenster. */
  private cap(rest: string): string {
    if (this.budget === Infinity || !speechText(rest)) return rest;
    const room = this.budget - this.spoken;
    if (this.full || room <= 0) return MORE_ON_SCREEN;
    if (rest.length <= room * 1.25) return rest;
    return sentencesWithin(rest, room).trimEnd() + MORE_ON_SCREEN;
  }

  private rest(announcement: string): string {
    // The backend can announce just the last tool step, or add a final unsent suffix.
    const streamed = this.text.trimEnd();
    const final = announcement.trim();
    if (streamed.endsWith(final)) {
      const start = Math.max(this.spoken, streamed.length - final.length);
      return streamed.slice(start);
    }
    const prefix = streamed.trimStart();
    if (final.startsWith(prefix)) {
      const leading = streamed.length - prefix.length;
      return final.slice(Math.max(0, this.spoken - leading));
    }
    // An error or limit message can have its own narration.
    return announcement;
  }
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
  const chosen = voiceURI && voices.find(v => v.voiceURI === voiceURI);
  if (chosen) return chosen;
  const german = voices.filter(v => v.lang.toLowerCase().startsWith("de"));
  const wanted = gender ? german.filter(v => voiceGender(v.name) === gender) : [];
  return [...(wanted.length ? wanted : german)].sort((a, b) => voiceScore(b) - voiceScore(a))[0];
}

const SPOKEN: [RegExp, string][] = [
  [/\bz\.\s?B\./g, "zum Beispiel"],
  [/\bd\.\s?h\./g, "das heißt"],
  [/\bu\.\s?a\./g, "unter anderem"],
  // Am Textende bleibt der Punkt als Satzende stehen.
  [/\busw\.(?=\s*$)/g, "und so weiter."],
  [/\busw\./g, "und so weiter"],
  [/\bbzw\./g, "beziehungsweise"],
  [/\bca\./g, "circa"],
  [/\bggf\./g, "gegebenenfalls"],
  [/\bevtl\./g, "eventuell"],
  [/\binkl\./g, "inklusive"],
  [/\bzzgl\./g, "zuzüglich"],
  [/\bProf\.(?=\s|$)/g, "Professor"],
  [/\bDr\.(?=\s|$)/g, "Doktor"],
  [/\bMo\.(?=\s|$)/g, "Montag"],
  [/\bDi\.(?=\s|$)/g, "Dienstag"],
  [/\bMi\.(?=\s|$)/g, "Mittwoch"],
  [/\bDo\.(?=\s|$)/g, "Donnerstag"],
  [/\bFr\.(?=\s|$)/g, "Freitag"],
  [/\bSa\.(?=\s|$)/g, "Samstag"],
  [/\bSo\.(?=\s+\d)/g, "Sonntag"],
  [/\bNr\./g, "Nummer"],
  // Am Textende bleibt der Punkt als Satzende stehen: „Das dauert 1 Std.“ → „… eine Stunde.“
  // Nach Präpositionen mit Dativ: „in 1 Min.“ → „in einer Minute“.
  [/(?<=\b(?:[Ii]n|[Nn]ach|[Vv]or|[Ss]eit|[Mm]it|[Bb]innen|[Vv]on)\s)1\s*Std(?:\.(?!\p{L}|\s*$)|(?=\.\s*$))/gu, "einer Stunde"],
  [/(?<=\b(?:[Ii]n|[Nn]ach|[Vv]or|[Ss]eit|[Mm]it|[Bb]innen|[Vv]on)\s)1\s*Min(?:\.(?!\p{L}|\s*$)|(?=\.\s*$))/gu, "einer Minute"],
  [/(?<![\d,.])1\s*Std(?:\.(?!\p{L}|\s*$)|(?=\.\s*$))/gu, "eine Stunde"],
  [/(?<![\d,.])1\s*Min(?:\.(?!\p{L}|\s*$)|(?=\.\s*$))/gu, "eine Minute"],
  [/(\d)\s*Std(?:\.(?!\p{L}|\s*$)|(?=\.\s*$))/gu, "$1 Stunden"],
  [/(\d)\s*Min(?:\.(?!\p{L}|\s*$)|(?=\.\s*$))/gu, "$1 Minuten"],
  [/(?<!\S)[−-](\d+(?:,\d+)?)(?=\s?°)/gu, "minus $1"],
  [/(\d)\s?°\s?F\b/g, "$1 Grad Fahrenheit"],
  [/(\d)\s?°\s?C\b/g, "$1 Grad Celsius"],
  [/(\d)\s?°/g, "$1 Grad"],
  // Einheiten nur als eigenes Wort: nicht in „2 löffel“ (\b kennt kein ö) oder „3g.txt“.
  [/(\d)\s?m\/s(?![\p{L}\d²³]|\.\p{L})/gu, "$1 Meter pro Sekunde"],
  [/(\d)\s?m²(?![\p{L}\d]|\.\p{L})/gu, "$1 Quadratmeter"],
  [/(\d)\s?m³(?![\p{L}\d]|\.\p{L})/gu, "$1 Kubikmeter"],
  [/(\d)\s?mm(?![\p{L}\d²³]|\.\p{L})/gu, "$1 Millimeter"],
  [/(\d)\s?m(?![\p{L}\d²³/]|\.\p{L})/gu, "$1 Meter"],
  [/(\d)\s?kW(?![\p{L}\d]|\.\p{L})/gu, "$1 Kilowatt"],
  [/(\d)\s?km\/h(?![\p{L}\d])/gu, "$1 Kilometer pro Stunde"],
  [/(\d)\s?km(?![\p{L}\d]|\.\p{L})/gu, "$1 Kilometer"],
  [/(\d)\s?kg(?![\p{L}\d]|\.\p{L})/gu, "$1 Kilogramm"],
  [/(\d)\s?g(?![\p{L}\d]|\.\p{L})/gu, "$1 Gramm"],
  [/(\d)\s?ml(?![\p{L}\d]|\.\p{L})/gu, "$1 Milliliter"],
  [/(\d)\s?(?:ltr\.(?!\p{L})|l(?![\p{L}\d]|\.\p{L}))/gu, "$1 Liter"],
  [/(\d)\s?cm(?![\p{L}\d]|\.\p{L})/gu, "$1 Zentimeter"],
  [/(\d)\s?%/g, "$1 Prozent"],
  [/(\d)\s?€/g, "$1 Euro"],
  [/€\s?(\d(?:[\d.,]*\d)?)/g, "$1 Euro"],
  [/(\d)\s?(?:USD\b|\$)/g, "$1 US-Dollar"],
  [/\$\s?(\d(?:[\d.,]*\d)?)/g, "$1 US-Dollar"],
  [/(\d)\s?(?:GBP\b|£)/g, "$1 britische Pfund"],
  [/£\s?(\d(?:[\d.,]*\d)?)/g, "$1 britische Pfund"],
  [/(\d)\s?CHF\b/g, "$1 Schweizer Franken"],
  [/(\d)\s?EUR\b/g, "$1 Euro"],
  // Tausenderpunkte würden als Satzende gelesen: 1.730,50 → 1730,50
  [/(?<=\d)\.(?=\d{3}(?:\D|$))/g, ""],
  [/\s[–—-]\s/g, ", "],
  [/\s&\s/g, " und "],
  [/[\u{1F000}-\u{1FAFF}\u{2600}-\u{27BF}\u{FE0F}\u{200D}]/gu, ""],
];

/** „08:05 Uhr“ → „8 Uhr 5“, „00:00 Uhr“ → „0 Uhr“. */
function spokenTime(_: string, hour: string, minute: string): string {
  return Number(hour) + " Uhr" + (minute === "00" ? "" : " " + Number(minute));
}

/** Schreibt Abkürzungen, Einheiten und Uhrzeiten so aus, wie man sie spricht. */
export function spokenForm(text: string): string {
  // Ein ausgeschriebener Monat verhindert, dass Piper Datumsangaben als Dezimalzahlen liest.
  const months = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
  let out = text.replace(/\b(0?[1-9]|[12]\d|3[01])\.(0?[1-9]|1[0-2])\.((?:19|20)\d{2})\b/g,
    (_, day, month, year) => Number(day) + ". " + months[Number(month) - 1] + " " + year);
  // Nur Uhrzeiten mit „Uhr“ oder einer passenden Präposition. Spielstände wie „2:1“ bleiben stehen.
  out = out
    .replace(/\b([01]?\d|2[0-3]):([0-5]\d)(?::[0-5]\d)?\s?Uhr\b/g, spokenTime)
    .replace(/(?<=\b(?:um|ab|bis|gegen|von|seit)\s)([01]?\d|2[0-3]):([0-5]\d)\b(?!:\d)/gi, spokenTime)
    .replace(/(?<!:)\b0(\d)(?=\s?Uhr\b)/g, "$1");
  for (const [pattern, replacement] of SPOKEN) out = out.replace(pattern, replacement);
  out = out.replace(/\b(\d+),(\d{2}) (Euro|US-Dollar|Schweizer Franken)\b/g,
    (_, units: string, fraction: string, currency: string) => {
      const cents = Number(fraction);
      return cents ? `${units} ${currency} und ${cents} ${currency === "Schweizer Franken" ? "Rappen" : "Cent"}` : `${units} ${currency}`;
    });
  return out.replace(/[ \t]{2,}/g, " ").replace(/\s+,/g, ",").trim();
}

const sentences = new Intl.Segmenter("de", { granularity: "sentence" });

/**
 * Strip markup before splitting so code or half a long URL never reaches a voice.
 * `firstLimit` keeps the first passage short, so a local voice starts quickly.
 */
export function speechPassages(text: string, limit = 280, firstLimit = limit): string[] {
  const prose = spokenForm(speechText(text)).split(/\n+/).map(line => line.trim()).filter(Boolean)
    .map((line, i, lines) => i + 1 < lines.length && !/[.!?…:;,]$/.test(line) ? line + "." : line).join(" ");
  const passages: string[] = [];
  const cap = () => passages.length ? limit : firstLimit;
  let current = "";
  for (const { segment } of sentences.segment(prose)) {
    let rest = segment.trim();
    if (current && current.length + rest.length + 1 > cap()) {
      passages.push(current);
      current = "";
    }
    while (rest.length > cap()) {
      const size = cap();
      const head = rest.slice(0, size);
      const pause = Math.max(head.lastIndexOf(", "), head.lastIndexOf("; "));
      let cut = pause > size / 2 ? pause + 1 : head.lastIndexOf(" ");
      if (cut < 1) cut = /[\uD800-\uDBFF]$/.test(head) ? size - 1 : size;
      passages.push(rest.slice(0, cut));
      rest = rest.slice(cut).trimStart();
    }
    current = current ? current + " " + rest : rest;
  }
  if (current) passages.push(current);
  return passages;
}

/** Voices for the settings list, best first. */
export function sortVoices<T extends { name: string; lang: string }>(voices: T[]): T[] {
  return [...voices].sort((a, b) => voiceScore(b) - voiceScore(a) || a.name.localeCompare(b.name));
}

/** Speaks a text. `onActivity` runs whenever speaking starts, ends or fails. */
export function speakText(text: string, voiceURI = "", interrupt = true, onActivity?: () => void, gender: VoiceGender = "", onFinished?: () => void, rate = 1): void {
  if (typeof speechSynthesis === "undefined") { onFinished?.(); return; }
  if (interrupt) cancelSystemSpeech();
  const spoken = spokenForm(speechText(text));
  if (!spoken) { onFinished?.(); return; }
  const utterance = new SpeechSynthesisUtterance(spoken);
  const voices = speechSynthesis.getVoices();
  const voice = pickVoice(voices, voiceURI, gender);
  utterance.lang = voice?.lang ?? "de-DE";
  if (voice) utterance.voice = voice;
  utterance.rate = rate;
  const finished = () => {
    if (!active.delete(utterance)) return;
    onActivity?.();
    onFinished?.();
  };
  utterance.onstart = () => onActivity?.();
  utterance.onend = finished;
  utterance.onerror = finished;
  active.set(utterance, finished);
  try { speechSynthesis.speak(utterance); }
  catch { finished(); }
}
