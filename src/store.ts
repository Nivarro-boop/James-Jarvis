// Zentraler UI-Zustand. Events vom Rust-Kern landen hier.

import { create } from "zustand";
import { getBackend } from "./backend";
import { appendMessage, assistantMessage, messagesFrom } from "./chatLogic";
import { contextChanged } from "./security";
import { base64ToBlob, isSpeaking, queueSpeech, stopVoice } from "./voiceOutput";
import { localVoiceDownload, localVoiceStored, localVoiceSynthesize, localVoiceWarmUp } from "./localTts";
import { localVoice, speakableEnd, type LocalVoice } from "./voiceChoice";
import { speechPassages } from "./speech";
import type { Activity, ChatMessage, Confirm, Panel, UiEvent } from "./types";
import type { CaptureMode, VoicePhase } from "./voiceLogic";

let initPromise: Promise<void> | null = null;

// Panels, von denen immer nur eines offen ist (neues ersetzt altes).
const SINGLETON = new Set(["weather", "clock", "notes", "tasks", "income", "calc", "limit", "memory", "web_results", "web_page", "files", "earning_research", "paid_work_plan", "payout_options"]);

interface Store {
  ready: boolean;
  submitting: boolean;
  state: string;
  /** Phase der Mikrofonaufnahme; bestimmt mit, was Orb und Statuszeile zeigen. */
  voice: VoicePhase;
  captureMode: CaptureMode;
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
  voiceDownload: number | null;
  /** Zähler; jede Änderung startet oder beendet eine Aufnahme (siehe VoiceControl). */
  micToggle: number;
  toggleMic: () => void;
  settings: any;
  secrets: Record<string, boolean>;
  updateSettings: (settings: any) => void;
  init: () => Promise<void>;
  send: (text: string) => Promise<void>;
  cancel: () => Promise<void>;
  clearHistory: () => Promise<void>;
  /** Öffnet ein gespeichertes Gespräch; neue Fragen hängen daran an. */
  openConversation: (id: number) => Promise<void>;
  closePanel: (id: string) => void;
  showResearch: () => Promise<void>;
  answerConfirm: (id: string, approved: boolean) => Promise<void>;
  dismissError: () => void;
}

let voiceErrorShown = false;

/** Vorlesen einer wachsenden Antwort: bis zu welchem Zeichen der Runde schon gesprochen wurde. */
let streamed = { turn: -1, spoken: 0 };

function stopSpeaking() {
  streamed = { turn: -1, spoken: 0 };
  stopVoice();
}

/** Zustand des lokalen Stimmmodells: true = bereit, false = fehlt, null = unbekannt. */
const localReady = new Map<LocalVoice, boolean>();
const downloading = new Set<LocalVoice>();

/**
 * Prüft die lokale Stimme und lädt sie beim ersten Start im Hintergrund herunter.
 * Bis dahin spricht die Windows-Stimme, ohne Fehlermeldung.
 */
