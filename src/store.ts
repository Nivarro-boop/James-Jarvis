// Zentraler UI-Zustand. Events vom Rust-Kern landen hier.

import { create } from "zustand";
import { getBackend } from "./backend";
import { appendMessage, assistantMessage, messagesFrom } from "./chatLogic";
import { contextChanged } from "./security";
import { isSpeaking, queueSpeech, stopVoice } from "./voiceOutput";
import { piperSynthesize, piperWarmUp } from "./piperVoice";
import { speechText, spokenForm } from "./speech";
import type { Activity, ChatMessage, Confirm, Panel, UiEvent } from "./types";
import type { VoicePhase } from "./voiceLogic";

let initPromise: Promise<void> | null = null;

function savedVoiceMode(): boolean {
  try { return localStorage.getItem("jarvis.voiceMode") === "1"; } catch { return false; }
}
// Panels, von denen immer nur eines offen ist (neues ersetzt altes).
const SINGLETON = new Set(["weather", "clock", "notes", "tasks", "income", "calc", "limit", "memory", "web_results", "web_page", "files"]);

interface Store {
  ready: boolean;
  submitting: boolean;
  state: string;
  /** Phase der Mikrofonaufnahme; bestimmt mit, was Orb und Statuszeile zeigen. */
  voice: VoicePhase;
  /** Wahr, solange die Systemstimme vorliest. */
  speaking: boolean;
  /** Sichtbares Gespräch, älteste Zeile zuerst. */
  messages: ChatMessage[];
  activities: Activity[];
  panels: Panel[];
  confirms: Confirm[];
  error: string | null;
  micLevel: number;
  /** Sprachmodus: kein Textfeld, Orb antippen zum Sprechen, Antworten werden immer vorgelesen. */
  voiceMode: boolean;
  /** Zähler; jede Änderung startet oder beendet eine Aufnahme (siehe VoiceControl). */
  micToggle: number;
  setVoiceMode: (on: boolean) => void;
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
  answerConfirm: (id: string, approved: boolean) => Promise<void>;
  dismissError: () => void;
}

function stopSpeaking() {
  stopVoice();
}
let voiceErrorShown = false;

/** Lokale Stimme vorladen, sobald feststeht, dass vorgelesen wird. */
function warmVoice(settings: any, voiceMode: boolean) {
  if (settings.tts_engine === "piper" && (settings.speak || voiceMode)) piperWarmUp(settings.voice_gender ?? "");
}

export const useStore = create<Store>((set, get) => ({
  ready: false,
  submitting: false,
  state: "idle",
  voice: "idle",
  speaking: false,
  messages: [],
  activities: [],
  panels: [],
  confirms: [],
  error: null,
  micLevel: 0,
  voiceMode: savedVoiceMode(),
  micToggle: 0,
  setVoiceMode: (on) => {
    try { localStorage.setItem("jarvis.voiceMode", on ? "1" : "0"); } catch { /* ohne Speicher bleibt es bei dieser Sitzung */ }
    if (!on) stopSpeaking();
    set({ voiceMode: on });
    warmVoice(get().settings, on);
  },
  toggleMic: () => {
    const { settings, secrets } = get();
    if (!settings.mic_enabled) { set({ error: "Mikrofon zuerst unter Einstellungen → Sprache aktivieren." }); return; }
    if (!secrets.openai) { set({ error: "Für Spracheingabe unter Einstellungen → Sprache einen OpenAI API-Schlüssel hinterlegen." }); return; }
    set({ micToggle: get().micToggle + 1 });
  },
  settings: {},
  secrets: {},

  updateSettings: (settings) => {
    if (!settings.speak) stopSpeaking();
    if (contextChanged(get().settings, settings)) {
      stopSpeaking();
      set({ messages: [], activities: [], panels: [], confirms: [] });
    }
    set({ settings });
    warmVoice(settings, get().voiceMode);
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
        warmVoice(boot.settings ?? {}, get().voiceMode);
      } catch (e) { unsubscribe?.(); set({ error: `Initialisierung: ${String(e)}` }); initPromise = null; }
    })();
    await initPromise;
  },

  send: async (text) => {
    text = text.trim();
    if (!text) return;
    if (!get().ready || get().submitting || get().state === "thinking") {
      throw new Error("Bitte warte, bis Jarvis bereit ist.");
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
    try {
      const backend = await getBackend(); await backend.clearHistory();
      stopSpeaking();
      set({ messages: [], activities: [], panels: [], error: null });
    } catch (e) { set({ error: String(e) }); }
  },

  openConversation: async (id) => {
    if (get().submitting || get().state === "thinking") throw new Error("Bitte warte, bis die laufende Antwort beendet ist.");
    const backend = await getBackend();
    const lines = await backend.openConversation(id);
    stopSpeaking();
    set({ messages: messagesFrom(lines), activities: [], panels: [], error: null });
  },

  closePanel: (id) => set({ panels: get().panels.filter((p) => p.id !== id) }),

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
      set({ messages: appendMessage(get().messages, { role: "user", text: ev.text }) });
      break;
    case "assistant_delta":
      set({ messages: assistantMessage(get().messages, ev.turn, (old) => old + ev.text) });
      break;
    case "assistant_done":
      set({ messages: assistantMessage(get().messages, ev.turn, () => ev.text) });
      break;
    case "speak":
      if (get().settings.speak || get().voiceMode) {
        const { settings, secrets } = get();
        const cloud = settings.tts_engine === "openai" && secrets.openai;
        const local = settings.tts_engine === "piper";
        const spoken = spokenForm(speechText(ev.text));
        if (!spoken) break;
        queueSpeech(ev.text, {
          voiceURI: settings.system_voice,
          gender: settings.voice_gender,
          synthesize: local ? () => piperSynthesize(spoken, settings.voice_gender ?? "")
            : cloud ? (text) => getBackend().then((b) => b.synthesizeSpeech(text)) : undefined,
          onActivity: syncSpeaking,
          onError: (error) => { if (!voiceErrorShown) { voiceErrorShown = true; set({ error: `${local ? "Lokale Stimme" : "OpenAI-Stimme"}: ${String(error)} Systemstimme springt ein.` }); } },
        });
      }
      break;
    case "stop_speaking":
      stopSpeaking();
      break;
    case "activity": {
      const rest = get().activities.filter((a) => a.id !== ev.id);
      const item: Activity = { id: ev.id, tool: ev.tool, label: ev.label, status: ev.status, detail: ev.detail };
      set({ activities: [item, ...rest].slice(0, 30) });
      break;
    }
    case "panel": {
      const rest = get().panels.filter((p) => p.id !== ev.id && !(SINGLETON.has(ev.kind) && p.kind === ev.kind));
      set({ panels: [{ id: ev.id, kind: ev.kind, title: ev.title, data: ev.data }, ...rest].slice(0, 8) });
      break;
    }
    case "close_panels":
      set({ panels: ev.kind ? get().panels.filter((p) => p.kind !== ev.kind) : [] });
      break;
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
