// Deutsche Textaufbereitung für die eigene Stimme James.
// Das Stimmmodell liest Buchstaben, keine Lautschrift. Darum steht hier alles so da, wie man es
// auf Deutsch spricht: Zahlen als Wörter, Abkürzungen ausgeschrieben, englische Fachwörter
// in deutscher Schreibung, Buchstabenkürzel buchstabiert.
// Reine Funktionen, damit sie ohne Fenster testbar sind.

const ONES = ["null", "eins", "zwei", "drei", "vier", "fünf", "sechs", "sieben", "acht", "neun", "zehn",
  "elf", "zwölf", "dreizehn", "vierzehn", "fünfzehn", "sechzehn", "siebzehn", "achtzehn", "neunzehn"];
const TENS = ["", "", "zwanzig", "dreißig", "vierzig", "fünfzig", "sechzig", "siebzig", "achtzig", "neunzig"];

/** 0–999 als Wort; `unit` = in Zusammensetzungen „ein“ statt „eins“ (einhundert, einundzwanzig). */
function belowThousand(n: number, unit: boolean): string {
  const hundreds = Math.floor(n / 100);
  const rest = n % 100;
  let out = hundreds ? (hundreds === 1 ? "" : ONES[hundreds]) + "hundert" : "";
  if (rest === 0) return out || (unit ? "" : "null");
  if (rest === 1) return out + (unit ? "ein" : "eins");
  if (rest < 20) return out + ONES[rest];
  const ones = rest % 10;
  return out + (ones ? (ones === 1 ? "ein" : ONES[ones]) + "und" : "") + TENS[Math.floor(rest / 10)];
}

/** Ganze Zahl als deutsches Zahlwort, z. B. 2026 → „zweitausendsechsundzwanzig“. */
export function zahlwort(value: number): string {
  if (!Number.isFinite(value)) return String(value);
  if (value < 0) return "minus " + zahlwort(-value);
  const n = Math.floor(value);
  if (n === 0) return "null";
  if (n >= 1e12) return String(n).split("").map(d => ONES[Number(d)]).join(" ");
  const parts: string[] = [];
  const billions = Math.floor(n / 1e9);
  const millions = Math.floor(n / 1e6) % 1000;
  const thousands = Math.floor(n / 1000) % 1000;
  const rest = n % 1000;
  if (billions) parts.push(billions === 1 ? "eine Milliarde" : `${belowThousand(billions, false)} Milliarden`);
  if (millions) parts.push(millions === 1 ? "eine Million" : `${belowThousand(millions, false)} Millionen`);
  let tail = "";
  if (thousands) tail += (thousands === 1 ? "" : belowThousand(thousands, true)) + "tausend";
  if (rest) tail += belowThousand(rest, false);
  if (tail) parts.push(tail);
  return parts.join(" ");
}

/** Jahreszahl wie gesprochen: 1999 → „neunzehnhundertneunundneunzig“, 2026 → „zweitausendsechsundzwanzig“. */
export function jahreszahl(year: number): string {
  if (year >= 1100 && year < 2000) {
    const rest = year % 100;
    return belowThousand(Math.floor(year / 100), false) + "hundert" + (rest ? belowThousand(rest, false) : "");
  }
  return zahlwort(year);
}

const ORDINAL_STEM: Record<number, string> = { 1: "ers", 3: "drit", 7: "sieb", 8: "ach" };

/** Ordnungszahl ohne Endung: 1 → „erst“, 3 → „dritt“, 20 → „zwanzigst“. */
function ordinalStem(n: number): string {
  if (ORDINAL_STEM[n]) return ORDINAL_STEM[n] + "t";
  const word = zahlwort(n).replace(/\s/g, "");
  return n < 20 ? word + "t" : word + "st";
}

/** Ordnungszahl mit Endung: ordinalzahl(6, "en") → „sechsten“. */
export function ordinalzahl(n: number, ending: "e" | "en" | "er" | "es" = "e"): string {
  return ordinalStem(n) + ending;
}

const DIGITS = (digits: string) => digits.split("").map(d => ONES[Number(d)]).join(" ");

const MONTH_NAMES = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const MONTHS = [...MONTH_NAMES, "Jänner"].join("|");

/** Feminine Endungen: „1 Stunde“ → „eine Stunde“, sonst „ein“. */
const FEMININE = /(?:e|ung|heit|keit|schaft|ion|tät|ik|ur|ei)$/;

