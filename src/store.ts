// Zentraler UI-Zustand. Events vom Rust-Kern landen hier.

import { create } from "zustand";
import { getBackend } from "./backend";
import type { Activity, Confirm, Panel, UiEvent } from "./types";

// Panels, von denen immer nur eines offen ist (neues ersetzt altes).
const SINGLETON = new Set(["weather", "clock", "notes", "calc", "limit"]);

interface Store {
  ready: boolean;
  state: string;
  userText: string;
  assistantText: string;
  activities: Activity[];
  panels: Panel[];
  confirms: Confirm[];
  error: string | null;
  micLevel: number;
  settings: any;
  init: () => Promise<void>;
  send: (text: string) => Promise<void>;
  closePanel: (id: string) => void;
  answerConfirm: (id: string, approved: boolean) => Promise<void>;
  dismissError: () => void;
}

export const useStore = create<Store>((set, get) => ({
  ready: false,
  state: "idle",
  userText: "",
  assistantText: "",
  activities: [],
  panels: [],
  confirms: [],
  error: null,
  micLevel: 0,
  settings: {},

  init: async () => {
    if (get().ready) return;
    const backend = await getBackend();
    backend.onEvent((ev) => apply(ev, set, get));
    const boot = await backend.bootstrap();
    set({ ready: true, settings: boot.settings ?? {} });
  },

  send: async (text) => {
    const backend = await getBackend();
    set({ assistantText: "", error: null });
    await backend.send(text);
  },

  closePanel: (id) => set({ panels: get().panels.filter((p) => p.id !== id) }),

  answerConfirm: async (id, approved) => {
    const backend = await getBackend();
    await backend.resolveConfirm(id, approved);
  },

  dismissError: () => set({ error: null }),
}));

type Set = (partial: Partial<Store>) => void;

function apply(ev: UiEvent, set: Set, get: () => Store) {
  switch (ev.type) {
    case "state":
      set({ state: ev.state });
      break;
    case "user_text":
      set({ userText: ev.text, assistantText: "" });
      break;
    case "assistant_delta":
      set({ assistantText: get().assistantText + ev.text });
      break;
    case "assistant_done":
      set({ assistantText: ev.text });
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
