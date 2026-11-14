// Brücke zum Rust-Kern. Im echten Fenster über Tauri-IPC; im Browser (Vite-Dev
// ohne Tauri) über einen Mock, damit Oberfläche und Panels auch so testbar sind.

import type { UiEvent } from "./types";

type Listener = (ev: UiEvent) => void;

interface Backend {
  bootstrap(): Promise<any>;
  send(text: string): Promise<void>;
  cancel(): Promise<void>;
  resolveConfirm(id: string, approved: boolean): Promise<void>;
  saveSettings(settings: any): Promise<void>;
  setSecret(key: string, value: string): Promise<boolean>;
  clearHistory(): Promise<void>;
  transcribeAudio(audio: string, mime: string): Promise<string>;
  connectChatgpt(): Promise<void>;
  disconnectChatgpt(): Promise<void>;
  chatgptModels(): Promise<{slug: string; display_name: string}[]>;
  connectGoogle(clientId: string, clientSecret: string): Promise<void>;
  disconnectGoogle(): Promise<void>;
  openUrl(url: string): Promise<void>;
  minimize(): void;
  hide(): void;
  close(): void;
  onEvent(fn: Listener): () => void;
}

const hasTauri = typeof (globalThis as any).__TAURI_INTERNALS__ !== "undefined";

async function realBackend(): Promise<Backend> {
  const { invoke } = await import("@tauri-apps/api/core");
  const { listen } = await import("@tauri-apps/api/event");
  const listeners: Listener[] = [];
  await listen<UiEvent>("jarvis", (e) => listeners.forEach((fn) => fn(e.payload)));
  return {
    bootstrap: () => invoke("get_bootstrap"),
    send: (text) => invoke("send_message", { text }),
    cancel: () => invoke("cancel_turn"),
    resolveConfirm: (id, approved) => invoke("resolve_confirm", { id, approved }),
    saveSettings: (settings) => invoke("save_settings", { settings }),
    setSecret: (key, value) => invoke("set_secret", { key, value }),
    clearHistory: () => invoke("clear_history"),
    transcribeAudio: (audio, mime) => invoke("transcribe_audio", { audio, mime }),
    connectChatgpt: () => invoke("connect_chatgpt"),
    disconnectChatgpt: () => invoke("disconnect_chatgpt"),
    chatgptModels: () => invoke("chatgpt_models"),
    connectGoogle: (clientId, clientSecret) => invoke("connect_google", { clientId, clientSecret }),
    disconnectGoogle: () => invoke("disconnect_google"),
    openUrl: (url) => invoke("open_url", { url }),
    minimize: () => void invoke("window_minimize"),
    hide: () => void invoke("window_hide"),
    close: () => void invoke("window_close"),
    onEvent: (fn) => {
      listeners.push(fn);
      return () => { const index = listeners.indexOf(fn); if (index >= 0) listeners.splice(index, 1); };
    },
  };
}

