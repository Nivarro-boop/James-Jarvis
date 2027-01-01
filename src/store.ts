// Zentraler UI-Zustand. Events vom Rust-Kern landen hier.

import { splitAlarm } from "./alarmLogic";
import { create } from "zustand";
import { getBackend, type CloudStatus } from "./backend";
import { canListen } from "./localStt";
import { appendMessage, assistantMessage, messagesFrom } from "./chatLogic";
import { batchAssistantDeltas } from "./assistantEvents";
import { contextChanged, permissionsFrom } from "./security";
import { base64ToBlob, isSpeaking, queueSpeech, stopVoice } from "./voiceOutput";
import { localVoiceLabel, nativeRate } from "./localTts";
import { localVoiceDownload, localVoiceStored, localVoiceSynthesize, localVoiceWarmUp, setVoiceMemoryMode } from "./voiceHost";
import { localVoice, type LocalVoice } from "./voiceChoice";
import { AnswerNarration, SPOKEN_BUDGET, speechPassages } from "./speech";
import type { EnduranceLimits, EnduranceProgress } from "./enduranceLogic";
import type { SendAttachment } from "./attachmentLogic";
import type { Activity, ChatMessage, Confirm, Panel, UiEvent } from "./types";
import { AUTOPILOT_IDLE, normalizeAutopilot, type AutopilotStatus } from "./earnings";
import type { AppCommand, CaptureMode, VoicePhase } from "./voiceLogic";
import { normalizeSummary, type UsageSummary } from "./usageLogic";
import { chime } from "./chime";
import { learnedText } from "./learnedText";

let initPromise: Promise<void> | null = null;
let clearing = false;
/** Zähler für Panels, die die Oberfläche selbst öffnet. */
let panelSeq = 0;

// Panels, von denen immer nur eines offen ist (neues ersetzt altes).
const SINGLETON = new Set(["wallet", "calendar", "weather", "clock", "notes", "tasks", "income", "calc", "limit", "memory", "web_results", "web_page", "files", "earning_research", "paid_work_plan", "payout_options", "flashcards", "quiz", "explain", "learn", "agents", "local_files", "reminders", "money_engine", "skills", "routines", "shopping", "school"]);

interface Store {
  ready: boolean;
  submitting: boolean;
  state: string;
  /** Phase der Mikrofonaufnahme; bestimmt mit, was Orb und Statuszeile zeigen. */
  voice: VoicePhase;
  captureMode: CaptureMode;
  /** Das Mikrofon wartet nur auf „Hey James“; sonst Gesagtes zählt nicht. */
  waitingForName: boolean;
  /** Wahr, solange die Systemstimme vorliest. */
  speaking: boolean;
  /** Sichtbares Gespräch, älteste Zeile zuerst. */
  messages: ChatMessage[];
  /** Wechselt mit dem Gespräch und beendet die aktuelle Aufnahme. */
  conversationVersion: number;
  activities: Activity[];
  panels: Panel[];
  focusedPanel: string | null;
  focusPanel: (id: string | null) => void;
  confirms: Confirm[];
  error: string | null;
  micLevel: number;
  /** Fortschritt des Stimm-Downloads (0 bis 1), null ohne Download. */
  voiceDownload: { label: string; part: number } | null;
  /** Zähler; jede Änderung startet oder beendet eine Aufnahme (siehe VoiceControl). */
  micToggle: number;
  toggleMic: () => void;
  settings: any;
  secrets: Record<string, boolean>;
  /** Verbrauch lokaler KI-Modelle; null, solange der Kern nichts meldet. */
  localUsage: UsageSummary | null;
  /** Stand des Autopiloten; kommt als Ereignis aus dem Kern. */
  autopilot: AutopilotStatus;
  /** Fortschritt des Modell-Downloads (0 bis 1); null, wenn keiner läuft oder der Anbieter keinen meldet. */
  modelDownload: number | null;
  /** Letzter Stand des Konto-Abgleichs aus dem Kern; null, bis einer gemeldet wird. */
  cloudStatus: CloudStatus | null;
  updateSettings: (settings: any) => void;
  init: () => Promise<void>;
  endurance: EnduranceProgress | null;
  send: (text: string, attachments?: SendAttachment[], endurance?: EnduranceLimits) => Promise<void>;
  cancel: () => Promise<void>;
  clearHistory: () => Promise<void>;
  /** Öffnet ein gespeichertes Gespräch; neue Fragen hängen daran an. */
  openConversation: (id: number) => Promise<void>;
  closePanel: (id: string) => void;
  /** Öffnet ein Panel ohne Werkzeug, etwa die Money Engine aus der Seitenleiste. */
  openPanel: (kind: string, title: string, data: unknown) => void;
  /** Letzter Stand der Money Engine; kommt als Ereignis aus dem Kern. */
  moneyEngine: any | null;
  showResearch: () => Promise<void>;
  /** Öffnet die fälligen Lernkarten direkt, ohne das Modell zu fragen. */
  showFlashcards: () => Promise<void>;
  answerConfirm: (id: string, approved: boolean) => Promise<void>;
  dismissError: () => void;
  /** Fällige Erinnerungen, bis der Nutzer sie wegklickt. */
  /** Banner oben rechts: fällige Erinnerungen, Routinen-Ergebnisse und was James dazugelernt hat. */
  alerts: { id: number; text: string; late: boolean; label?: string; kind?: "reminder" | "routine" | "learned" | "alarm" }[];
  /** Nummern bereits gemeldeter Erinnerungen; das Panel blendet sie aus. */
  firedReminders: number[];
  dismissAlert: (id: number) => void;
  /** Sprachbefehl für das Fenster (Einstellungen, Verlauf, Schließen); App.tsx führt ihn aus. */
  appRequest: { command: AppCommand; n: number } | null;
}

