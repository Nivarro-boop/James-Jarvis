/** Invalidates asynchronous microphone work as soon as a recording is stopped. */
export class CaptureEpoch {
  private value = 0;
  start(): number { return ++this.value; }
  cancel(): void { this.value++; }
  isCurrent(value: number): boolean { return value === this.value; }
}

export const WAKE_WINDOW_MS = 12_000;

// Die Spracherkennung schreibt den Namen je nach Aussprache unterschiedlich. Whisper hört „Hey James“
// auf Deutsch auch als „Hey Games“ oder „Hey Chames“; diese Formen zählen nur mit Anrede davor.
const GREETING = "(?:hey|hei|hi|hej|he|ey|hallo|okay|ok|o\\.k\\.)";
const NAME = "(?:james|jame|jems|jäms|jeims|jeyms|jaims|jaimes|jaymes|jamez|dschejms|dschems|dschäims|tschejms|tschäms)";
const HEARD = "(?:games|gaims|gems|chames|schems|jamie|jams|jens|jim'?s)";
/** Wählbare Rufnamen. Friday, Weekend und Ultron sind auch gewöhnliche Wörter oder Namen: Sie zählen nur mit Anrede davor. */
export const WAKE_NAMES = { james: "James", ultron: "Ultron", friday: "Friday", weekend: "Weekend" } as const;
export type WakeName = keyof typeof WAKE_NAMES;
export const wakeNameOf = (value: unknown): WakeName => typeof value === "string" && Object.hasOwn(WAKE_NAMES, value) ? value as WakeName : "james";

const OTHER_NAMES: Record<Exclude<WakeName, "james">, string> = {
  ultron: "(?:ultron|ulton|ultran|ultra ?n|altron|olton|ulltron|ultrum)",
  friday: "(?:friday|freiday|frei ?day|fry ?day|freitag|freude)",
  weekend: "(?:weekend|week ?end|wiek ?end|wikend|weekends|wochenende)",
};
const wakeExpression = (name: WakeName) => new RegExp(`(?<![\\p{L}\\p{N}])${name === "james"
  ? `(?:(?:${GREETING}[\\s,!.]*)?${NAME}|${GREETING}[\\s,!.]+${HEARD})`
  : `${GREETING}[\\s,!.]*${OTHER_NAMES[name]}`}(?![\\p{L}\\p{N}])[\\s,.:!?-]*`, "iu");
const GREETED = new RegExp(`^${GREETING}(?![\\p{L}\\p{N}])|^${GREETING}(?=${NAME})`, "iu");
let wakeName: WakeName = "james";
let WAKE = wakeExpression(wakeName);
/** Gilt ab der nächsten Erkennung. */
export function setWakeName(value: unknown): void {
  wakeName = wakeNameOf(value);
  WAKE = wakeExpression(wakeName);
}

const LOOSE_GREETING = new RegExp(`(?<![\\p{L}\\p{N}])${GREETING}(?![\\p{L}\\p{N}])`, "iu");
const LOOSE_NAME = /(?<![\p{L}\p{N}])(?:j|dsch|tsch|sch|ch|g)\p{L}{1,4}s(?![\p{L}\p{N}])/iu;

/**
 * Könnte die schnelle, ungenauere Erkennung „Hey James“ gehört haben? Dann erkennt James dieselbe
 * Aufnahme noch einmal genau. Lieber einmal zu oft als ein überhörtes „Hey James“.
 */
export function mightBeWake(text: string): boolean {
  return WAKE.test(text) || LOOSE_GREETING.test(text) || (wakeName === "james" && LOOSE_NAME.test(text));
}

/** Kürzer gesprochen (ms) kann es kein „Hey James“ sein: Klopfen, Husten, ein Klick. */
export const MIN_WAKE_SPEECH_MS = 200;