/** Abkürzungen, die man ausspricht. Groß- und Kleinschreibung zählt. */
const ABBREVIATIONS: [RegExp, string][] = [
  [/\bz\.\s?B\./g, "zum Beispiel"],
  [/\bZ\.\s?B\./g, "Zum Beispiel"],
  [/\bd\.\s?h\./g, "das heißt"],
  [/\bD\.\s?h\./g, "Das heißt"],
  [/\bu\.\s?a\./g, "unter anderem"],
  [/\bz\.\s?T\./g, "zum Teil"],
  [/\bo\.\s?Ä\./g, "oder Ähnliches"],
  [/\bu\.\s?U\./g, "unter Umständen"],
  [/\bi\.\s?d\.\s?R\./g, "in der Regel"],
  [/\bbzw\./g, "beziehungsweise"],
  [/\busw\./g, "und so weiter"],
  [/\betc\./g, "et cetera"],
  [/\bca\./g, "zirka"],
  [/\bggf\./g, "gegebenenfalls"],
  [/\bevtl\./g, "eventuell"],
  [/\binkl\./g, "inklusive"],
  [/\bexkl\./g, "exklusive"],
  [/\bzzgl\./g, "zuzüglich"],
  [/\bvgl\./g, "vergleiche"],
  [/\bsog\./g, "sogenannte"],
  [/\bbspw\./g, "beispielsweise"],
  [/\bMio\./g, "Millionen"],
  [/\bMrd\./g, "Milliarden"],
  [/\bTsd\./g, "tausend"],
  [/\bStr\./g, "Straße"],
  [/\bProf\./g, "Professor"],
  [/\bHr\./g, "Herr"],
  [/\bAbs\./g, "Absatz"],
  [/\bS\.(?=\s?\d)/g, "Seite"],
  [/\bKW\s?(?=\d)/g, "Kalenderwoche "],
];

/**
 * Wörter, die das Modell sonst deutsch buchstabengetreu liest (englische Fachwörter, Marken).
 * Schreibung so, wie man sie im Deutschen spricht.
 */
export const LEXIKON: Record<string, string> = {
  James: "Dschejms",
  Avengers: "Äwändschers",
  Doomsday: "Duhmsdej",
  "Dune Part Three": "Djuun Part Thrí",
  OpenAI: "Open Ej Ei",
  ChatGPT: "Tschätt Ge Pe Te",
  GPT: "Ge Pe Te",
  Google: "Gugel",
  Gmail: "Dschi-Mejl",
  Gemini: "Dschemini",
  Claude: "Klod",
  Anthropic: "Änthropick",
  YouTube: "Jutjub",
  Spotify: "Spotifei",
  WhatsApp: "Wotts-Äpp",
  Microsoft: "Maikrosoft",
  Windows: "Windous",
  iPhone: "Ei-Fohn",
  Apple: "Äppel",
  Amazon: "Ämason",
  Netflix: "Nettflix",
  Instagram: "Instagräm",
  Facebook: "Fejsbuck",
  LinkedIn: "Linkt-Inn",
  Excel: "Ixell",
  PowerPoint: "Pauer-Peunt",
  Outlook: "Autluck",
  Teams: "Tiems",
  Zoom: "Suhm",
  Ollama: "Olama",
  "E-Mail": "I-Mejl",
  "E-Mails": "I-Mejls",
  Email: "I-Mejl",
  Emails: "I-Mejls",
  Mail: "Mejl",
  Mails: "Mejls",
  Download: "Daunloud",
  Downloads: "Daunlouds",
  Upload: "Apploud",
  Update: "Apdejt",
  Updates: "Apdejts",
  Browser: "Brauser",
  Computer: "Kompjuter",
  Laptop: "Läpptopp",
  Software: "Softwär",
  Hardware: "Hardwär",
  Website: "Webseit",
  online: "onlein",
  offline: "offlein",
  Online: "Onlein",
  Offline: "Offlein",
  App: "Äpp",
  Apps: "Äpps",
  Chat: "Tschätt",
  Chats: "Tschätts",
  Team: "Tiem",
  Meeting: "Mieting",
  Meetings: "Mietings",
  Feedback: "Fiedbäck",
  Cloud: "Klaud",
  Smartphone: "Smartfohn",
  Playlist: "Plejlist",
  Podcast: "Podkahst",
  Account: "Äkaunt",
  Login: "Logginn",
  Server: "Sörwer",
  Screenshot: "Skrienschott",
  Tool: "Tuhl",
  Tools: "Tuhls",
  Song: "Sonng",
  Songs: "Sonngs",
  Timer: "Teimer",
  Job: "Dschobb",
  Jobs: "Dschobbs",
  cool: "kuhl",
  okay: "okej",
  Okay: "Okej",
  OK: "Okej",
  ok: "okej",
  Hey: "Hej",
  hey: "hej",
  Sorry: "Sorri",
  sorry: "sorri",
  WLAN: "We-Lahn",
  LAN: "Lahn",
  KI: "Ka-I",
  PC: "Pe-Zeh",
  PDF: "Pe-De-Eff",
  USB: "U-Ess-Be",
  SMS: "Ess-Emm-Ess",
  URL: "U-Err-Ell",
  CPU: "Zeh-Pe-U",
  GPU: "Ge-Pe-U",
  TV: "Te-Fau",
  EU: "E-U",
  USA: "U-Ess-A",
  NASA: "Nasa",
  UNO: "Uno",
  ADAC: "A-De-A-Zeh",
  ÖBB: "Ö-Be-Be",
  ORF: "O-Err-Eff",
  ARD: "A-Err-De",
  ZDF: "Zett-De-Eff",
  DB: "De-Be",
  CO2: "Zeh-O-Zwei",
};