/** Tempo-Schritt für „schneller“ und „langsamer“; dieselben Grenzen wie der Regler in den Einstellungen. */
const RATE_STEP = 0.15;
const clampRate = (rate: number) => Math.round(Math.min(2, Math.max(0.6, rate)) * 100) / 100;

async function saveVoiceSetting(change: Record<string, unknown>) {
  const next = { ...useStore.getState().settings, ...change };
  try {
    await (await getBackend()).saveSettings(next);
    useStore.getState().updateSettings(next);
  } catch (e) { useStore.setState({ error: `Einstellung nicht gespeichert: ${String(e)}` }); }
}

/** Selbstständig-Modus ein- oder ausschalten: Danach fragt James nur noch bei folgenreichen Aktionen. */
export function setAutoMode(on: boolean): Promise<void> {
  const permissions = permissionsFrom(useStore.getState().settings.tool_permissions);
  return saveVoiceSetting({ tool_permissions: { ...permissions, auto: on } });
}

/** Führt einen App-Befehl lokal aus. */
export function runAppCommand(command: AppCommand): void {
  const store = useStore.getState();
  switch (command) {
    case "stop":
      stopReading();
      if (store.state === "thinking" || store.submitting) void store.cancel();
      break;
    case "new_chat":
      void store.clearHistory();
      break;
    case "faster":
    case "slower": {
      const rate = clampRate((store.settings.speech_rate ?? 1) + (command === "faster" ? RATE_STEP : -RATE_STEP));
      void saveVoiceSetting({ speech_rate: rate }).then(() => readAnswer(command === "faster" ? "So spreche ich schneller." : "So spreche ich langsamer."));
      break;
    }
    case "speak_on":
      void saveVoiceSetting({ speak: true }).then(() => readAnswer("Ich lese wieder vor."));
      break;
    case "speak_off":
      stopReading();
      void saveVoiceSetting({ speak: false });
      break;
    case "repeat": {
      const last = [...store.messages].reverse().find(m => m.role === "assistant" && m.text.trim());
      stopReading();
      if (last) readAnswer(last.text, 140);
      break;
    }
    default:
      useStore.setState({ appRequest: { command, n: (store.appRequest?.n ?? 0) + 1 } });
  }
}

/** Gleiche Einstellungen, unabhängig von der Reihenfolge der Felder. */
function sameSettings(a: unknown, b: unknown): boolean {
  const sorted = (value: unknown): unknown => Array.isArray(value) ? value.map(sorted)
    : value && typeof value === "object" ? Object.fromEntries(Object.keys(value).sort().map(k => [k, sorted((value as Record<string, unknown>)[k])]))
    : value;
  return JSON.stringify(sorted(a)) === JSON.stringify(sorted(b));
}

