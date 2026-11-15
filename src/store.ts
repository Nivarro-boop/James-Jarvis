// Zentraler UI-Zustand. Events vom Rust-Kern landen hier.

import { create } from "zustand";
import { getBackend } from "./backend";
import { appendMessage, assistantMessage } from "./chatLogic";
import { contextChanged } from "./security";
import { speakText } from "./speech";
import type { Activity, ChatMessage, Confirm, Panel, UiEvent } from "./types";
import type { VoicePhase } from "./voiceLogic";

let initPromise: Promise<void> | null = null;
// Panels, von denen immer nur eines offen ist (neues ersetzt altes).
const SINGLETON = new Set(["weather", "clock", "notes", "tasks", "income", "calc", "limit"]);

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
  settings: any;
  secrets: Record<string, boolean>;
  updateSettings: (settings: any) => void;
  init: () => Promise<void>;
  send: (text: string) => Promise<void>;
  cancel: () => Promise<void>;
  clearHistory: () => Promise<void>;
  closePanel: (id: string) => void;
  answerConfirm: (id: string, approved: boolean) => Promise<void>;
  dismissError: () => void;
}

function stopSpeaking() {
  if (typeof speechSynthesis !== "undefined") speechSynthesis.cancel();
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
  settings: {},
  secrets: {},

  updateSettings: (settings) => {
    if (!settings.speak) stopSpeaking();
    if (contextChanged(get().settings, settings)) {
      stopSpeaking();
      set({ messages: [], activities: [], panels: [], confirms: [] });
    }
    set({ settings });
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
    const speaking = typeof speechSynthesis !== "undefined" && (speechSynthesis.speaking || speechSynthesis.pending);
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
      if (get().settings.speak) speakText(ev.text, get().settings.system_voice, false, syncSpeaking);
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