const LETTERS: Record<string, string> = {
  A: "A", B: "Be", C: "Zeh", D: "De", E: "E", F: "Eff", G: "Ge", H: "Ha", I: "I", J: "Jott", K: "Ka", L: "Ell",
  M: "Emm", N: "Enn", O: "O", P: "Pe", Q: "Ku", R: "Err", S: "Ess", T: "Te", U: "U", V: "Fau", W: "We", X: "Ix",
  Y: "Üpsilon", Z: "Zett", Ä: "Ä", Ö: "Ö", Ü: "Ü",
};

/** Buchstabiert ein Kürzel: „ABC“ → „A-Be-Zeh“. */
export function buchstabiert(word: string): string {
  return [...word.toUpperCase()].map(ch => LETTERS[ch] ?? ch).join("-");
}

const LEXIKON_PATTERN = new RegExp(
  `(?<![\\p{L}\\p{N}-])(${Object.keys(LEXIKON).sort((a, b) => b.length - a.length).map(w => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})(?![\\p{L}\\p{N}]|-\\p{L})`,
  "gu");

/** Zahl mit Dezimalkomma: „3,5“ → „drei Komma fünf“. */
function decimal(units: string, fraction: string): string {
  const whole = zahlwort(Number(units));
  // Zwei Stellen liest man meist als Zahl („3,25“ → „drei Komma fünfundzwanzig“), sonst Ziffer für Ziffer.
  const tail = fraction.length === 2 && fraction[0] !== "0" ? zahlwort(Number(fraction)) : DIGITS(fraction);
  return `${whole} Komma ${tail}`;
}

/** Wörter, nach denen eine vierstellige Zahl eine Jahreszahl ist. */
const YEAR_BEFORE = new RegExp(`\\b(?:Jahr|Jahre|im|seit|bis|von|ab|um|Anfang|Ende|Mitte|Sommer|Winter|Frühling|Herbst|anno|${MONTHS})\\s$`, "i");

/** Wörter nach einer Zahl, die eine Menge oder einen Betrag zeigen. */
const AMOUNT_AFTER = /^\s*(?:Euro|US-Dollar|Dollar|Franken|Pfund|Cent|Rappen|Prozent|Kilo\p{L}*|Meter|Kilometer|Zentimeter|Gramm|Liter|Milliliter|Grad|Stück|Mal|mal|Menschen|Leute|Personen|Nutzer\p{L}*|Einwohner|Minuten|Sekunden|Stunden|Tage|Wochen|Monate|Jahre|Millionen|Milliarden)\b/u;

/** Ganze Zahl im Satz: Jahreszahl, lange Ziffernfolge (Telefon, Code) oder Zahlwort. */
function number(digits: string, before: string, after: string): string {
  if (digits.length > 1 && digits.startsWith("0")) return DIGITS(digits);
  const amount = AMOUNT_AFTER.test(after);
  // Telefonnummern und Codes: sehr lange Zahlen oder Ziffergruppen direkt nach einer Zahl.
  if (digits.length > 12 || (!amount && (digits.length >= 7 || /\d\s$/.test(before)))) return DIGITS(digits);
  const n = Number(digits);
  const yearContext = YEAR_BEFORE.test(before) && !amount;
  if (digits.length === 4 && n >= 1100 && n < 2000 && yearContext) return jahreszahl(n);
  if (n === 1) {
    if (/^\s*Uhr\b/.test(after)) return "ein";
    const next = after.match(/^\s+(\p{Lu}\p{Ll}+)/u)?.[1];
    if (next) return FEMININE.test(next) ? "eine" : "ein";
  }
  return zahlwort(n);
}

/**
 * Bereitet einen deutschen Text für die eigene Stimme auf. Erwartet bereits `spokenForm(speechText(…))`,
 * also ohne Markdown, mit ausgeschriebenen Einheiten und Uhrzeiten.
 */