/** James stellt eine Freigabe auch laut, damit man sie ohne Blick auf den Bildschirm beantworten kann. */
function announceConfirm(confirm: Confirm) {
  if (useStore.getState().settings.speak === false) return;
  // Ohne Antwortwörter wie „ja“ oder „einverstanden“: Das eigene Echo darf die Freigabe nicht beantworten.
  const title = confirm.title.replace(/\s+/g, " ").trim().slice(0, 160);
  readAnswer(confirm.voice ? `${title}. Darf ich?` : `${title}. Das bestätigst du bitte mit einem Klick.`);
}

let voiceErrorShown = false;

let narration = new AnswerNarration(SPOKEN_BUDGET);

/** Stoppt auch später eintreffende Ansagen der laufenden Runde. */
export function stopReading() {
  narration.stop();
  stopVoice();
  syncSpeaking();
}

/** Zustand des lokalen Stimmmodells: true = bereit, false = fehlt, null = unbekannt. */
const localReady = new Map<LocalVoice, boolean>();
const downloading = new Set<LocalVoice>();
/** Laufende Vorbereitung je Stimme; eine Antwort wartet darauf, statt die Windows-Stimme zu nehmen. */
const localPreparing = new Map<LocalVoice, Promise<void>>();
/** So lange wartet eine Antwort beim ersten Start auf das Stimmmodell, bevor die Windows-Stimme einspringt. */
const LOCAL_VOICE_WAIT_MS = 30_000;
/** Bis wann Antworten noch auf das Stimmmodell warten. Die Frist gilt für alle Sätze zusammen,
 *  nicht je Satz: Sonst schwiege James bei einer langen Antwort minutenlang. */
const localWaitUntil = new Map<LocalVoice, number>();

/**
 * Prüft die lokale Stimme und lädt sie beim ersten Start im Hintergrund herunter.
 * Antworten warten bis zu zwei Minuten darauf; erst danach oder bei einem Fehler spricht die Windows-Stimme.
 */
export function prepareLocalVoice(settings: any, force = false): Promise<void> {
  const voice = localVoice(settings);
  const running = voice !== null ? localPreparing.get(voice) : undefined;
  if (running) return running;
  const work = prepareLocalVoiceNow(settings, force);
  if (voice !== null) {
    localPreparing.set(voice, work);
    void work.finally(() => { if (localPreparing.get(voice) === work) localPreparing.delete(voice); });
  }
  return work;
}

/** true, sobald die Stimme bereit ist; false nach einem Fehler oder nach `timeout`. */
async function waitForLocalVoice(voice: LocalVoice, settings: any, timeout: number): Promise<boolean> {
  if (localReady.get(voice) === true) return true;
  const until = localWaitUntil.get(voice) ?? Date.now() + timeout;
  localWaitUntil.set(voice, until);
  const remaining = until - Date.now();
  if (remaining <= 0) return false;
  const work = localPreparing.get(voice) ?? prepareLocalVoice(settings, true);
  await Promise.race([work.catch(() => {}), new Promise(resolve => setTimeout(resolve, remaining))]);
  return localReady.get(voice) === true;
}

async function prepareLocalVoiceNow(settings: any, force: boolean): Promise<void> {
  // Die Qwen-Stimme lädt ihr Modell im Stimm-Server; der startet hier schon im Hintergrund.
  if (settings.tts_engine === "qwen") {
    if (settings.speak !== false || force) void getBackend().then(b => b.voiceServerStart()).catch(() => {});
    return;
  }
  const voice = localVoice(settings);
  if (voice === null || (settings.speak === false && !force) || downloading.has(voice)) return;
  const stored = await localVoiceStored(voice);
  if (stored) { localReady.set(voice, true); localVoiceWarmUp(voice); return; }
  // Während des Downloads bleibt der Zustand offen, damit Antworten auf die Stimme warten.
  localReady.delete(voice);
  downloading.add(voice);
  const label = localVoiceLabel(voice);
  const report = (part: number) => useStore.setState({ voiceDownload: { label, part } });
  report(0);
  try {
    await localVoiceDownload(voice, report);
    localReady.set(voice, true);
    localVoiceWarmUp(voice);
  } catch (error) {
    localReady.set(voice, false);
    useStore.setState({ error: `Die lokale Stimme konnte nicht geladen werden: ${error instanceof Error ? error.message : String(error)} Bis dahin liest die Windows-Stimme vor.` });
  } finally {
    downloading.delete(voice);
    useStore.setState({ voiceDownload: null });
  }
}

