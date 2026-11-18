// Brücke zum Rust-Kern. Im echten Fenster über Tauri-IPC; im Browser (Vite-Dev
// ohne Tauri) über einen Mock, damit Oberfläche und Panels auch so testbar sind.

import { simpleCalc } from "./chatLogic";
import type { UiEvent } from "./types";

type Listener = (ev: UiEvent) => void;
export interface MemoryEntry { id: number; fact: string; created: string }
export interface ConversationInfo { id: number; title: string; updated: string }
export interface StoredLine { role: string; text: string }

interface Backend {
  bootstrap(): Promise<any>;
  screenshotText(image: string): Promise<string>;
  send(text: string): Promise<void>;
  cancel(): Promise<void>;
  resolveConfirm(id: string, approved: boolean): Promise<void>;
  saveSettings(settings: any): Promise<void>;
  setSecret(key: string, value: string): Promise<boolean>;
  checkApiKey(provider: string, value: string): Promise<void>;
  clearHistory(): Promise<void>;
  transcribeAudio(audio: string, mime: string): Promise<string>;
  synthesizeSpeech(text: string): Promise<string>;
  listMemory(): Promise<MemoryEntry[]>;
  deleteMemory(id: number): Promise<boolean>;
  listConversations(): Promise<ConversationInfo[]>;
  openConversation(id: number): Promise<StoredLine[]>;
  deleteConversation(id: number): Promise<boolean>;
  connectChatgpt(): Promise<void>;
  disconnectChatgpt(): Promise<void>;
  chatgptModels(): Promise<{slug: string; display_name: string}[]>;
  connectGoogle(): Promise<void>;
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
    screenshotText: image => invoke("screenshot_text", { image }),
    send: (text) => invoke("send_message", { text }),
    cancel: () => invoke("cancel_turn"),
    resolveConfirm: (id, approved) => invoke("resolve_confirm", { id, approved }),
    saveSettings: (settings) => invoke("save_settings", { settings }),
    setSecret: (key, value) => invoke("set_secret", { key, value }),
    checkApiKey: (provider, value) => invoke("check_api_key", { provider, value }),
    clearHistory: () => invoke("clear_history"),
    transcribeAudio: (audio, mime) => invoke("transcribe_audio", { audio, mime }),
    synthesizeSpeech: (text) => invoke("synthesize_speech", { text }),
    listMemory: () => invoke("list_memory"),
    deleteMemory: (id) => invoke("delete_memory", { id }),
    listConversations: () => invoke("list_conversations"),
    openConversation: (id) => invoke("open_conversation", { id }),
    deleteConversation: (id) => invoke("delete_conversation", { id }),
    connectChatgpt: () => invoke("connect_chatgpt"),
    disconnectChatgpt: () => invoke("disconnect_chatgpt"),
    chatgptModels: () => invoke("chatgpt_models"),
    connectGoogle: () => invoke("connect_google"),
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
  let settings: any = { user_name: "", city: "", provider: "chatgpt", models: { openai: "gpt-6-luna", anthropic: "claude-sonnet-5-5", gemini: "gemini-2.5-flash" }, setup_done: false, speak: false, mic_enabled: false, wake_word: false, hotkey: "Alt+J", autostart: false };
  let secrets: Record<string, boolean> = {};
  let memory: MemoryEntry[] = [{ id: 1, fact: "Wohnt in Wien.", created: "2026-11-10 09:00" }];
  let memoryId = 1;
  // Gespeicherte Gespräche der Demo; nur im Speicher dieses Fensters.
  const stamp = () => new Date().toISOString().slice(0, 16).replace("T", " ");
  let conversations: (ConversationInfo & { lines: StoredLine[] })[] = [{
    id: 1, title: "Wie wird das Wetter in Wien?", updated: "2026-11-14 18:30",
    lines: [{ role: "user", text: "Wie wird das Wetter in Wien?" }, { role: "assistant", text: "In Wien sind es **7 Grad**, teils bewölkt." }],
  }];
  let conversationId = 1;
  let currentConversation: number | null = null;
  const remember = (question: string, reply: string) => {
    if (settings.save_history === false) return;
    let entry = conversations.find((c) => c.id === currentConversation);
    if (!entry) {
      entry = { id: ++conversationId, title: question.length > 60 ? `${question.slice(0, 59)}…` : question, updated: stamp(), lines: [] };
      conversations = [entry, ...conversations];
      currentConversation = entry.id;
    }
    entry.lines.push({ role: "user", text: question }, { role: "assistant", text: reply });
    entry.updated = stamp();
  };
  let asked = "";
  const pause = async (ms: number) => {
    const end = Date.now() + ms;
    while (Date.now() < end && !cancelled) await new Promise((r) => setTimeout(r, 50));
  };
  // Wie ein echtes Modell: die Antwort kommt Wort für Wort.
  const answer = async (id: number, text: string) => {
    for (const part of text.match(/\S+\s*/g) ?? []) {
      if (cancelled) return;
      emit({ type: "assistant_delta", turn: id, text: part });
      await new Promise((r) => setTimeout(r, 28));
    }
    if (cancelled) return;
    // Wie der Rust-Kern: die fertige Antwort geht zum Vorlesen.
    emit({ type: "speak", turn: id, text });
    emit({ type: "assistant_done", turn: id, text });
    remember(asked, text);
  };
  const run = async (id: number, text: string) => {
    asked = text;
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
      if (!cancelled) await answer(id, "In Wien sind es **7 Grad**, teils bewölkt.");
    } else if (/link|öffne/i.test(text)) {
      const activity = "a" + id;
      const confirm = "c" + id;
      emit({ type: "activity", id: activity, tool: "open_link", label: "Link im Browser öffnen", status: "running", detail: null });
      emit({ type: "confirm", id: confirm, title: "Link im Browser öffnen", detail: "Werkzeug: open_link\n\n{\n  \"url\": \"https://de.wikipedia.org/wiki/Wien\"\n}" });
      const approved = await new Promise<boolean>((resolve) => confirms.set(confirm, resolve));
      confirms.delete(confirm);
      emit({ type: "confirm_resolved", id: confirm });
      emit({ type: "activity", id: activity, tool: "open_link", label: "Link im Browser öffnen", status: approved ? "done" : "denied", detail: null });
      if (!cancelled) await answer(id, approved ? "Geöffnet: [Wien in der Wikipedia](https://de.wikipedia.org/wiki/Wien)." : "In Ordnung, ich öffne nichts.");
    } else if (/spät|uhr/i.test(text)) {
      const now = new Date();
      const time = now.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });
      const date = now.toLocaleDateString("de-DE", { weekday: "long", day: "2-digit", month: "2-digit", year: "numeric" });
      emit({ type: "activity", id: "a" + id, tool: "clock", label: "Uhrzeit", status: "done", detail: `${time} Uhr` });
      emit({ type: "panel", id: "p" + id, kind: "clock", title: "Uhr", data: { time, date } });
      if (!cancelled) await answer(id, `Es ist **${time} Uhr**.`);
    } else if (/aufgabe/i.test(text)) {
      const tasks = [
        { id: 3, text: "Angebot an Kundin schicken", done: false, created: "" },
        { id: 2, text: "Rechnung November schreiben", done: false, created: "" },
        { id: 1, text: "Steuerunterlagen sammeln", done: true, created: "" },
      ];
      emit({ type: "activity", id: "a" + id, tool: "list_tasks", label: "Aufgaben anzeigen", status: "done", detail: "3 Aufgaben" });
      emit({ type: "panel", id: "p" + id, kind: "tasks", title: "Aufgaben", data: { tasks } });
      if (!cancelled) await answer(id, "Zwei Aufgaben sind offen, eine ist erledigt.");
    } else if (/einnahme/i.test(text)) {
      const entries = [
        { id: 2, amount: 1250, source: "Webdesign", date: "2026-11-12", note: "" },
        { id: 1, amount: 480.5, source: "Beratung", date: "2026-11-03", note: "" },
      ];
      emit({ type: "activity", id: "a" + id, tool: "list_income", label: "Einnahmen anzeigen", status: "done", detail: "2 Einträge" });
      emit({ type: "panel", id: "p" + id, kind: "income", title: "Einnahmen", data: { entries, total: 1730.5, since: "2026-11-01" } });
      if (!cancelled) await answer(id, "Im November sind es bisher **1.730,50 €**.");
    } else if (/recherchier|im internet|im web|google.*such|such.*google/i.test(text)) {
      const query = text.replace(/^.*?(recherchiere|suche)( im (internet|web))?( nach)?/i, "").trim() || "Hermes Agent";
      emit({ type: "activity", id: "a" + id, tool: "web_search", label: `Websuche: ${query}`, status: "running", detail: null });
      await pause(700);
      const hits = [
        { title: "Hermes Agent – offizielle Seite", url: "https://hermes-agent.nousresearch.com/", snippet: "Ein freier, selbstlernender KI-Agent mit Gedächtnis und Skills." },
        { title: "NousResearch/hermes-agent auf GitHub", url: "https://github.com/NousResearch/hermes-agent", snippet: "Quelltext, Dokumentation und Releases." },
      ];
      emit({ type: "panel", id: "p" + id, kind: "web_results", title: "Websuche", data: { query, hits } });
      emit({ type: "activity", id: "a" + id, tool: "web_search", label: `Websuche: ${query}`, status: "done", detail: "2 Treffer" });
      if (!cancelled) await answer(id, `Ich habe **im Hintergrund** nach „${query}“ gesucht – ohne den Browser zu öffnen. Zwei Treffer stehen rechts.`);
    } else if (/drive|dateien/i.test(text)) {
      emit({ type: "activity", id: "a" + id, tool: "drive_search", label: "Drive durchsuchen", status: "done", detail: "2 Dateien" });
      emit({ type: "panel", id: "p" + id, kind: "files", title: "Drive", data: { files: [
        { id: "1", name: "Angebot Kundin.docx", mimeType: "application/vnd.google-apps.document", modifiedTime: "2026-11-12T10:00:00Z", webViewLink: "https://docs.google.com/" },
        { id: "2", name: "Rechnungen 2026", mimeType: "application/vnd.google-apps.spreadsheet", modifiedTime: "2026-11-03T08:30:00Z", webViewLink: "https://docs.google.com/spreadsheets/" },
      ] } });
      if (!cancelled) await answer(id, "In Drive habe ich **zwei Dateien** gefunden. Das ist nur die Demo; in der Desktop-App brauchst du dafür die Google-Verbindung.");
    } else if (/merk dir/i.test(text)) {
      const fact = text.replace(/^.*?merk dir[,:]?\s*(dass\s+)?/i, "").trim() || "Mag kurze Antworten.";
      const activity = "a" + id;
      const confirm = "c" + id;
      emit({ type: "activity", id: activity, tool: "remember", label: `Merken: ${fact}`, status: "running", detail: null });
      emit({ type: "confirm", id: confirm, title: `Merken: ${fact}`, detail: `Werkzeug: remember\n\n${JSON.stringify({ fact }, null, 2)}` });
      const approved = await new Promise<boolean>((resolve) => confirms.set(confirm, resolve));
      confirms.delete(confirm);
      emit({ type: "confirm_resolved", id: confirm });
      if (approved) {
        memory = [...memory, { id: ++memoryId, fact, created: new Date().toISOString().slice(0, 16).replace("T", " ") }];
        emit({ type: "panel", id: "p" + id, kind: "memory", title: "Gedächtnis", data: { entries: memory } });
      }
      emit({ type: "activity", id: activity, tool: "remember", label: `Merken: ${fact}`, status: approved ? "done" : "denied", detail: null });
      if (!cancelled) await answer(id, approved ? "Ist gemerkt." : "In Ordnung, ich merke mir das nicht.");
    } else if (/was weißt du|gedächtnis/i.test(text)) {
      emit({ type: "panel", id: "p" + id, kind: "memory", title: "Gedächtnis", data: { entries: memory } });
      if (!cancelled) await answer(id, memory.length ? `Ich weiß ${memory.length === 1 ? "eine Sache" : `${memory.length} Dinge`} über dich:\n\n${memory.map((m) => `- ${m.fact}`).join("\n")}` : "Noch nichts. Sag zum Beispiel: *Merk dir, dass ich Kaffee schwarz trinke.*");
    } else if (/notiz/i.test(text)) {
      const notes = [
        { id: 2, text: "Geschenk für Mama besorgen", created: "14.11.2026" },
        { id: 1, text: "Idee: Newsletter im Dezember", created: "09.11.2026" },
      ];
      emit({ type: "activity", id: "a" + id, tool: "list_notes", label: "Notizen anzeigen", status: "done", detail: "2 Notizen" });
      emit({ type: "panel", id: "p" + id, kind: "notes", title: "Notizen", data: { notes } });
      if (!cancelled) await answer(id, "Du hast **zwei Notizen**.");
    } else if (simpleCalc(text)) {
      const calc = simpleCalc(text)!;
      emit({ type: "activity", id: "a" + id, tool: "calc", label: `Rechnen: ${calc.expr}`, status: "done", detail: calc.result });
      emit({ type: "panel", id: "p" + id, kind: "calc", title: "Rechnen", data: calc });
      if (!cancelled) await answer(id, `${calc.expr} = **${calc.result}**`);
    } else if (/code|skript/i.test(text)) {
      if (!cancelled) await answer(id, "So sieht ein Code-Block aus:\n\n```js\nconst gruss = \"Hallo\";\nconsole.log(gruss);\n```\n\nDer Knopf oben rechts kopiert ihn.");
    } else if (/kannst du/i.test(text)) {
      if (!cancelled) await answer(id, "In der Desktop-App kann ich zum Beispiel:\n\n- Wetter, Uhrzeit und Rechnen\n- Notizen, Aufgaben und Einnahmen merken\n- Wikipedia durchsuchen und Links öffnen\n- Gmail und Kalender lesen, nach deiner Freigabe\n\nDas hier ist die Demo ohne KI.");
    } else if (/lang|warte/i.test(text)) {
      await pause(8000);
      if (!cancelled) await answer(id, "Das hat gedauert. Mit „Stopp“ lässt sich eine Antwort abbrechen.");
    } else if (!cancelled) {
      await answer(id, "Mock-Modus aktiv. Im echten Fenster antwortet dein gewähltes Modell.\n\nProbier: *Recherchiere Hermes Agent*, *Meine Drive-Dateien*, *Merk dir, dass …*, *Was weißt du über mich?*, *Wetter*, *Aufgaben*, *Notizen*, *Einnahmen*, *12 * 3,5*, *Link öffnen* oder *lange Antwort*.");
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
    checkApiKey: async () => { throw new Error("Die Schlüsselprüfung ist nur in der Desktop-App verfügbar."); },
    clearHistory: async () => { currentConversation = null; },
    listConversations: async () => [...conversations].sort((a, b) => b.updated.localeCompare(a.updated) || b.id - a.id).map(({ id, title, updated }) => ({ id, title, updated })),
    openConversation: async (id) => {
      const entry = conversations.find((c) => c.id === id);
      if (!entry) throw new Error("Dieses Gespräch gibt es nicht mehr.");
      currentConversation = id;
      return [...entry.lines];
    },
    deleteConversation: async (id) => {
      const before = conversations.length;
      conversations = conversations.filter((c) => c.id !== id);
      if (currentConversation === id) currentConversation = null;
      return conversations.length < before;
    },
    listMemory: async () => memory,
    deleteMemory: async (id) => { const before = memory.length; memory = memory.filter((m) => m.id !== id); return memory.length < before; },
    synthesizeSpeech: async () => { throw new Error("Die OpenAI-Stimme ist nur in der Desktop-App verfügbar."); },
    transcribeAudio: async () => { throw new Error("Spracherkennung ist nur in der Desktop-App verfügbar."); },
    connectChatgpt: async () => { throw new Error("Nur in der Desktop-App verfügbar."); },
    screenshotText: async () => { throw new Error("Die lokale Texterkennung ist in der Windows-App verfügbar."); },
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
