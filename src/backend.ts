// Brücke zum Rust-Kern. Im echten Fenster über Tauri-IPC; im Browser (Vite-Dev
// ohne Tauri) über einen Mock, damit Oberfläche und Panels auch so testbar sind.

import type { UiEvent } from "./types";

type Listener = (ev: UiEvent) => void;

interface Backend {
  bootstrap(): Promise<any>;
  send(text: string): Promise<void>;
  resolveConfirm(id: string, approved: boolean): Promise<void>;
  saveSettings(settings: any): Promise<void>;
  setSecret(key: string, value: string): Promise<boolean>;
  clearHistory(): Promise<void>;
  openUrl(url: string): Promise<void>;
  minimize(): void;
  hide(): void;
  close(): void;
  onEvent(fn: Listener): void;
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
    resolveConfirm: (id, approved) => invoke("resolve_confirm", { id, approved }),
    saveSettings: (settings) => invoke("save_settings", { settings }),
    setSecret: (key, value) => invoke("set_secret", { key, value }),
    clearHistory: () => invoke("clear_history"),
    openUrl: (url) => invoke("open_url", { url }),
    minimize: () => void invoke("window_minimize"),
    hide: () => void invoke("window_hide"),
    close: () => void invoke("window_close"),
    onEvent: (fn) => listeners.push(fn),
  };
}

// Mock für den Browser: spielt einen kleinen Wetter-Dialog nach.
function mockBackend(): Backend {
  const listeners: Listener[] = [];
  const emit = (ev: UiEvent) => listeners.forEach((fn) => fn(ev));
  let turn = 0;
  return {
    bootstrap: async () => ({
      settings: { user_name: "", city: "Wien", provider: "mock", setup_done: true, speak: false, mic_enabled: false },
      secrets: {},
      tools: ["get_weather", "clock", "add_note"],
    }),
    send: async (text) => {
      turn++;
      emit({ type: "user_text", text, source: "chat" });
      emit({ type: "state", state: "thinking" });
      await new Promise((r) => setTimeout(r, 400));
      if (/wetter/i.test(text)) {
        const id = "a" + turn;
        emit({ type: "activity", id, tool: "get_weather", label: "Wetter: Wien", status: "running", detail: null });
        await new Promise((r) => setTimeout(r, 500));
        emit({
          type: "panel", id: "p" + turn, kind: "weather", title: "Wetter — Wien",
          data: { city: "Wien", temp: 7, feels: 4, wind: 12, humidity: 72, desc: "teils bewölkt", icon: "⛅" },
        });
        emit({ type: "activity", id, tool: "get_weather", label: "Wetter: Wien", status: "done", detail: "7 °C" });
        const msg = "In Wien sind es 7 Grad, teils bewölkt.";
        emit({ type: "assistant_delta", turn, text: msg });
        emit({ type: "assistant_done", turn, text: msg });
      } else {
        const msg = "Mock-Modus aktiv. Im echten Fenster antwortet dein gewähltes Modell.";
        emit({ type: "assistant_delta", turn, text: msg });
        emit({ type: "assistant_done", turn, text: msg });
      }
      emit({ type: "state", state: "idle" });
    },
    resolveConfirm: async () => {},
    saveSettings: async () => {},
    setSecret: async () => true,
    clearHistory: async () => {},
    openUrl: async (url) => void window.open(url, "_blank"),
    minimize: () => {},
    hide: () => {},
    close: () => {},
    onEvent: (fn) => listeners.push(fn),
  };
}

let singleton: Backend | null = null;
export async function getBackend(): Promise<Backend> {
  if (singleton) return singleton;
  singleton = hasTauri ? await realBackend() : mockBackend();
  return singleton;
}

export type { Backend };