/** Liest einen Text mit der gewählten Stimme, gleicher Aussprache und gleichem Tempo vor. */
export function readAnswer(text: string, firstPassage = 280) {
  if (!text.trim()) return;
  const { settings, secrets } = useStore.getState();
  const voice = localVoice(settings);
  // Auch während das Modell noch lädt: Die Antwort wartet auf die gewählte Stimme.
  const local = voice !== null && localReady.get(voice) !== false;
  const google = settings.tts_engine === "google" && secrets.gemini;
  const cloud = settings.tts_engine === "openai" && secrets.openai;
  const qwen = settings.tts_engine === "qwen";
  for (const passage of speechPassages(text, 280, firstPassage)) {
    queueSpeech(passage, {
      rate: settings.speech_rate ?? 1,
      voiceURI: settings.system_voice,
      gender: settings.voice_gender,
      // Fällt die Qwen-Stimme aus, spricht Martin weiter statt der Windows-Stimme.
      synthesize: qwen ? chunk => getBackend().then(b => b.voiceServerSpeak(chunk)).then(data => base64ToBlob(data, "audio/wav"))
        .catch(async error => {
          // Fällt die Qwen-Stimme aus, spricht die eigene Stimme weiter, sonst Martin.
          for (const fallback of ["james", "martin"] as const) if (await localVoiceStored(fallback)) return localVoiceSynthesize(chunk, fallback);
          throw error;
        })
        : local ? async chunk => {
          if (!await waitForLocalVoice(voice, settings, LOCAL_VOICE_WAIT_MS)) throw new Error("Das Stimmmodell ist noch nicht geladen.");
          return localVoiceSynthesize(chunk, voice, settings.speech_rate ?? 1);
        }
        : google ? chunk => getBackend().then(b => b.synthesizeSpeech(chunk)).then(data => base64ToBlob(data, "audio/wav"))
        : cloud ? chunk => getBackend().then(b => b.synthesizeSpeech(chunk)) : undefined,
      nativeRate: local && voice !== null && nativeRate(voice),
      onActivity: syncSpeaking,
      onError: error => {
        if (!voiceErrorShown) {
          voiceErrorShown = true;
          useStore.setState({ error: `${qwen ? "Qwen-Stimme" : local ? "Lokale Stimme" : google ? "Google-Stimme" : "OpenAI-Stimme"}: ${error instanceof Error ? error.message : String(error)} Die Windows-Stimme übernimmt.` });
        }
      },
    });
  }
}

/**
 * Lädt die lokale Stimme vor, sobald eine Antwort absehbar ist. Im Sparmodus gibt James sie nach
 * kurzer Ruhe frei; ohne Vorladen müsste der erste Satz dann erst auf das Stimmmodell warten.
 */
function warmVoice(): void {
  const { settings } = useStore.getState();
  if (settings.speak === false) return;
  const voice = localVoice(settings);
  if (voice !== null && localReady.get(voice) === true) localVoiceWarmUp(voice);
}

let lastWarm = 0;
/** Lädt das lokale Modell vor, höchstens einmal pro Minute (beim Klick ins Eingabefeld und beim Mikrofon, nie beim Start). */
export function warmLocalModel(): void {
  warmVoice();
  const now = Date.now();
  if (now - lastWarm < 60_000) return;
  lastWarm = now;
  void getBackend().then(backend => backend.warmLocalModel()).catch(() => {});
}