export async function prepareLocalVoice(settings: any, force = false): Promise<void> {
  // Die Qwen-Stimme lädt ihr Modell im Stimm-Server; der startet hier schon im Hintergrund.
  if (settings.tts_engine === "qwen") {
    if (settings.speak !== false || force) void getBackend().then(b => b.voiceServerStart()).catch(() => {});
    return;
  }
  const voice = localVoice(settings);
  if (voice === null || (settings.speak === false && !force) || downloading.has(voice)) return;
  const stored = await localVoiceStored(voice);
  localReady.set(voice, stored);
  if (stored) { localVoiceWarmUp(voice); return; }
  downloading.add(voice);
  useStore.setState({ voiceDownload: 0 });
  try {
    await localVoiceDownload(voice, part => useStore.setState({ voiceDownload: part }));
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
  const { settings, secrets } = useStore.getState();
  const voice = localVoice(settings);
  const local = voice !== null && localReady.get(voice) === true;
  const cloud = settings.tts_engine === "openai" && secrets.openai;
  const qwen = settings.tts_engine === "qwen";
  for (const passage of speechPassages(text, 280, firstPassage)) {
    queueSpeech(passage, {
      rate: settings.speech_rate ?? 1,
      voiceURI: settings.system_voice,
      gender: settings.voice_gender,
      // Fällt die Qwen-Stimme aus, spricht Martin weiter statt der Windows-Stimme.
      synthesize: qwen ? chunk => getBackend().then(b => b.voiceServerSpeak(chunk)).then(data => base64ToBlob(data, "audio/wav"))
        .catch(async error => { if (await localVoiceStored("martin")) return localVoiceSynthesize(chunk, "martin"); throw error; })
        : local ? chunk => localVoiceSynthesize(chunk, voice)
        : cloud ? chunk => getBackend().then(b => b.synthesizeSpeech(chunk)) : undefined,
      onActivity: syncSpeaking,
      onError: error => {
        if (!voiceErrorShown) {
          voiceErrorShown = true;
          useStore.setState({ error: `${qwen ? "Qwen-Stimme" : local ? "Lokale Stimme" : "OpenAI-Stimme"}: ${error instanceof Error ? error.message : String(error)} Die Windows-Stimme übernimmt.` });
        }
      },
    });
  }
}

/** Liest fertige Sätze schon, während die Antwort noch geschrieben wird. */
function speakGrowing(turn: number, text: string, final: boolean) {
  if (streamed.turn !== turn) streamed = { turn, spoken: 0 };
  const end = final ? text.length : speakableEnd(text, streamed.spoken);
  // Ganz kurze Stücke warten auf mehr Text, damit die Stimme nicht stockt.
  if (!final && end - streamed.spoken < 24) return;
  const part = text.slice(streamed.spoken, end);
  const first = streamed.spoken === 0;
  streamed.spoken = end;
  // Der erste Satz kommt kurz, damit die lokale Stimme schnell anfängt.
  if (part.trim()) readAnswer(part, first ? 140 : 280);
}

export const useStore = create<Store>((set, get) => ({
  ready: false,
  submitting: false,
  state: "idle",
  voice: "idle",
  captureMode: "off",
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
    if (!secrets.openai) { set({ error: "Für Spracheingabe unter Einstellungen → Sprache einen OpenAI API-Schlüssel hinterlegen." }); return; }
    set({ micToggle: get().micToggle + 1 });
  },
  settings: {},
  secrets: {},

  updateSettings: (settings) => {
    if (settings.speak === false) stopSpeaking();
    if (contextChanged(get().settings, settings)) {
      stopSpeaking();
      set({ messages: [], activities: [], panels: [], focusedPanel: null, confirms: [], conversationVersion: get().conversationVersion + 1 });
    }
    set({ settings });
    void prepareLocalVoice(settings);
  },

  init: async () => {
    if (get().ready) return;
    if (!initPromise) initPromise = (async () => {
      let unsubscribe: (() => void) | undefined;
      try {
        const backend = await getBackend();
        unsubscribe = backend.onEvent((ev) => apply(ev, set, get));
        const boot = await backend.bootstrap();
        const warnings: string[] = Array.isArray(boot.warnings) ? boot.warnings : [];
        set({ ready: true, settings: boot.settings ?? {}, secrets: boot.secrets ?? {}, error: warnings.length ? warnings.join(" ") : null });
        void prepareLocalVoice(boot.settings ?? {});
      } catch (e) { unsubscribe?.(); set({ error: `Initialisierung: ${String(e)}` }); initPromise = null; }
    })();
    await initPromise;
  },

  send: async (text) => {
    text = text.trim();
    if (!text) return;
    if (!get().ready || get().submitting || get().state === "thinking") {
      throw new Error("Bitte warte, bis James bereit ist.");
    }
    set({ submitting: true, error: null });
    stopSpeaking();
    try { const backend = await getBackend(); await backend.send(text); }
    catch (e) { set({ error: String(e) }); throw e; }
    finally { set({ submitting: false }); }
  },

  cancel: async () => {
    stopSpeaking();
    try { const backend = await getBackend(); await backend.cancel(); }
    catch (e) { set({ error: String(e) }); }
  },

  clearHistory: async () => {
    if (get().submitting || get().state === "thinking") return;
    set({ submitting: true });
    try {
      const backend = await getBackend(); await backend.clearHistory();
      stopSpeaking();
      set({ messages: [], activities: [], panels: [], focusedPanel: null, error: null, conversationVersion: get().conversationVersion + 1 });
    } catch (e) { set({ error: String(e) }); }
    finally { set({ submitting: false }); }
  },

  openConversation: async (id) => {
    if (get().submitting || get().state === "thinking") throw new Error("Bitte warte, bis die laufende Antwort beendet ist.");
    set({ submitting: true });
    try {
      const backend = await getBackend();
      const lines = await backend.openConversation(id);
      stopSpeaking();
      set({ messages: messagesFrom(lines), activities: [], panels: [], focusedPanel: null, error: null, conversationVersion: get().conversationVersion + 1 });
    } finally { set({ submitting: false }); }
  },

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

  answerConfirm: async (id, approved) => {
    try {
      const backend = await getBackend();
      await backend.resolveConfirm(id, approved);
    } catch (e) { set({ error: `Bestätigung fehlgeschlagen: ${String(e)}` }); }
  },

  dismissError: () => set({ error: null }),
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
    case "state":
      set({ state: ev.state });
      syncSpeaking();
      break;
    case "user_text":
      set({ messages: appendMessage(get().messages, { role: "user", text: ev.text }), focusedPanel: null });
      break;
    case "assistant_delta": {
      const messages = assistantMessage(get().messages, ev.turn, (old) => old + ev.text);
      set({ messages });
      if (get().settings.speak !== false) speakGrowing(ev.turn, messages[messages.length - 1].text, false);
      break;
    }
    case "assistant_done":
      set({ messages: assistantMessage(get().messages, ev.turn, () => ev.text) });
      break;
    case "speak": {
      if (get().settings.speak === false) break;
      const last = get().messages[get().messages.length - 1];
      // Die fertige Antwort: nur den noch nicht gesprochenen Rest vorlesen.
      if (streamed.turn === ev.turn && last?.role === "assistant" && last.turn === ev.turn
        && last.text.trimEnd().endsWith(ev.text.trim())) speakGrowing(ev.turn, last.text, true);
      else readAnswer(ev.text);
      break;
    }
    case "stop_speaking":
      stopSpeaking();
      break;
    case "conversation_cleared":
      stopSpeaking();
      set({ messages: [], activities: [], panels: [], focusedPanel: null, error: null, conversationVersion: get().conversationVersion + 1 });
      break;
    case "activity": {
      const rest = get().activities.filter((a) => a.id !== ev.id);
      const item: Activity = { id: ev.id, tool: ev.tool, label: ev.label, status: ev.status, detail: ev.detail };
      set({ activities: [item, ...rest].slice(0, 30) });
      break;
    }
    case "panel": {
      const rest = get().panels.filter((p) => p.id !== ev.id && !(SINGLETON.has(ev.kind) && p.kind === ev.kind));
      const id = ev.kind === "earning_research" ? "earning_research" : ev.id;
      const panels = [{ id, kind: ev.kind, title: ev.title, data: ev.data }, ...rest].slice(0, 8);
      // Ein neues Werkzeugergebnis soll auch aus der Großansicht sichtbar sein.
      set({ panels, focusedPanel: get().focusedPanel === id ? id : null });
      break;
    }
    case "close_panels": {
      const panels = ev.kind ? get().panels.filter((p) => p.kind !== ev.kind) : [];
      set({ panels, focusedPanel: panels.some(p => p.id === get().focusedPanel) ? get().focusedPanel : null });
      break;
    }
    case "confirm":
      set({ confirms: [...get().confirms, { id: ev.id, title: ev.title, detail: ev.detail }] });
      break;
    case "confirm_resolved":
      set({ confirms: get().confirms.filter((c) => c.id !== ev.id) });
      break;
    case "mic_level":
      set({ micLevel: ev.level });
      break;
    case "error":
      set({ error: ev.message });
      break;
    default:
      break;
  }
}