// Mock für den Browser: spielt kurze Dialoge nach (Wetter, Link mit Freigabe,
// lange Antwort zum Stoppen). Wie der Rust-Kern kehrt `send` sofort zurück.
function mockBackend(): Backend {
  const listeners: Listener[] = [];
  const emit = (ev: UiEvent) => listeners.forEach((fn) => fn(ev));
  let turn = 0;
  let busy = false;
  let cancelled = false;
  const confirms = new Map<string, (approved: boolean) => void>();
  let settings: any = { user_name: "", city: "Wien", provider: "mock", models: { openai: "gpt-4.1-mini" }, setup_done: false, speak: false, mic_enabled: false, wake_word: false, hotkey: "Alt+J", autostart: false };
  let secrets: Record<string, boolean> = {};
  const pause = async (ms: number) => {
    const end = Date.now() + ms;
    while (Date.now() < end && !cancelled) await new Promise((r) => setTimeout(r, 50));
  };
  const answer = (id: number, text: string) => {
    emit({ type: "assistant_delta", turn: id, text });
    emit({ type: "assistant_done", turn: id, text });
  };
  const run = async (id: number, text: string) => {
    emit({ type: "user_text", text, source: "chat" });
    emit({ type: "state", state: "thinking" });
    await pause(400);
    if (/wetter/i.test(text)) {
      const activity = "a" + id;
      emit({ type: "activity", id: activity, tool: "get_weather", label: "Wetter: Wien", status: "running", detail: null });
      await pause(500);
      emit({
        type: "panel", id: "p" + id, kind: "weather", title: "Wetter — Wien",
        data: { city: "Wien", temp: 7, feels: 4, wind: 12, humidity: 72, desc: "teils bewölkt", icon: "⛅" },
      });
      emit({ type: "activity", id: activity, tool: "get_weather", label: "Wetter: Wien", status: "done", detail: "7 °C" });
      if (!cancelled) answer(id, "In Wien sind es **7 Grad**, teils bewölkt.");
    } else if (/link|öffne/i.test(text)) {
      const activity = "a" + id;
      const confirm = "c" + id;
      emit({ type: "activity", id: activity, tool: "open_link", label: "Link im Browser öffnen", status: "running", detail: null });
      emit({ type: "confirm", id: confirm, title: "Link im Browser öffnen", detail: "Werkzeug: open_link\n\n{\n  \"url\": \"https://de.wikipedia.org/wiki/Wien\"\n}" });
      const approved = await new Promise<boolean>((resolve) => confirms.set(confirm, resolve));
      confirms.delete(confirm);
      emit({ type: "confirm_resolved", id: confirm });
      emit({ type: "activity", id: activity, tool: "open_link", label: "Link im Browser öffnen", status: approved ? "done" : "denied", detail: null });
      if (!cancelled) answer(id, approved ? "Geöffnet: [Wien in der Wikipedia](https://de.wikipedia.org/wiki/Wien)." : "In Ordnung, ich öffne nichts.");
    } else if (/lang|warte/i.test(text)) {
      await pause(8000);
      if (!cancelled) answer(id, "Das hat gedauert. Mit „Stopp“ lässt sich eine Antwort abbrechen.");
    } else if (!cancelled) {
      answer(id, "Mock-Modus aktiv. Im echten Fenster antwortet dein gewähltes Modell.\n\nProbier: *Wetter*, *Link öffnen* oder *lange Antwort*.");
    }
    if (cancelled) emit({ type: "assistant_done", turn: id, text: "Antwort abgebrochen." });
    emit({ type: "state", state: "idle" });
  };
  return {
    bootstrap: async () => ({
      settings,
      secrets,
      tools: ["get_weather", "clock", "add_note"],
      warnings: [],
    }),
    send: async (text) => {
      if (busy) throw new Error("Bitte warte, bis die laufende Antwort beendet ist.");
      busy = true;
      cancelled = false;
      turn++;
      void run(turn, text).finally(() => { busy = false; });
    },
    cancel: async () => {
      cancelled = true;
      confirms.forEach((resolve) => resolve(false));
    },
    resolveConfirm: async (id, approved) => { confirms.get(id)?.(approved); },
    saveSettings: async (value) => { settings = value; },
    setSecret: async (key, value) => { secrets[key.replace("_api_key", "")] = !!value; return !!value; },
    clearHistory: async () => {},
    transcribeAudio: async () => { throw new Error("Spracherkennung ist nur in der Desktop-App verfügbar."); },
    connectChatgpt: async () => { throw new Error("Nur in der Desktop-App verfügbar."); },
    disconnectChatgpt: async () => {},
    chatgptModels: async () => [],
    connectGoogle: async () => { throw new Error("Nur in der Desktop-App verfügbar."); },
    disconnectGoogle: async () => {},
    openUrl: async (url) => void window.open(url, "_blank", "noopener"),
    minimize: () => {},
    hide: () => {},
    close: () => {},
    onEvent: (fn) => {
      listeners.push(fn);
      return () => { const index = listeners.indexOf(fn); if (index >= 0) listeners.splice(index, 1); };
    },
  };
}

let singleton: Promise<Backend> | null = null;
export function getBackend(): Promise<Backend> {
  if (!singleton) singleton = (hasTauri ? realBackend() : Promise.resolve(mockBackend()))
    .catch(error => { singleton = null; throw error; });
  return singleton;
}

export type { Backend };