export const useStore = create<Store>((set, get) => ({
  ready: false,
  submitting: false,
  state: "idle",
  voice: "idle",
  captureMode: "off",
  waitingForName: false,
  speaking: false,
  messages: [],
  conversationVersion: 0,
  activities: [],
  panels: [],
  focusedPanel: null,
  focusPanel: (id) => set({ focusedPanel: id }),
  confirms: [],
  error: null,
  micLevel: 0,
  voiceDownload: null,
  micToggle: 0,
  toggleMic: () => {
    const { settings, secrets } = get();
    if (!settings.mic_enabled) { set({ error: "Mikrofon zuerst unter Einstellungen → Sprache aktivieren." }); return; }
    if (!canListen(settings, secrets)) { set({ error: "Unter Einstellungen → Sprache die lokale Erkennung wählen oder einen OpenAI-API-Schlüssel hinterlegen." }); return; }
    set({ micToggle: get().micToggle + 1 });
  },
  settings: {},
  secrets: {},
  localUsage: null,
  autopilot: AUTOPILOT_IDLE,
  modelDownload: null,
  cloudStatus: null,

  updateSettings: (settings) => {
    if (settings.speak === false) stopReading();
    if (contextChanged(get().settings, settings)) {
      stopReading();
      set({ messages: [], activities: [], panels: [], focusedPanel: null, confirms: [], conversationVersion: get().conversationVersion + 1 });
    }
    const previous = get().settings;
    set({ settings });
    setVoiceMemoryMode(settings.memory_mode);
    // Andere Einstellungen sollen kein bereits freigegebenes Sprachmodell neu laden.
    if (previous.speak !== settings.speak || previous.tts_engine !== settings.tts_engine
        || localVoice(previous) !== localVoice(settings)) void prepareLocalVoice(settings);
  },

  init: async () => {
    if (get().ready) return;
    if (!initPromise) initPromise = (async () => {
      let unsubscribe: (() => void) | undefined;
      try {
        const backend = await getBackend();
        const events = batchAssistantDeltas(ev => apply(ev, set, get));
        const unlisten = backend.onEvent(events.push);
        unsubscribe = () => { unlisten(); events.dispose(); };
        const boot = await backend.bootstrap();
        const warnings: string[] = Array.isArray(boot.warnings) ? boot.warnings : [];
        setVoiceMemoryMode(boot.settings?.memory_mode);
        set({ ready: true, settings: boot.settings ?? {}, secrets: boot.secrets ?? {}, localUsage: normalizeSummary(boot.local_usage), error: warnings.length ? warnings.join(" ") : null });
        // Wer James rufen kann, soll auf die erste Antwort nicht warten: Das lokale Modell liest schon vor.
        if (boot.settings?.wake_word || boot.settings?.voice_first) void backend.warmLocalModel().catch(() => {});
        // Die Stimme lädt erst beim ersten Vorlesen: Der Start bleibt schnell und braucht wenig Arbeitsspeicher.
      } catch (e) { unsubscribe?.(); set({ error: `Initialisierung: ${String(e)}` }); initPromise = null; }
    })();
    await initPromise;
  },

  endurance: null,
  send: async (text, attachments = [], endurance) => {
    text = text.trim();
    if (!text && attachments.length === 0) return;
    if (!get().ready || get().submitting || get().state === "thinking") {
      throw new Error("Bitte warte, bis James bereit ist.");
    }
    set({ submitting: true, error: null });
    stopReading();
    try { const backend = await getBackend(); await backend.send(text, attachments, endurance); }
    catch (e) { set({ error: String(e) }); throw e; }
    finally { set({ submitting: false }); }
  },

  cancel: async () => {
    stopReading();
    try { const backend = await getBackend(); await backend.cancel(); }
    catch (e) { set({ error: String(e) }); }
  },

  clearHistory: async () => {
    // Geht immer: Eine laufende Antwort bricht das Backend dafür ab.
    if (clearing) return;
    clearing = true;
    stopReading();
    try {
      const backend = await getBackend(); await backend.clearHistory();
      stopReading();
      if (get().messages.length || get().activities.length || get().panels.length) {
        set({ messages: [], activities: [], panels: [], focusedPanel: null, error: null, conversationVersion: get().conversationVersion + 1 });
      } else set({ error: null, focusedPanel: null });
    } catch (e) { set({ error: String(e) }); }
    finally { clearing = false; }
  },

  openConversation: async (id) => {
    if (get().submitting || get().state === "thinking") throw new Error("Bitte warte, bis die laufende Antwort beendet ist.");
    set({ submitting: true });
    try {
      const backend = await getBackend();
      const lines = await backend.openConversation(id);
      stopReading();
      set({ messages: messagesFrom(lines), activities: [], panels: [], focusedPanel: null, error: null, conversationVersion: get().conversationVersion + 1 });
    } finally { set({ submitting: false }); }
  },

  openPanel: (kind, title, data) => {
    const rest = get().panels.filter(p => p.kind !== kind);
    // Eine neue Kennung, damit ein erneut geöffnetes Panel (etwa Lernkarten eines anderen Stapels) frisch startet.
    const id = kind === "earning_research" || kind === "money_engine" ? kind : `${kind}-${++panelSeq}`;
    set({ panels: [{ id, kind, title, data }, ...rest].slice(0, 8), focusedPanel: kind === "wallet" ? id : null });
  },
  moneyEngine: null,
  closePanel: (id) => set({
    panels: get().panels.filter((p) => p.id !== id),
    focusedPanel: get().focusedPanel === id ? null : get().focusedPanel,
  }),

  showResearch: async () => {
    const existing = get().panels.find(p => p.kind === "earning_research");
    if (existing) {
      set({
        panels: [existing, ...get().panels.filter(p => p.id !== existing.id)],
        focusedPanel: existing.id,
      });
      return;
    }
    const version = get().conversationVersion;
    try {
      const data = await (await getBackend()).research("status");
      if (version !== get().conversationVersion) return;
      if (!get().panels.some(p => p.kind === "earning_research")) {
        apply({ type: "panel", id: "earning_research", kind: "earning_research", title: "Bezahlte Aufträge", data }, set, get);
      }
      set({ focusedPanel: "earning_research" });
    } catch (e) { set({ error: String(e) }); }
  },

  showFlashcards: async () => {
    try {
      const data = await (await getBackend()).flashcardsSession();
      apply({ type: "panel", id: "flashcards", kind: "flashcards", title: "Lernkarten", data }, set, get);
      set({ focusedPanel: "flashcards" });
    } catch (e) { set({ error: String(e) }); }
  },

  answerConfirm: async (id, approved) => {
    try {
      const backend = await getBackend();
      await backend.resolveConfirm(id, approved);
    } catch (e) { set({ error: `Bestätigung fehlgeschlagen: ${String(e)}` }); }
  },

  dismissError: () => set({ error: null }),
  alerts: [],
  firedReminders: [],
  dismissAlert: (id) => set({ alerts: get().alerts.filter(a => a.id !== id) }),
  appRequest: null,
}));