/** So lange darf man nach einer gesprochenen Antwort ohne „Hey James“ weiterreden. */
export const FOLLOW_UP_MS = 10_000;
/** Nach einer Frage von James braucht man länger: erst überlegen, dann antworten. */
export const ANSWER_MS = 20_000;
const GOODBYE = /^(?:(?:okay|ok|gut|alles klar|nein|ne|nö|super|passt|danke|dankeschön|vielen dank|danke dir)[\s,.!]+)*(?:das war'?s|das wars|das war alles|das reicht|mehr nicht|(?:ich bin |wir sind )?fertig|(?:vielen |besten |lieben )?dank(?:e(?: ?schön| dir| sehr)?)?|tschüss|tschüs|ciao|bis später|bis dann|bis morgen|bis bald|gute nacht|auf wiedersehen|wiedersehen)(?:[\s,.!]+(?:schon|dann|erstmal|erst mal|für heute|danke|dir|james|ultron|friday|weekend))*[\s.!]*$/iu;

/** Zeit zum Weiterreden nach einer Antwort; 0 = das Gespräch ist zu Ende. */
export function followUpMs(said: string, answer: string): number {
  if (GOODBYE.test(said.trim())) return 0;
  return /\?["“»)\s]*$/u.test(answer) ? ANSWER_MS : FOLLOW_UP_MS;
}

/** Accept a command after the wake word, or during the short follow-up window. */
export function interpretWake(text: string, armedUntil: number, now: number, captureStart = now): { command: string; armedUntil: number } {
  // Whisper setzt gern Anführungszeichen oder Auslassungspunkte um kurze Sätze.
  const cleaned = text.trim().replace(/^[„"'»«…\s]+|[“"'»«\s]+$/gu, "");
  const match = WAKE.exec(cleaned);
  if (match) {
    let command = cleaned.slice(match.index + match[0].length).trim();
    // Name am Satzende („Wie geht's dir, James?“): Der Befehl ist der letzte Satz davor, früher Gesagtes zählt nicht.
    if (!command) {
      const before = cleaned.slice(0, match.index).replace(/[\s,;:–-]+$/u, "").split(/(?<=[.!?…])\s+/u).pop() ?? "";
      const asked = before && match[0].includes("?") && !/[?!.]$/u.test(before) ? before + "?" : before;
      // „Hey James“ mit Anrede kündigt an, was kommt: Davor Gesagtes ist nur dann gemeint, wenn es eine Frage ist.
      if (!GREETED.test(match[0]) || asked.endsWith("?")) command = asked;
    }
    return { command, armedUntil: command ? 0 : now + WAKE_WINDOW_MS };
  }
  if (captureStart < armedUntil && cleaned) return { command: cleaned, armedUntil: 0 };
  return { command: "", armedUntil: now < armedUntil ? armedUntil : 0 };
}

/** Grundrauschen ohne Messung; und höchstens so laut, damit lautes Sprechen immer durchkommt. */
const MIN_FLOOR = 0.0035;
const MAX_FLOOR = 0.03;

/** So schnell klingt der gemerkte Sprechpegel ab: nach dieser Zeit ist er halb so hoch. */
const VOICE_LEVEL_HALF_LIFE_MS = 9000;
/** Ein Rahmen zählt nach Sprechbeginn nur als Sprache, wenn er mindestens diesen Anteil des Sprechpegels erreicht. */
const VOICE_LEVEL_SHARE = 0.3;

/** Tracks one utterance. Two consecutive speech frames reject short clicks.
 * A lower release threshold keeps soft syllables attached to the same phrase.
 * After speech started, a frame must also reach part of the recent speech level: otherwise
 * steady background noise (fan, automatic gain of laptop microphones) never counts as a pause
 * and the recording would only end at its hard time limit. */
export class SpeechActivity {
  private floor: number;
  private quietest = Infinity;
  private frames = 0;
  private consecutive = 0;
  private lastSpeech: number | null = null;
  private firstSpeech: number | null = null;
  private previousFrame: number | null = null;
  private meteredMs = 0;
  private peakRms = 0;
  /** Recent speech level: follows loud frames at once, decays slowly in between. */
  private voiceLevel = 0;

  /** `floor`: Grundrauschen aus der vorigen Aufnahme, damit ein Lüfter nicht jedes Mal als Sprache zählt. */
  constructor(floor = MIN_FLOOR) {
    this.floor = Math.min(MAX_FLOOR, Math.max(MIN_FLOOR, floor));
  }

  /** Grundrauschen für die nächste Aufnahme: der leiseste Moment dieser Aufnahme. */
  get noiseFloor(): number {
    if (this.frames < 3) return this.floor;
    return Math.min(MAX_FLOOR, Math.max(MIN_FLOOR, this.quietest));
  }

  observe(rms: number, time: number): void {
    // The UI normally samples every 80–100 ms. A stalled or suspended meter
    // cannot vouch for what happened during the gap.
    const gap = this.previousFrame === null ? 0 : Math.max(0, time - this.previousFrame);
    if (this.previousFrame !== null) this.meteredMs += Math.min(120, gap);
    this.previousFrame = time;
    this.peakRms = Math.max(this.peakRms, rms);
    if (Number.isFinite(rms)) this.quietest = Math.min(this.quietest, rms);
    this.frames++;
    this.voiceLevel *= Math.pow(0.5, gap / VOICE_LEVEL_HALF_LIFE_MS);
    const threshold = this.lastSpeech === null
      ? Math.max(0.009, this.floor * 2.7)
      : Math.max(0.006, this.floor * 1.8, this.voiceLevel * VOICE_LEVEL_SHARE);
    if (rms >= threshold) {
      this.consecutive++;
      if (this.consecutive >= 2 || this.lastSpeech !== null) {
        this.firstSpeech ??= time;
        this.lastSpeech = time;
        this.voiceLevel = Math.max(this.voiceLevel, rms);
      }
    } else {
      this.consecutive = 0;
      this.floor += (rms - this.floor) * 0.1;
    }
  }

  /** Wie lange vom ersten bis zum letzten gesprochenen Moment (ms); 0 ohne Sprache. */
  get spokenMs(): number {
    return this.firstSpeech === null || this.lastSpeech === null ? 0 : this.lastSpeech - this.firstSpeech;
  }

  get detected(): boolean | null {
    if (this.lastSpeech !== null) return true;
    return this.frames >= 3 ? false : null;
  }

  /** Reject a manual recording only near digital silence (−80 dBFS).
   * The higher speech-onset threshold is for detecting pauses. */
  measuredSilence(durationMs: number): boolean {
    return this.frames >= 3 && this.peakRms < 0.0001 && durationMs - this.meteredMs <= 220;
  }

  /** Ein lauter Rahmen, der noch nicht als Sprache zählt: Vielleicht beginnt gerade jemand zu sprechen. */
  get maybeStarting(): boolean { return this.lastSpeech === null && this.consecutive > 0; }

  /** Erster gesprochener Moment; null ohne Sprache. */
  get firstSpeechAt(): number | null { return this.firstSpeech; }

  /** Letzter gesprochener Moment; null ohne Sprache. */
  get lastSpeechAt(): number | null { return this.lastSpeech; }

  finished(time: number, pauseMs: number): boolean {
    return this.lastSpeech !== null && time - this.lastSpeech >= pauseMs;
  }
}

/** So lange Stille (ms), dann beginnt die Erkennung schon, während die Sprechpause noch läuft. */
export const EARLY_RECOGNITION_MS = 300;
const QUESTION_PAUSE_MS = 800;
const LONGEST_SHORTENED_PAUSE_MS = 1300;

/** Eine erkennbar fertige Frage braucht nicht die ganze Sprechpause. Wer „Lang“ gewählt hat, behält sie. */
export function pauseAfter(text: string, pauseMs: number): number {
  const question = /\?[“"»«\s]*$/u.test(text) && text.trim().split(/\s+/).length >= 4;
  return question && pauseMs <= LONGEST_SHORTENED_PAUSE_MS ? Math.min(pauseMs, QUESTION_PAUSE_MS) : pauseMs;
}

export type CaptureMode = "off" | "once" | "wake" | "clap";
export type VoicePhase = "idle" | "opening" | "recording" | "transcribing";

/** Kleingeschrieben, ohne Satzzeichen und Höflichkeitswörter: „Ja, bitte!“ → „ja“. */
function plainWords(text: string): string[] {
  return text.toLowerCase()
    .replace(/[^\p{L}\p{N}\s']/gu, " ")
    .split(/\s+/)
    .filter(w => w && !["bitte", "mal", "jetzt", "doch", "james", "ultron", "friday", "weekend", "hey", "danke", "gerne", "gern", "einfach"].includes(w));
}

const YES = new Set(["ja", "jawohl", "jep", "jo", "yes", "okay", "ok", "klar", "genau", "passt", "einverstanden", "erlaubt", "erlaube", "erlauben",
  "freigeben", "genehmigt", "mach", "machs", "mach's", "machen", "los", "sicher", "natürlich", "richtig", "bestätigt", "bestätige"]);
const NO = new Set(["nein", "nee", "ne", "nö", "no", "nicht", "niemals", "stopp", "stop", "abbrechen", "abbruch", "ablehnen", "lehne", "halt", "lass", "keinesfalls", "falsch"]);

/**
 * Eine gesprochene Antwort auf eine Freigabe: true = ja, false = nein, null = keine klare Antwort.
 * Nur kurze Antworten zählen, damit ein langer Satz mit „ja“ darin nichts freigibt. Ein Nein wiegt schwerer.
 */
export function confirmAnswer(text: string): boolean | null {
  const words = plainWords(text);
  if (!words.length || words.length > 5) return null;
  if (words.some(w => NO.has(w)) || words.join(" ").includes("auf keinen fall")) return false;
  if (words.some(w => YES.has(w)) || words.join(" ") === "in ordnung") return true;
  return null;
}

export type AppCommand =
  | "mini" | "qr" | "stop" | "new_chat" | "settings" | "history" | "jobs" | "usage" | "money" | "models" | "memory" | "account" | "connections" | "wallet" | "learn" | "close"
  | "faster" | "slower" | "speak_on" | "speak_off" | "repeat" | "listen_off";

/** Kurze Sätze, die die App selbst erledigt, ohne die KI zu fragen. Wörter ohne Höflichkeitsformen. */
const APP_COMMANDS: [AppCommand, string[]][] = [
  ["stop", ["stopp", "stop", "halt", "sei still", "ruhe", "hör auf", "aufhören", "abbrechen", "psst", "pst", "schweig", "sei ruhig"]],
  ["new_chat", ["neues gespräch", "neuer chat", "neues thema", "neu anfangen", "von vorne", "fang neu an", "neustart", "gespräch löschen"]],
  ["settings", ["einstellungen", "einstellungen öffnen", "öffne einstellungen", "öffne die einstellungen", "zeig einstellungen", "zeig die einstellungen"]],
  ["mini", ["james mini", "öffne james mini", "mini öffnen", "öffne mini", "skydive", "skydive mini", "öffne skydive", "öffne skydive mini", "sky dive mini", "freefall", "free fall", "öffne freefall", "öffne free fall"]],
  ["qr", ["qr code", "qrcode", "qr code erstellen", "erstelle einen qr code", "öffne den qr code"]],
  ["history", ["verlauf", "verlauf öffnen", "öffne verlauf", "öffne den verlauf", "zeig verlauf", "zeig den verlauf", "alte gespräche", "gespeicherte gespräche"]],
  ["models", ["modelle", "modelle öffnen", "öffne modelle", "öffne die modelle", "zeig modelle", "zeig die modelle", "modell laden", "modelle laden"]],
  ["memory", ["gedächtnis", "gedächtnis öffnen", "öffne gedächtnis", "öffne das gedächtnis", "zeig gedächtnis", "zeig das gedächtnis", "dein gedächtnis"]],
  ["wallet", ["apple wallet", "wallet", "wallet öffnen", "öffne wallet", "öffne apple wallet", "wallet pass erstellen", "erstelle einen wallet pass", "neuer wallet pass", "pass für apple wallet erstellen"]],
  ["connections", ["verbindungen öffnen", "öffne verbindungen", "google verbinden", "verbinde google", "google workspace verbinden", "google einrichten"]],
  ["account", ["konto", "konto öffnen", "öffne konto", "öffne mein konto", "mein konto", "zeig mein konto", "konto und abgleich", "jetzt abgleichen"]],
  ["learn", ["lernen", "lernbereich", "lernen öffnen", "öffne lernen", "zeig lernen", "ich will lernen", "lass uns lernen", "schwächen üben", "meine schwächen"]],
  ["money", ["money engine", "money engine öffnen", "öffne money engine", "öffne die money engine", "zeig money engine", "zeig die money engine"]],
  ["close", ["schließen", "schließ", "zumachen", "alles schließen", "schließ alles", "fenster zu", "einstellungen schließen", "verlauf schließen", "panels schließen", "ansicht schließen"]],
  ["faster", ["schneller", "sprich schneller", "schneller sprechen", "schneller reden", "red schneller", "rede schneller"]],
  ["slower", ["langsamer", "sprich langsamer", "langsamer sprechen", "langsamer reden", "red langsamer", "rede langsamer"]],
  ["speak_on", ["vorlesen an", "vorlesen ein", "lies vor", "lies wieder vor", "antworten vorlesen", "sprich wieder"]],
  ["speak_off", ["vorlesen aus", "nicht mehr vorlesen", "nicht vorlesen", "nur text", "nur schreiben", "sprich nicht mehr"]],
  ["repeat", ["nochmal", "noch mal", "wiederhole", "wiederholen", "wiederhol das", "was hast du gesagt", "sag das nochmal", "sag das noch mal", "lies das nochmal", "lies das noch mal"]],
  ["listen_off", ["hör nicht mehr zu", "nicht mehr zuhören", "zuhören aus", "mikrofon aus", "hey james aus", "geh schlafen", "schlaf"]],
];

/** Welche App-Aktion meint dieser gesprochene Satz? null = an die KI weitergeben. */
export function appCommand(text: string): AppCommand | null {
  const said = plainWords(text).join(" ");
  if (!said || said.split(" ").length > 6) return null;
  for (const [command, phrases] of APP_COMMANDS) if (phrases.includes(said)) return command;
  return null;
}

/** Ein überlappender Satz kann die eigene Ausgabe sein. Nur Abbruchbefehle zulassen. */
export function safeDuringPlayback(text: string): boolean {
  const command = appCommand(text);
  return command === "stop" || command === "listen_off";
}

/** The state that the orb and the status line show. */
export function displayState(state: string, voice: VoicePhase, speaking: boolean, waiting = false): string {
  if (state === "thinking") return "thinking";
  // Das Mikrofon wartet nur auf den Namen: Alles andere verfällt, also nicht „Ich höre dich“ zeigen.
  if (waiting && voice === "recording") return speaking ? "speaking" : "waiting";
  if (voice === "recording") return "hearing";
  if (voice === "transcribing") return "transcribing";
  if (voice === "opening") return "listening";
  if (speaking) return "speaking";
  return state;
}

/**
 * Two short, loud impulses with a pause between them. Works on the peak level of short
 * blocks and never stores audio. The thresholds follow the background noise, and an
 * impulse counts as over once it fell well below its own peak, so room echo is tolerated.
 * Speech and music stay loud for longer and are ignored.
 */
export class DoubleClap {
  private floor = 0.01;
  private onset: number | null = null;
  private onsetPeak = 0;
  private first: number | null = null;
  /** After a long sound, wait for quiet before the next impulse can start. */
  private settling = false;

  sample(peak: number, now: number): boolean {
    const quiet = Math.max(0.04, this.floor * 2.5);
    if (this.settling) {
      if (peak < quiet) this.settling = false;
      return false;
    }
    if (this.onset === null) {
      if (peak >= Math.max(0.12, this.floor * 6)) {
        this.onset = now;
        this.onsetPeak = peak;
        return false;
      }
      this.floor += (peak - this.floor) * (peak < this.floor ? 0.2 : 0.02);
      return false;
    }
    this.onsetPeak = Math.max(this.onsetPeak, peak);
    // Still loud: a clap fades within a fraction of a second.
    if (peak > Math.max(quiet, this.onsetPeak * 0.25)) {
      if (now - this.onset > 200) {
        this.onset = null;
        this.first = null;
        this.settling = true;
      }
      return false;
    }
    const start = this.onset;
    this.onset = null;
    if (now - start > 200) { this.first = null; return false; }
    const gap = this.first === null ? Infinity : start - this.first;
    if (gap < 150) return false;
    if (gap <= 800) { this.first = null; return true; }
    this.first = start;
    return false;
  }
}