export function deutscheAussprache(input: string): string {
  let text = input.normalize("NFC");
  // ISO-Datum: „2026-12-06“ → „6. Dezember 2026“, danach wie jedes Datum.
  text = text.replace(/\b((?:19|20)\d{2})-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])\b/g,
    (_, y: string, m: string, d: string) => `${Number(d)}. ${MONTH_NAMES[Number(m) - 1]} ${y}`);
  // Steht die Abkürzung am Satzende, bleibt ihr Punkt als Satzende erhalten: „… usw.“ → „… und so weiter.“
  for (const [pattern, replacement] of ABBREVIATIONS) {
    text = text.replace(pattern, (match: string, offset: number, whole: string) =>
      replacement + (match.endsWith(".") && (/^\s*$/.test(whole.slice(offset + match.length))
        || (/^(?:usw|etc)\.$/.test(match) && /^\s+\p{Lu}/u.test(whole.slice(offset + match.length)))) ? "." : ""));
  }
  // Datum mit Ordnungszahl: „am 6. Dezember“ → „am sechsten Dezember“, „6. Dezember“ → „sechster Dezember“.
  text = text.replace(new RegExp(`(\\b(?:am|vom|zum|bis zum|ab dem|seit dem|dem)\\s)?\\b([12]?\\d|3[01])\\.\\s?(?=(?:${MONTHS})\\b)`, "gi"),
    (_, prep: string | undefined, day: string) => `${prep ?? ""}${ordinalzahl(Number(day), prep ? "en" : "er")} `);
  // Weitere Ordnungszahlen nach Artikel: „der 3. Platz“ → „der dritte Platz“, „im 2. Stock“ → „im zweiten Stock“.
  text = text.replace(/\b(der|die|das|den|dem|des|im|am|zum|zur|beim|vom|jeder|jede|jedes)\s(\d{1,3})\.\s(?=\p{L})/giu,
    (_, article: string, n: string) => `${article} ${ordinalzahl(Number(n), /^(der|die|das|jeder|jede|jedes)$/i.test(article) ? "e" : "en")} `);
  // Tausender mit Leerzeichen: „10 000“ → „10000“.
  text = text.replace(/\b\d{1,3}(?:[   ]\d{3})+\b/g, group => group.replace(/[   ]/g, ""));
  // Bereiche: „5-10“ → „5 bis 10“.
  text = text.replace(/(\d)\s?[–-]\s?(\d)/g, "$1 bis $2");
  // Uhrzeit ohne „Uhr“ dahinter, z. B. aus Listen: „14:30“ → „14 Uhr 30“.
  text = text.replace(/\b([01]?\d|2[0-3]):([0-5]\d)\b/g, (_, h: string, m: string) => m === "00" ? `${h} Uhr` : `${h} Uhr ${Number(m)}`);
  // Negative Zahlen.
  text = text.replace(/(^|[\s(])[-−](\d)/g, "$1minus $2");
  // Dezimalzahlen vor ganzen Zahlen.
  text = text.replace(/(\d+),(\d+)/g, (_, units: string, fraction: string) => decimal(units, fraction));
  // Lange Zahlwörter an „hundert“ und „tausend“ teilen: gleich gesprochen, für das Modell leichter lesbar.
  text = text.replace(/\d+/g, (digits: string, offset: number, whole: string) =>
    number(digits, whole.slice(Math.max(0, offset - 24), offset), whole.slice(offset + digits.length, offset + digits.length + 24))
      .replace(/(tausend|hundert)(?=\p{L}{3})/gu, "$1 "));
  // Englische Wörter und Marken in deutscher Schreibung.
  text = text.replace(LEXIKON_PATTERN, (word: string) => LEXIKON[word] ?? word);
  // Unbekannte Kürzel aus 2 bis 5 Großbuchstaben buchstabieren (nicht am Satzanfang großgeschriebene Wörter).
  text = text.replace(/(?<![\p{L}\p{N}-])([A-ZÄÖÜ]{2,5})(?![\p{L}\p{N}])/gu, (word: string) => buchstabiert(word));
  // Klammern als kurze Pause, Schrägstrich als „oder“, Zeichen, die niemand vorliest.
  text = text
    .replace(/\s*[([]\s*/g, ", ")
    .replace(/\s*[)\]]\s*(?=[.,!?;:])/g, "")
    .replace(/\s*[)\]]\s*/g, ", ")
    .replace(/(\p{L})\/(\p{L})/gu, "$1 oder $2")
    .replace(/\s\+\s/g, " plus ")
    .replace(/\s=\s/g, " gleich ")
    .replace(/[#*_|<>{}~^\\]/g, " ")
    .replace(/\s+([,.!?;:])/g, "$1")
    .replace(/([,;:])(?=[,;:.!?])/g, "")
    .replace(/,{2,}/g, ",")
    .replace(/\s{2,}/g, " ")
    .replace(/^[,;:\s]+/, "")
    .trim();
  return text;
}