type Set = (partial: Partial<Store>) => void;

/** Reads the real state of the system voice; its events arrive just before the flags change. */
function syncSpeaking() {
  setTimeout(() => {
    const speaking = isSpeaking();
    if (useStore.getState().speaking !== speaking) useStore.setState({ speaking });
  }, 50);
}

function apply(ev: UiEvent, set: Set, get: () => Store) {
  switch (ev.type) {
    case "endurance":
      set({ endurance: ev.progress });
      break;
    case "state":
      set({ state: ev.state, ...(ev.state === "idle" && { endurance: null }) });
      syncSpeaking();
      break;
    case "user_text":
      narration = new AnswerNarration(SPOKEN_BUDGET);
      warmVoice();
      set({ messages: appendMessage(get().messages, { role: "user", text: ev.text, attachments: ev.attachments }), focusedPanel: null });
      break;
    case "assistant_delta": {
      const messages = assistantMessage(get().messages, ev.turn, (old) => old + ev.text);
      set({ messages });
      if (get().settings.speak !== false) readAnswer(narration.grow(messages[messages.length - 1].text), 140);
      break;
    }
    case "assistant_done":
      set({ messages: assistantMessage(get().messages, ev.turn, () => ev.text) });
      break;
    case "ticket_search":
      set({ messages: get().messages.map(m => m.role === "assistant" && m.turn === ev.turn
        ? { ...m, ticket: { query: ev.query, cinema: ev.cinema } } : m) });
      break;
    case "speak":
      if (get().settings.speak !== false) readAnswer(narration.finish(ev.text), 140);
      break;
    case "stop_speaking":
      stopReading();
      break;
    case "conversation_cleared":
      stopReading();
      set({ messages: [], activities: [], panels: [], focusedPanel: null, error: null, conversationVersion: get().conversationVersion + 1 });
      break;
    case "activity": {
      const rest = get().activities.filter((a) => a.id !== ev.id);
      const item: Activity = { id: ev.id, tool: ev.tool, label: ev.label, status: ev.status, detail: ev.detail };
      set({ activities: [item, ...rest].slice(0, 30) });
      break;
    }
    case "panel": {
      const rest = get().panels
        .filter((p) => p.id !== ev.id && !(SINGLETON.has(ev.kind) && p.kind === ev.kind))
        .map(p => ev.kind === "flashcards" && ev.data?.stats && p.kind === "learn"
          ? { ...p, data: { stats: ev.data.stats } } : p);
      const id = ev.kind === "earning_research" || ev.kind === "money_engine" ? ev.kind : ev.id;
      const panels = [{ id, kind: ev.kind, title: ev.title, data: ev.data }, ...rest].slice(0, 8);
      // Ein neues Werkzeugergebnis soll auch aus der Großansicht sichtbar sein.
      set({ panels, focusedPanel: ev.kind === "wallet" || get().focusedPanel === id ? id : null });
      break;
    }
    case "close_panels": {
      const panels = ev.kind ? get().panels.filter((p) => p.kind !== ev.kind) : [];
      set({ panels, focusedPanel: panels.some(p => p.id === get().focusedPanel) ? get().focusedPanel : null });
      break;
    }
    case "confirm": {
      const confirm = { id: ev.id, title: ev.title, detail: ev.detail, voice: ev.voice === true };
      set({ confirms: [...get().confirms, confirm] });
      announceConfirm(confirm);
      break;
    }
    case "confirm_resolved":
      set({ confirms: get().confirms.filter((c) => c.id !== ev.id) });
      break;
    case "mic_level":
      set({ micLevel: ev.level });
      break;
    case "error":
      set({ error: ev.message });
      break;
    case "reminder": {
      // Ein Wecker klingelt im Banner weiter, bis der Nutzer ihn ausschaltet (ReminderAlerts).
      const { alarm, text } = splitAlarm(ev.text);
      const label = alarm ? (ev.late ? "Verpasster Wecker" : "Wecker") : undefined;
      set({
        alerts: [...get().alerts.filter(a => a.id !== ev.id), { id: ev.id, text, late: ev.late, ...(alarm ? { label, kind: "alarm" as const } : {}) }].slice(-5),
        firedReminders: [...get().firedReminders, ev.id].slice(-200),
      });
      chime(true, 4);
      if (get().settings.speak !== false) readAnswer(alarm ? `${label}: ${text}` : `${ev.late ? "Verpasste Erinnerung" : "Erinnerung"}: ${text}`);
      break;
    }
    case "local_usage":
      set({ localUsage: normalizeSummary(ev.usage) });
      break;
    case "autopilot":
      set({ autopilot: normalizeAutopilot(ev.status) });
      break;
    case "money_engine":
      set({ moneyEngine: ev.status });
      break;
    case "learned": {
      const text = learnedText(ev.facts, ev.skills);
      if (text) set({ alerts: [...get().alerts, { id: -Date.now(), text, late: false, label: "James hat dazugelernt", kind: "learned" as const }].slice(-5) });
      break;
    }
    case "routine": {
      const text = ev.text.length > 400 ? ev.text.slice(0, 400) + " …" : ev.text;
      set({ alerts: [...get().alerts, { id: -Date.now(), text, late: false, label: `Routine: ${ev.prompt}`, kind: "routine" as const }].slice(-5) });
      chime(true, 2);
      if (get().settings.speak !== false) readAnswer(ev.text);
      break;
    }
    case "download":
      if (ev.name === "model") set({ modelDownload: ev.done ? null : Math.min(1, Math.max(0, Number(ev.progress) || 0)) });
      break;
    case "cloud":
      set({ cloudStatus: ev.status });
      break;
    case "settings_changed":
      // Auch Änderungen aus dem Konto-Abgleich (Name, Stadt, Stimme) sofort übernehmen.
      // Nach eigenem Speichern ist der Stand schon da; dann nichts doppelt laden.
      void getBackend().then(b => b.bootstrap()).then(boot => {
        if (boot?.settings && !sameSettings(boot.settings, get().settings)) get().updateSettings(boot.settings);
      }).catch(() => {});
      break;
    default:
      break;
  }
}
