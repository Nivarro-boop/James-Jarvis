// Brücke zum Rust-Kern. Im echten Fenster über Tauri-IPC; im Browser (Vite-Dev
// ohne Tauri) über einen Mock, damit Oberfläche und Panels auch so testbar sind.

import type { WalletDraft, WalletOptions, WalletShare, WalletPhase } from "./walletLogic";
import type { GoogleAccess, GoogleStatus, GoogleCheck } from "./workspaceAccess";
import { simpleCalc } from "./chatLogic";
import { contextChanged } from "./security";
import type { MiniTask, MiniView, MiniWindow } from "./miniLogic";
import type { EnduranceLimits } from "./enduranceLogic";
import type { Job, UiEvent } from "./types";
import { emptyTotals, type UsageSummary } from "./usageLogic";
import { duePhrase, schedule, type CardState, type Flashcard, type FlashcardSession, type Grade, type StudyStats } from "./learnLogic";
import { earningIntent, previewBudget, type PlanRequest, type PaidPlan, type ResearchAction, type ResearchStatus, moneyQuestion } from "./earnings";
import { detectAttachmentKind, localRoutePreview, validateAttachmentFile, type AttachmentSummary, type ExtractedAttachment, type RoutePreview, type SendAttachment } from "./attachmentLogic";

type Listener = (ev: UiEvent) => void;
export type VoiceServerStatus = { installed: boolean; running: boolean; ready: boolean; device: string; error: string };

export interface MemoryEntry { id: number; fact: string; created: string }
/** Kurzfassung eines früheren Gesprächs im Gesprächsgedächtnis. */
export interface EpisodeEntry { id: number; updated: string; summary: string }
export interface SkillEntry { id: number; name: string; use_when: string; steps: string; uses: number; source: string; updated: string }
/** Alles, was James sich merkt. */
export interface MemoryOverview {
  enabled: boolean;
  episodes_enabled: boolean;
  facts: MemoryEntry[];
  episodes: EpisodeEntry[];
  skills: SkillEntry[];
  max_facts: number;
}
export interface ConversationInfo { id: number; title: string; updated: string }
export interface StoredLine { role: string; text: string }
export interface Connector { id: string; name: string; kind: "stdio" | "http"; command: string; args: string[]; url: string; enabled: boolean }
export interface ConnectorStatus { id: string; name: string; ok: boolean; tools: string[]; error: string; has_token: boolean }
/** Treffer der Modellsuche auf Hugging Face (GGUF, für Ollama). */
export interface HubModel { id: string; downloads: number; likes: number; updated: string; gated: boolean; task: string }
/** Ladbare Variante: `model` ist der Name für Ollama (`hf.co/autor/repo:Q4_K_M`). */
export interface HubVariant { quant: string; size: number; parts: number; model: string }
export interface HubDetails { id: string; gated: boolean; license: string; task: string; variants: HubVariant[] }
export interface InstalledModel { name: string; size: number; modified: string; family: string; params: string; quant: string; chat: boolean }
export interface SystemInfo { vram: number; ram: number; disk_free: number }
export interface OllamaState { installed: boolean; running: boolean; models: InstalledModel[]; pulling: { model: string; progress: number; kind?: "pull" | "compress" } | null; system: SystemInfo }
/** Modell der eingebauten Engine auf diesem PC; bei mehrteiligen Modellen der erste Teil. */
export interface EngineFile { file: string; size: number; quant: string; incomplete: boolean }
/** Was die eingebaute Engine gerade im Arbeitsspeicher hält. */
export interface EngineLoaded { file: string; size: number; context: number }
export interface EngineState { files: EngineFile[]; loaded: EngineLoaded | null; pulling: { model: string; progress: number; kind?: "pull" | "compress" } | null; system: SystemInfo; gpu: boolean; folder: string }
/** Ein Modell, das Ollama gerade im Speicher hält: `model` ist der Name für Ollama, `name` der installierte. */
export interface LoadedModel { model: string; name: string; size: number; vram: number }
/** Konto bei Supabase; enthält nie Tokens. */
/** Anonyme Nutzungsstatistik: Zustimmung und was gezählt ist. */
export interface TelemetryStatus {
  /** In diesen Build ist ein Statistik-Server eingebaut. */
  available: boolean;
  /** "" = noch nicht gefragt, "on" = erlaubt, "off" = abgelehnt. */
  consent: "" | "on" | "off";
  install_id: string;
  version: string;
  os: string;
  pending: { day: string; counts: Record<string, number> }[];
}
export interface MistakeResult { deck: string; added: number; known: number; stats: StudyStats }
export interface CloudStatus {
  configured: boolean; builtin: boolean; url: string; signed_in: boolean; email: string; auto: boolean;
  syncing: boolean; last_sync: number; error: string; summary: string; pending: number; stored: Record<string, number>;
}

interface Backend {
  planWork(request: PlanRequest): Promise<PaidPlan>;
  research(action: ResearchAction, durationSeconds?: number): Promise<ResearchStatus>;
  /** Autopilot: arbeitet allein und reicht höchstens drei Pull Requests ein. */
  autopilot(action: "start" | "stop" | "status" | "check", durationSeconds?: number): Promise<unknown>;
  /** Selbstfinanzierte Läufe ein/aus, Anteil der Einnahmen für neue Läufe, KI-Preis je Million Tokens (USD). */
  autopilotConfig(selfFunded: boolean, percent: number, price: number): Promise<unknown>;
  /** Jarvis Money Engine: status, run, stop, approve, reject, published, sale, expense, support, daily, open_folder. */
  moneyEngine(args: Record<string, unknown>): Promise<any>;
  /** Eigenes Stripe-Konto lesen: Guthaben, letzte Zahlungen, Auszahlungen. */
  stripeOverview(): Promise<any>;
  /** Lokales Modell vorladen, damit die erste Frage nicht wartet. */
  warmLocalModel(): Promise<void>;
  bootstrap(): Promise<any>;
  screenshotText(image: string): Promise<string>;
  extractAttachment(name: string, data: string): Promise<ExtractedAttachment>;
  previewSendRoute(text: string, attachmentBytes: number): Promise<RoutePreview>;
  send(text: string, attachments?: SendAttachment[], endurance?: EnduranceLimits): Promise<void>;
  cancel(): Promise<void>;
  listJobs(): Promise<Job[]>;
  cancelJob(jobId: number): Promise<void>;
  checkJobActions(jobId: number): Promise<Job[]>;
  resolveJobAction(jobId: number, stepId: number, decision: "skip" | "retry"): Promise<Job[]>;
  retryJob(jobId: number, endurance?: EnduranceLimits): Promise<Job[]>;
  resolveConfirm(id: string, approved: boolean): Promise<void>;
  saveSettings(settings: any): Promise<void>;
  setSecret(key: string, value: string): Promise<boolean>;
  /** Findet den lokalen Modellserver selbst (Port, ggf. Serverstart) und listet seine Chatmodelle. */
  /** `running: false` = Modelle von der Festplatte gelesen; der Server startet beim ersten Chat. */
  localModels(provider: string): Promise<{ port: number; models: string[]; running?: boolean }>;
  /** Verbrauch lokaler Modelle: heute, Monat, gesamt und die letzte Antwort. */
  localUsage(): Promise<UsageSummary | null>;
  resetLocalUsage(): Promise<UsageSummary | null>;
  /** Lädt ein Chatmodell mit LM Studio oder Ollama herunter. */
  localDownload(provider: string, model: string): Promise<void>;
  /** Sprachmodelle auf Hugging Face suchen; sort: trending | downloads | likes | updated. */
  modelsSearch(query: string, sort: string): Promise<HubModel[]>;
  modelsDetails(repo: string): Promise<HubDetails>;
  /** Ollama auf diesem PC: Modelle, laufender Download und Leistung des PCs. */
  modelsInstalled(): Promise<OllamaState>;
  /** Lädt ein Modell mit Ollama; Fortschritt kommt als Ereignis `download` (Name `model`). */
  modelsPull(model: string): Promise<void>;
  modelsCancel(): Promise<boolean>;
  modelsDelete(model: string): Promise<void>;
  /** Was Ollama gerade im Grafik- und Arbeitsspeicher hält. */
  modelsLoaded(): Promise<LoadedModel[]>;
  /** Gibt alle geladenen Modelle frei; liefert, wie viele es waren. */
  modelsUnload(): Promise<number>;
  /** Komprimiert ein F16/BF16/F32-Modell auf q8_0 oder q4_K_M; liefert den Namen des neuen Modells. */
  modelsCompress(model: string, quant: string): Promise<string>;
  /** Startet Ollama neu, damit der Sparmodus auch den Gesprächsspeicher betrifft. */
  ollamaRestart(): Promise<void>;
  /** Eingebaute Engine: Modelle auf diesem PC, geladenes Modell, laufender Download. Startet nichts. */
  engineModels(): Promise<EngineState>;
  /** Lädt eine Variante von Hugging Face (nur auf Knopfdruck); liefert den Dateinamen. Fortschritt als Ereignis `download` (Name `model`). */
  engineDownload(repo: string, quant: string): Promise<string>;
  engineDelete(file: string): Promise<void>;
  /** Gibt das Modell sofort frei; false = es war keines geladen. */
  engineUnload(): Promise<boolean>;
  /** Legt eine Q8_0- oder Q4_K_M-Fassung eines F16/BF16/F32-Modells an; liefert den neuen Dateinamen. */
  engineCompress(file: string, quant: string): Promise<string>;
  cloudStatus(): Promise<CloudStatus>;
  /** SQL für das eigene Supabase-Projekt. */
  cloudSchema(): Promise<string>;
  cloudConfigure(url: string, key: string): Promise<CloudStatus>;
  cloudReset(): Promise<CloudStatus>;
  cloudSignUp(email: string, password: string): Promise<{ signed_in: boolean; confirm: boolean }>;
  cloudSignIn(email: string, password: string): Promise<CloudStatus>;
  cloudSignInGoogle(): Promise<CloudStatus>;
  cloudSignOut(): Promise<CloudStatus>;
  cloudSync(): Promise<CloudStatus>;
  cloudSetAuto(enabled: boolean): Promise<CloudStatus>;
  cloudDeleteAccount(): Promise<CloudStatus>;
  refreshConnectors(): Promise<ConnectorStatus[]>;
  checkConnector(connector: Connector, token?: string): Promise<string[]>;
  checkApiKey(provider: string, value: string): Promise<void>;
  clearHistory(): Promise<void>;
  miniWindows(): Promise<MiniWindow[]>;
  miniPreview(sessionId: string, windowId: string): Promise<MiniView>;
  miniStep(sessionId: string, ticket: string, task: MiniTask): Promise<MiniView>;
  miniCancel(sessionId: string): Promise<void>;
  miniDock(pinned: boolean): Promise<void>;
  startLive(sdp: string): Promise<string>;
  transcribeAudio(audio: string, mime: string): Promise<string>;
  previewVoice(voice: string, gender: string, engine?: string): Promise<string>;
  synthesizeSpeech(text: string): Promise<string>;
  /** Lokaler Stimm-Server (Qwen3-TTS auf der Grafikkarte). */
  voiceServerStatus(): Promise<VoiceServerStatus>;
  voiceServerInstall(): Promise<void>;
  voiceServerStart(): Promise<void>;
  /** WAV als Base64. */
  voiceServerSpeak(text: string, gender?: string): Promise<string>;
  /** Fällige Lernkarten eines Stapels (leer = alle) samt Übersicht; `weak` = Schwächen statt fälliger Karten. */
  flashcardsSession(deck?: string, weak?: boolean): Promise<FlashcardSession>;
  /** Falsche Antworten aus Quiz und Erklär-Modus als Schwächen (Lernkarten) merken. */
  learnMistakes(deck: string, cards: { front: string; back: string }[]): Promise<MistakeResult>;
  telemetryStatus(): Promise<TelemetryStatus>;
  telemetrySet(consent: boolean): Promise<TelemetryStatus>;
  telemetryForget(): Promise<TelemetryStatus>;
  /** Zählt eine Funktion, etwa `open:models`; ohne Zustimmung zählt der Kern nichts. */
  telemetryTrack(event: string): Promise<void>;
  flashcardsGrade(id: number, grade: Grade): Promise<{ card: Flashcard; stats: StudyStats }>;
  listReminders(): Promise<{ id: number; text: string; due: number }[]>;
  cancelReminder(id: number): Promise<boolean>;
  /** Selbst gelernte Fähigkeiten und Routinen löschen. */
  deleteSkill(id: number): Promise<boolean>;
  deleteRoutine(id: number): Promise<boolean>;
  listMemory(): Promise<MemoryEntry[]>;
  deleteMemory(id: number): Promise<boolean>;
  memoryOverview(): Promise<MemoryOverview>;
  addMemory(fact: string): Promise<number>;
  updateMemory(id: number, fact: string): Promise<boolean>;
  deleteEpisode(id: number): Promise<boolean>;
  clearEpisodes(): Promise<number>;
  listConversations(): Promise<ConversationInfo[]>;
  openConversation(id: number): Promise<StoredLine[]>;
  deleteConversation(id: number): Promise<boolean>;
  connectChatgpt(): Promise<void>;
  disconnectChatgpt(): Promise<void>;
  chatgptModels(): Promise<{slug: string; display_name: string}[]>;
  googleStatus(): Promise<GoogleStatus>;
  connectGoogle(requested: GoogleAccess[], clientJson?: string): Promise<void>;
  cancelGoogleLogin(): Promise<void>;
  checkGoogle(): Promise<GoogleCheck[]>;
  disconnectGoogle(): Promise<void>;
  walletOptions(): Promise<WalletOptions>;
  createWalletPass(draft: WalletDraft, issuer: string, ip: string): Promise<WalletShare>;
  walletTransferStatus(id: string): Promise<WalletPhase>;
  cancelWalletTransfer(id: string): Promise<void>;
  openUrl(url: string): Promise<void>;
  minimize(): void;
  toggleMaximize(): void;
  hide(): void;
  close(): void;
  onEvent(fn: Listener): () => void;
}

type Invoke = <T = any>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
/** Läuft im Desktop-Programm (Tauri), sonst im Browser mit der Demo. */
export const isDesktop = typeof (globalThis as any).__TAURI_INTERNALS__ !== "undefined";

async function realBackend(): Promise<Backend> {
  let invoke: Invoke;
  const listeners: Listener[] = [];
  const core = await import("@tauri-apps/api/core");
  const { listen } = await import("@tauri-apps/api/event");
  invoke = core.invoke as Invoke;
  await listen<UiEvent>("jarvis", (e) => listeners.forEach((fn) => fn(e.payload)));
  return {
    planWork: request => invoke("calculate_paid_work", { request }),
    research: (action, durationSeconds) => invoke("manage_earning_research", { action, durationSeconds }),
    autopilot: (action, durationSeconds) => invoke("manage_autopilot", { action, durationSeconds }),
    autopilotConfig: (selfFunded, percent, price) => invoke("manage_autopilot", { action: "config", selfFunded, percent, price }),
    moneyEngine: (args) => invoke("manage_money_engine", args),
    stripeOverview: () => invoke("stripe_overview"),
    warmLocalModel: () => invoke("warm_local_model"),
    bootstrap: () => invoke("get_bootstrap"),
    screenshotText: image => invoke("screenshot_text", { image }),
    extractAttachment: (name, data) => invoke("extract_attachment", { name, data }),
    previewSendRoute: (text, attachmentBytes) => invoke("preview_send_route", { text, attachmentBytes }),
    send: (text, attachments, endurance) => invoke("send_message", { text, endurance: endurance ?? null, attachments: attachments?.length ? attachments : null }),
    cancel: () => invoke("cancel_turn"),
    listJobs: () => invoke("list_jobs"),
    cancelJob: jobId => invoke("cancel_job", { jobId }),
    checkJobActions: jobId => invoke("check_job_actions", { jobId }),
    resolveJobAction: (jobId, stepId, decision) => invoke("resolve_job_action", { jobId, stepId, decision }),
    retryJob: (jobId, endurance) => invoke("retry_job", { jobId, endurance: endurance ?? null }),
    resolveConfirm: (id, approved) => invoke("resolve_confirm", { id, approved }),
    saveSettings: (settings) => invoke("save_settings", { settings }),
    setSecret: (key, value) => invoke("set_secret", { key, value }),
    localModels: (provider) => invoke("local_models", { provider }),
    localDownload: (provider, model) => invoke("local_download", { provider, model }),
    modelsSearch: (query, sort) => invoke("models_search", { query, sort }),
    modelsDetails: (repo) => invoke("models_details", { repo }),
    modelsInstalled: () => invoke("models_installed"),
    modelsPull: (model) => invoke("models_pull", { model }),
    modelsCancel: () => invoke("models_cancel"),
    modelsDelete: (model) => invoke("models_delete", { model }),
    modelsLoaded: () => invoke("models_loaded"),
    modelsUnload: () => invoke("models_unload"),
    modelsCompress: (model, quant) => invoke("models_compress", { model, quant }),
    ollamaRestart: () => invoke("ollama_restart"),
    engineModels: () => invoke("engine_models"),
    engineDownload: (repo, quant) => invoke("engine_download", { repo, quant }),
    engineDelete: (file) => invoke("engine_delete", { file }),
    engineUnload: () => invoke("engine_unload"),
    engineCompress: (file, quant) => invoke("engine_compress", { file, quant }),
    cloudStatus: () => invoke("cloud_status"),
    cloudSchema: () => invoke("cloud_schema"),
    cloudConfigure: (url, key) => invoke("cloud_configure", { url, key }),
    cloudReset: () => invoke("cloud_reset"),
    cloudSignUp: (email, password) => invoke("cloud_sign_up", { email, password }),
    cloudSignIn: (email, password) => invoke("cloud_sign_in", { email, password }),
    cloudSignInGoogle: () => invoke("cloud_sign_in_google"),
    cloudSignOut: () => invoke("cloud_sign_out"),
    cloudSync: () => invoke("cloud_sync"),
    cloudSetAuto: (enabled) => invoke("cloud_set_auto", { enabled }),
    cloudDeleteAccount: () => invoke("cloud_delete_account"),
    localUsage: () => invoke("local_usage"),
    resetLocalUsage: () => invoke("reset_local_usage"),
    refreshConnectors: () => invoke("refresh_connectors"),
    checkConnector: (connector, token) => invoke("check_connector", { connector, token: token || null }),
    checkApiKey: (provider, value) => invoke("check_api_key", { provider, value }),
    clearHistory: () => invoke("clear_history"),
    miniWindows: () => invoke("mini_windows"),
    miniPreview: (sessionId, windowId) => invoke("mini_preview", { sessionId, windowId }),
    miniStep: (sessionId, ticket, task) => invoke("mini_step", { sessionId, ticket, task }),
    miniCancel: sessionId => invoke("mini_cancel", { sessionId }),
    miniDock: pinned => invoke("mini_dock", { pinned }),
    startLive: sdp => invoke("start_live", { sdp }),
    transcribeAudio: (audio, mime) => invoke("transcribe_audio", { audio, mime }),
    previewVoice: (voice, gender, engine) => invoke("preview_voice", { voice, gender, engine: engine ?? null }),
    synthesizeSpeech: (text) => invoke("synthesize_speech", { text }),
    voiceServerStatus: () => invoke("voice_server_status"),
    voiceServerInstall: () => invoke("voice_server_install"),
    voiceServerStart: () => invoke("voice_server_start"),
    voiceServerSpeak: (text, gender) => invoke("voice_server_speak", { text, gender: gender ?? null }),
    flashcardsSession: (deck, weak) => invoke("flashcards_session", { deck: deck ?? "", weak: !!weak }),
    learnMistakes: (deck, cards) => invoke("learn_mistakes", { deck, cards }),
    telemetryStatus: () => invoke("telemetry_status"),
    telemetrySet: consent => invoke("telemetry_set", { consent }),
    telemetryForget: () => invoke("telemetry_forget"),
    telemetryTrack: event => invoke("telemetry_track", { event }),
    flashcardsGrade: (id, grade) => invoke("flashcards_grade", { id, grade }),
    listReminders: () => invoke("list_reminders"),
    cancelReminder: (id) => invoke("cancel_reminder", { id }),
    deleteSkill: (id) => invoke("delete_skill", { id }),
    deleteRoutine: (id) => invoke("delete_routine", { id }),
    listMemory: () => invoke("list_memory"),
    deleteMemory: (id) => invoke("delete_memory", { id }),
    memoryOverview: () => invoke("memory_overview"),
    addMemory: (fact) => invoke("add_memory", { fact }),
    updateMemory: (id, fact) => invoke("update_memory", { id, fact }),
    deleteEpisode: (id) => invoke("delete_episode", { id }),
    clearEpisodes: () => invoke("clear_episodes"),
    listConversations: () => invoke("list_conversations"),
    openConversation: (id) => invoke("open_conversation", { id }),
    deleteConversation: (id) => invoke("delete_conversation", { id }),
    connectChatgpt: () => invoke("connect_chatgpt"),
    disconnectChatgpt: () => invoke("disconnect_chatgpt"),
    chatgptModels: () => invoke("chatgpt_models"),
    googleStatus: () => invoke("google_status"),
    connectGoogle: (requested, clientJson) => invoke("connect_google", { requested, clientJson: clientJson ?? null }),
    cancelGoogleLogin: () => invoke("cancel_google_login"),
    checkGoogle: () => invoke("check_google"),
    disconnectGoogle: () => invoke("disconnect_google"),
    walletOptions: () => invoke("wallet_options"),
    createWalletPass: (draft, issuer, ip) => invoke("create_wallet_pass", { draft, issuer, ip }),
    walletTransferStatus: id => invoke("wallet_transfer_status", { id }),
    cancelWalletTransfer: id => invoke("cancel_wallet_transfer", { id }),
    openUrl: (url) => invoke("open_url", { url }),
    minimize: () => void invoke("window_minimize"),
    toggleMaximize: () => {
      void import("@tauri-apps/api/window").then(w => w.getCurrentWindow().toggleMaximize());
    },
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
  /** Wie der Rust-Kern: Ungefährliches läuft sofort, sonst eine Freigabe, die auch ein gesprochenes „Ja“ beantwortet. */
  const QUICK = new Set(["open_link", "remember", "flashcards_add"]);
  const askUser = async (confirm: string, title: string, detail: string, tool: string): Promise<boolean> => {
    if (settings.tool_permissions?.quick !== false && QUICK.has(tool)) return true;
    emit({ type: "confirm", id: confirm, title, detail, voice: true });
    const approved = await new Promise<boolean>((resolve) => confirms.set(confirm, resolve));
    confirms.delete(confirm);
    emit({ type: "confirm_resolved", id: confirm });
    return approved;
  };
  let settings: any = { user_name: "", city: "", provider: "local", models: { local: "Qwen3.5-2B-Q4_K_M.gguf", lmstudio: "qwen/qwen3.5-2b", openai: "gpt-6-luna", anthropic: "claude-sonnet-5-5", gemini: "gemini-2.5-flash" }, setup_done: false, speak: true, tts_engine: "james", speech_rate: 1, mic_enabled: false, transcription_model: "local", wake_word: true, clap_activation: true, hotkey: "Alt+J", autostart: false, connectors: [] };
  let secrets: Record<string, boolean> = {};
  const DEMO_HITS = [
    { title: "Beispiel: Tippfehler in einer Anleitung korrigieren", url: "https://github.com/search?q=label%3Abounty+is%3Aopen&type=issues", reward: "$50" },
    { title: "Beispiel: Kleinen Fehler in einer Web-App beheben", url: "https://github.com/search?q=label%3Abounty+is%3Aopen&type=issues", reward: "$150" },
    { title: "Beispiel: Artikel über ein neues Werkzeug schreiben", url: "https://superteam.fun/earn", reward: "300 USDC", source: "Superteam Earn",
      note: "Wettbewerb, nur Gewinner werden bezahlt · 42 Einreichungen · bis 07.12." },
  ];
  let researchStatus: ResearchStatus = {
    state: "idle", started: null, deadline: null, checked: null, hits: [], legacy_report: "", issue: "", demo: true,
  };
  const research = async (action: ResearchAction, duration?: number): Promise<ResearchStatus> => {
    const now = Math.floor(Date.now() / 1000);
    if (settings.tool_permissions?.business === false) throw new Error("Aktiviere Business in den Einstellungen.");
    if (researchStatus.state === "running" && researchStatus.deadline! <= now) researchStatus.state = "finished";
    if (action === "start") {
      if (settings.tool_permissions?.web === false) throw new Error("Aktiviere die Websuche in den Einstellungen.");
      if (!duration || !Number.isSafeInteger(duration) || duration < 1) throw new Error("Bitte eine positive Laufzeit angeben.");
      // Die Vorschau zeigt erfundene, klar markierte Beispiele; die echte Suche fragt GitHub ab.
      if (researchStatus.state !== "running") researchStatus = { ...researchStatus, state: "running", started: now, deadline: now + duration, checked: now, hits: DEMO_HITS };
    }
    if (action === "stop" && researchStatus.state === "running") researchStatus.state = "stopped";
    return { ...researchStatus, state: researchStatus.state === "running" && settings.tool_permissions?.web === false ? "paused" : researchStatus.state };
  };
  let memory: MemoryEntry[] = [{ id: 1, fact: "Wohnt in Wien.", created: "2026-11-10 09:00" }];
  // Modelle der Demo: klar erkennbare Beispiele; die echte Suche fragt Hugging Face.
  const DEMO_MODELS: HubModel[] = [
    { id: "Beispiel/Chat-4B-Instruct-GGUF", downloads: 1_850_000, likes: 2100, updated: "2026-11-28", gated: false, task: "text-generation" },
    { id: "Beispiel/Chat-9B-Instruct-GGUF", downloads: 920_000, likes: 1400, updated: "2026-12-02", gated: false, task: "text-generation" },
    { id: "Beispiel/Coder-14B-GGUF", downloads: 310_000, likes: 620, updated: "2026-11-15", gated: false, task: "text-generation" },
    { id: "Beispiel/Vision-12B-GGUF", downloads: 145_000, likes: 380, updated: "2026-12-05", gated: true, task: "image-text-to-text" },
    { id: "Beispiel/Riesig-70B-GGUF", downloads: 88_000, likes: 240, updated: "2026-10-30", gated: false, task: "text-generation" },
  ];
  let demoInstalled: InstalledModel[] = [
    { name: "qwen3.5:4b", size: 3.4 * 1024 ** 3, modified: "2026-11-20", family: "qwen3", params: "4B", quant: "Q4_K_M", chat: true },
    { name: "hf.co/Beispiel/Chat-9B-Instruct-GGUF:F16", size: 17.9 * 1024 ** 3, modified: "2026-12-01", family: "llama", params: "9B", quant: "F16", chat: true },
  ];
  let demoPull: { model: string; progress: number; kind?: "pull" | "compress" } | null = null;
  let demoLoaded: LoadedModel[] = [{ model: "qwen3.5:4b-james", name: "qwen3.5:4b", size: 4.9 * 1024 ** 3, vram: 4.9 * 1024 ** 3 }];
  let demoPullCancelled = false;
  let demoFiles: EngineFile[] = [
    { file: "Qwen3.5-2B-Q4_K_M.gguf", size: 1_280_835_840, quant: "Q4_K_M", incomplete: false },
    { file: "Chat-9B-Instruct-F16.gguf", size: 17.9 * 1024 ** 3, quant: "F16", incomplete: false },
  ];
  let demoEngineLoaded: EngineLoaded | null = { file: "Qwen3.5-2B-Q4_K_M.gguf", size: 1_280_835_840, context: 12288 };
  let demoCloud: CloudStatus = { configured: true, builtin: true, url: "https://demo.supabase.co", signed_in: false, email: "", auto: true, syncing: false, last_sync: 0, error: "", summary: "", pending: 0, stored: {} };
  const cloudView = (): CloudStatus => ({ ...demoCloud, stored: { conversation: conversations.length, memory: memory.length, note: 0, task: 0, skill: 0 } });
  let memoryId = 1;
  // Gespeicherte Gespräche der Demo; nur im Speicher dieses Fensters.
  const stamp = () => {
    const date = new Date();
    const pad = (value: number) => String(value).padStart(2, "0");
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
  };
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
      const title = [...question.trim().replace(/\s+/g, " ")];
      entry = { id: ++conversationId, title: title.length > 60 ? `${title.slice(0, 59).join("")}…` : title.join(""), updated: "", lines: [] };
      currentConversation = entry.id;
    }
    entry.lines.push({ role: "user", text: question }, { role: "assistant", text: reply });
    entry.updated = stamp();
    conversations = [entry, ...conversations.filter((row) => row !== entry)].slice(0, 200);
  };
  // Verbrauch der Demo: so, als hätte ein lokales Modell die Antworten gerechnet.
  let usage: UsageSummary = { today: emptyTotals(), month: emptyTotals(), total: emptyTotals(), last: null };
  const countUsage = (question: string, reply: string, ms: number) => {
    if (settings.provider !== "lmstudio" && settings.provider !== "ollama") return;
    const prompt = 900 + Math.ceil(question.length / 3.5), completion = Math.ceil(reply.length / 3.5);
    // Wie eine NVIDIA-Karte, die beim Rechnen rund 65 W braucht (W × ms = mJ).
    const gpu = 65 * ms;
    const day = new Date().toISOString().slice(0, 10);
    const add = (t: typeof usage.today) => ({ ...t, requests: t.requests + 1, prompt_tokens: t.prompt_tokens + prompt, completion_tokens: t.completion_tokens + completion,
      ms: t.ms + ms, gpu_mj: t.gpu_mj + gpu, gpu_ms: t.gpu_ms + ms, since: t.since || day });
    usage = { today: add(usage.today), month: add(usage.month), total: add(usage.total), last: { prompt_tokens: prompt, completion_tokens: completion, ms, estimated: false, gpu_mj: gpu } };
    emit({ type: "local_usage", usage });
  };
  // Lernkarten der Demo: wie im Rust-Kern, nur im Speicher dieses Fensters.
  const today = () => Math.floor((Date.now() - new Date().getTimezoneOffset() * 60_000) / 86_400_000);
  type DemoCard = Omit<Flashcard, "due" | "overdue" | "fresh" | "weak"> & CardState & { weak: number };
  let cardId = 0;
  let cards: DemoCard[] = [];
  const studyDays = new Map<number, { reviews: number; correct: number }>([[today() - 1, { reviews: 6, correct: 5 }], [today() - 2, { reviews: 4, correct: 4 }]]);
  const addCards = (deck: string, list: [string, string][]) => {
    for (const [front, back] of list) {
      if (cards.some(c => c.deck === deck && c.front.toLowerCase() === front.toLowerCase())) continue;
      cards.push({ id: ++cardId, deck, front, back, reps: 0, interval: 0, ease: 2.5, lapses: 0, due: today(), weak: 0 });
    }
  };
  addCards("Spanisch A1", [["hola", "hallo"], ["gracias", "danke"], ["la casa", "das Haus"], ["el perro", "der Hund"], ["¿Dónde está …?", "Wo ist …?"]]);
  addCards("Biologie: Zelle", [["Wofür ist das Mitochondrium zuständig?", "Zellatmung – es liefert der Zelle Energie (ATP)."], ["Was steuert der Zellkern?", "Er enthält die DNA und steuert so Wachstum und Teilung der Zelle."]]);
  const cardView = (c: DemoCard): Flashcard => {
    const day = new Date(c.due * 86_400_000).toISOString().slice(0, 10);
    return { id: c.id, deck: c.deck, front: c.front, back: c.back, reps: c.reps, interval: c.interval, due: day, overdue: today() - c.due, fresh: c.reps === 0 && c.lapses === 0, weak: c.weak };
  };
  const studyStats = (): StudyStats => {
    const now = today();
    const decks = [...new Set(cards.map(c => c.deck))].map(deck => {
      const list = cards.filter(c => c.deck === deck);
      return { deck, total: list.length, due: list.filter(c => c.due <= now).length, fresh: list.filter(c => c.reps === 0 && c.lapses === 0).length, weak: list.filter(c => c.weak > 0).length };
    }).sort((a, b) => b.due - a.due || a.deck.localeCompare(b.deck));
    let streak = 0;
    for (let day = studyDays.get(now)?.reviews ? now : now - 1; studyDays.get(day)?.reviews; day--) streak++;
    const todayRow = studyDays.get(now) ?? { reviews: 0, correct: 0 };
    return { decks, total: cards.length, due: decks.reduce((sum, d) => sum + d.due, 0), weak: cards.filter(c => c.weak > 0).length, reviewed_today: todayRow.reviews, correct_today: todayRow.correct, streak };
  };
  const flashcardsSession = async (deck = "", weak = false): Promise<FlashcardSession> => {
    if (settings.tool_permissions?.notes === false) throw new Error("Aktiviere „Notizen, Aufgaben & Lernkarten“ in den Einstellungen.");
    if (weak) {
      const list = cards.filter(c => c.weak > 0 && (!deck || c.deck === deck)).sort((a, b) => b.weak - a.weak || a.ease - b.ease || a.id - b.id);
      return { deck, mode: "weak", cards: list.slice(0, 30).map(cardView), stats: studyStats() };
    }
    const due = cards.filter(c => c.due <= today() && (!deck || c.deck === deck)).sort((a, b) => a.due - b.due || a.id - b.id);
    return { deck, mode: "due", cards: due.slice(0, 30).map(cardView), stats: studyStats() };
  };
  // Nutzungsstatistik der Demo: nur im Speicher dieses Fensters, nichts wird gesendet.
  let telemetryConsent: "" | "on" | "off" = "";
  const telemetryCounts = new Map<string, number>();
  const telemetryStatus = async (): Promise<TelemetryStatus> => ({
    available: true, consent: telemetryConsent, install_id: telemetryConsent === "on" ? "demo-0000" : "", version: "demo", os: "browser",
    pending: telemetryCounts.size ? [{ day: new Date().toISOString().slice(0, 10), counts: Object.fromEntries(telemetryCounts) }] : [],
  });
  // Erinnerungen der Demo: wie im Rust-Kern, nur mit Zeitgebern in diesem Fenster.
  let reminderId = 0;
  let reminders: { id: number; text: string; due: number }[] = [];
  const reminderTimers = new Map<number, ReturnType<typeof setTimeout>>();
  const addReminder = (text: string, seconds: number) => {
    const reminder = { id: ++reminderId, text, due: Math.floor(Date.now() / 1000) + seconds };
    reminders = [...reminders, reminder].sort((a, b) => a.due - b.due);
    reminderTimers.set(reminder.id, setTimeout(() => {
      reminders = reminders.filter(r => r.id !== reminder.id);
      reminderTimers.delete(reminder.id);
      emit({ type: "reminder", id: reminder.id, text, due: reminder.due, late: false });
    }, seconds * 1000));
    return reminder;
  };
  let asked = "";
  let lastCloud = false;
  const pause = async (ms: number) => {
    const end = Date.now() + ms;
    while (Date.now() < end && !cancelled) await new Promise((r) => setTimeout(r, 50));
    return !cancelled;
  };
  // Wie ein echtes Modell: die Antwort kommt Wort für Wort.
  const answer = async (id: number, text: string) => {
    const started = Date.now();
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
    countUsage(asked, text, Date.now() - started + 400);
  };
  const run = async (id: number, text: string, attachments: SendAttachment[] = [], endurance?: EnduranceLimits) => {
    const visibleText = text.trim() || "Bitte werte die angehängten Dateien aus.";
    const summaries: AttachmentSummary[] = attachments.map((a) => ({
      name: a.name,
      kind: a.kind,
      location_hint: a.kind === "pdf" ? ((a.pages ?? 1) === 1 ? "1 Seite" : `${a.pages} Seiten`) : a.kind === "xlsx" ? (a.sheets.length === 1 ? "1 Tabellenblatt" : `${a.sheets.length} Tabellenblätter`) : a.kind.toUpperCase(),
      ocr_used: a.ocr_used,
    }));
    asked = attachments.length ? `[Anhänge: ${attachments.map((a) => a.name).join(", ")}]\n${visibleText}` : visibleText;
    emit({ type: "user_text", text: visibleText, source: "chat", attachments: summaries });
    emit({ type: "state", state: "thinking" });
    if (endurance) {
      // Im Browser wird ausschließlich der Ablauf der Oberfläche demonstriert.
      for (const [index, phase] of ["Planen", "Bearbeiten", "Prüfen"].entries()) {
        emit({ type: "endurance", progress: {
          limits: endurance, provider: "mock", phase: "Demo · " + phase, rounds: index + 1,
          tools: 0, tokens_used: 0, elapsed: index, draft: "",
          plan: index ? "Beispielaufgabe einordnen, Demo-Antwort anzeigen." : "",
        } });
        if (!await pause(1000)) return;
      }
    }
    lastCloud = localRoutePreview(settings, secrets, visibleText, attachments.reduce((s, a) => s + a.text.length, 0), lastCloud).cloud;
    if (!await pause(400)) return;
    if (attachments.length > 0) {
      const list = attachments.map((a) => {
        const place = a.pages ? `Seite 1–${a.pages}` : a.sheets.length ? `Tabellenblatt „${a.sheets[0]}“` : a.ocr_used ? "Bild-OCR" : "Text";
        return `- **${a.name}** (${place}): ${a.text.slice(0, 140).replace(/\s+/g, " ")} …`;
      }).join("\n");
      if (!cancelled) await answer(id, `Ich habe ${attachments.length === 1 ? "den Anhang" : `${attachments.length} Anhänge`} lokal im Demo-Modus ausgelesen:\n\n${list}\n\nFür die vollständige KI-Auswertung wähle unter Einstellungen einen aktiven KI-Anbieter.`);
      return;
    }
    const intent = earningIntent(text);
    if (moneyQuestion(text)) {
      emit({ type: "panel", id: "p" + id, kind: "earning_research", title: "Bezahlte Aufträge", data: await research("status") });
      const sent = pilot.results.filter((r: any) => r.status === "eingereicht").length;
      await answer(id, sent ? "Im Fenster siehst du bei jedem Auftrag, wie weit das Geld ist: eingereicht, angenommen oder bezahlt."
        : "Noch ist kein Geld unterwegs. Der Weg dahin steht im Fenster unter „So kommst du zu deinem Geld“.");
    } else if (intent === "payout") {
      if (settings.tool_permissions?.business === false || settings.tool_permissions?.web === false) {
        await answer(id, "Aktiviere Business und Web & Wetter für die Auszahlungswege.");
      } else {
        emit({ type: "panel", id: "p" + id, kind: "payout_options", title: "Geld auszahlen", data: {} });
        await answer(id, "Wähle den Anbieter, bei dem die Zahlung eingegangen ist.");
      }
    } else if (/money engine|mein geschäft/i.test(text)) {
      emit({ type: "panel", id: "p" + id, kind: "money_engine", title: "Money Engine", data: engine });
      await answer(id, "Hier ist die Money Engine. In der Vorschau zeigt ein Zyklus nur Beispieldaten.");
    } else if (/gelernt|fähigkeit/i.test(text)) {
      emit({ type: "panel", id: "p" + id, kind: "skills", title: "Fähigkeiten", data: { skills: demoSkills } });
      await answer(id, demoSkills.length ? "Das habe ich bisher selbst gelernt. In der Desktop-App lerne ich nach Aufgaben mit mehreren Schritten dazu." : "Noch nichts gelernt.");
      if (demoSkills.length) setTimeout(() => emit({ type: "learned", facts: ["Mag kurze Antworten."], skills: [{ name: "Beispiel: Wetter mit Kleidungstipp", created: false }] }), 1500);
    } else if (/routine|jeden (morgen|tag|abend)/i.test(text)) {
      const clock = text.match(/um (\d{1,2})(?::(\d{2}))?/);
      if (clock && !/zeig|liste/i.test(text)) {
        const at = `${clock[1].padStart(2, "0")}:${clock[2] ?? "00"}`;
        const next = new Date(); next.setHours(Number(clock[1]), Number(clock[2] ?? 0), 0, 0);
        if (next.getTime() <= Date.now()) next.setDate(next.getDate() + 1);
        demoRoutines = [...demoRoutines, { id: demoRoutines.length + 1, prompt: text.replace(/^.*?(jeden (morgen|tag|abend)|routine)[:,]?\s*/i, "").replace(/um \d{1,2}(:\d{2})?\s*(uhr)?\s*/i, "").trim() || text, at, days: 127, days_text: "täglich", next_run: Math.floor(next.getTime() / 1000), last_run: 0, last_result: "" }];
      }
      emit({ type: "panel", id: "p" + id, kind: "routines", title: "Routinen", data: { routines: demoRoutines } });
      await answer(id, "Routinen laufen in der Desktop-App von selbst; hier siehst du nur die Liste.");
      setTimeout(() => emit({ type: "routine", id: 0, prompt: "Beispiel: Wetter am Morgen", text: "In Wien wird es heute sonnig, 12 Grad. Eine leichte Jacke reicht." }), 2000);
    } else if (intent === "research" && /autopilot/i.test(text)) {
      const seconds = previewBudget(text);
      try {
        if (seconds) await autopilot("start", seconds);
        emit({ type: "panel", id: "p" + id, kind: "earning_research", title: "Bezahlte Aufträge", data: await research("status") });
        await answer(id, seconds ? "Der Autopilot läuft. In der Vorschau zeigt er nur den Ablauf." : "Sag mir, wie lange: zum Beispiel „Autopilot 2h“.");
      } catch (e) {
        await answer(id, e instanceof Error ? e.message : String(e));
      }
    } else if (intent === "research") {
      const seconds = previewBudget(text);
      const action = /stopp|beende|abbrechen/i.test(text) ? "stop" : /status|stand|zeig/i.test(text) || !seconds ? "status" : "start";
      try {
        const status = await research(action, seconds ?? undefined);
        emit({ type: "panel", id: "p" + id, kind: "earning_research", title: "Bezahlte Aufträge", data: status });
        if (!cancelled) await answer(id, "Die Browservorschau zeigt dein Zeitbudget im Auftragsfenster. Die Desktop-App führt die Live-Suche aus.");
      } catch (e) { if (!cancelled) await answer(id, e instanceof Error ? e.message : String(e)); }
    } else if (/vergleich|parallel|hilfsagent|subagent|gleichzeitig/i.test(text)) {
      // Wie im Rust-Kern: drei Hilfsagenten arbeiten gleichzeitig, das Panel zeigt ihren Stand live.
      const plan = [
        { title: "Laptop A: Akku und Gewicht", steps: ["Websuche: Laptop A Test Akkulaufzeit", "Wikipedia: Laptop A"], result: "**Laptop A** hält im Test rund 14 Stunden durch und wiegt 1,2 kg. Quelle: [notebookcheck.com](https://www.notebookcheck.com/)" },
        { title: "Laptop B: Akku und Gewicht", steps: ["Websuche: Laptop B Akkulaufzeit", "Umrechnen: lb → kg"], result: "**Laptop B** schafft etwa 11 Stunden, wiegt 3,1 lb (1,4 kg). Quelle: [computerbase.de](https://www.computerbase.de/)" },
        { title: "Preise vergleichen", steps: ["Websuche: Laptop A Preis", "Websuche: Laptop B Preis", "Wechselkurs: USD → EUR"], result: "A kostet ab **1.149 €**, B ab **999 €** (umgerechnet aus 1.099 USD)." },
      ];
      const tasks = plan.map(p => ({ title: p.title, status: "running", steps: [] as { id: string; label: string; status: string }[], result: "" }));
      const panelId = "agents-" + id;
      const publish = () => emit({ type: "panel", id: panelId, kind: "agents", title: "Hilfsagenten", data: { tasks: tasks.map(t => ({ ...t, steps: [...t.steps] })) } });
      emit({ type: "activity", id: "a" + id, tool: "delegate_tasks", label: "3 Hilfsagenten starten", status: "running", detail: null });
      publish();
      for (let tick = 0; tick < 4; tick++) {
        if (!await pause(650)) return;
        plan.forEach((p, i) => {
          if (tick < p.steps.length) {
            const step = { id: `${i}-${tick}`, label: p.steps[tick], status: "done" };
            tasks[i].steps.push(step);
            emit({ type: "activity", id: `sub${i}-${id}-${tick}`, tool: "web_search", label: `Teilaufgabe ${i + 1}: ${step.label}`, status: "done", detail: null });
          } else if (tasks[i].status === "running") {
            tasks[i].status = "done";
            tasks[i].result = p.result;
          }
        });
        publish();
      }
      tasks.forEach((t, i) => { t.status = "done"; t.result = plan[i].result; });
      publish();
      emit({ type: "activity", id: "a" + id, tool: "delegate_tasks", label: "3 Hilfsagenten starten", status: "done", detail: "3 Ergebnisse" });
      if (!cancelled) await answer(id, "Drei Hilfsagenten haben gleichzeitig recherchiert:\n\n- **Laptop A** hält länger (14 h) und ist leichter (1,2 kg), kostet aber 150 € mehr.\n- **Laptop B** ist günstiger (999 €), schafft rund 11 h.\n\nFür unterwegs würde ich A nehmen.");
    } else if (/erinner/i.test(text)) {
      const what = text.replace(/^.*?erinner\w*( mich)?( in \d+ \w+)?( an| daran,?)?\s*/i, "").replace(/[.!?]$/, "") || "Tee ist fertig";
      const minutes = Number(text.match(/(\d+)\s*min/i)?.[1] ?? 0);
      // In der Demo kommt die Erinnerung nach 15 Sekunden, damit man sie gleich sieht.
      addReminder(what, minutes ? Math.min(minutes * 60, 15) : 15);
      emit({ type: "activity", id: "a" + id, tool: "set_reminder", label: `Erinnerung: ${what}`, status: "done", detail: null });
      emit({ type: "panel", id: "p" + id, kind: "reminders", title: "Erinnerungen", data: { reminders, now: Math.floor(Date.now() / 1000) } });
      if (!cancelled) await answer(id, `Mach ich. In der Demo erinnere ich dich in **15 Sekunden** an „${what}“ – mit Ton, Ansage und Windows-Benachrichtigung in der Desktop-App.`);
    } else if (/nachrichten|news|schlagzeil/i.test(text)) {
      emit({ type: "activity", id: "a" + id, tool: "news_headlines", label: "Nachrichten", status: "done", detail: "3 Schlagzeilen" });
      emit({ type: "panel", id: "p" + id, kind: "web_results", title: "Nachrichten", data: { query: "Tagesschau", hits: [
        { title: "Wetter: Erster Schnee in den Alpen", url: "https://www.tagesschau.de/", snippet: "In höheren Lagen fallen bis zu 30 Zentimeter Neuschnee." },
        { title: "Wirtschaft: Inflation sinkt weiter", url: "https://www.tagesschau.de/wirtschaft/", snippet: "Die Teuerung liegt im November bei 2,1 Prozent." },
        { title: "Sport: Pokal-Überraschung in Wien", url: "https://www.tagesschau.de/sport/", snippet: "Der Zweitligist setzt sich im Elfmeterschießen durch." },
      ] } });
      if (!cancelled) await answer(id, "Drei aktuelle Schlagzeilen stehen rechts. In der Demo sind sie erfunden; die Desktop-App holt sie live von der Tagesschau.");
    } else if (/umrechn|meilen|in km|fahrenheit|in euro|in dollar/i.test(text)) {
      emit({ type: "activity", id: "a" + id, tool: "unit_convert", label: "Umrechnen: mi → km", status: "done", detail: "26,2 mi = 42,1648 km" });
      emit({ type: "panel", id: "p" + id, kind: "calc", title: "Umrechnen", data: { expr: "26,2 mi", result: "42,1648 km" } });
      if (!cancelled) await answer(id, "Ein Marathon, 26,2 Meilen, sind **42,2 Kilometer**.");
    } else if (/\d+ von \d+ richtig/.test(text)) {
      if (!cancelled) await answer(id, "Gut gemacht! Zu den Lücken:\n\n- **Wien** ist die Hauptstadt Österreichs; Salzburg ist Landeshauptstadt.\n- **Budapest** liegt an der Donau, Prag an der Moldau.\n\nSoll ich daraus Lernkarten machen?");
    } else if (/erklär|bring mir .* bei/i.test(text)) {
      emit({ type: "activity", id: "a" + id, tool: "explain_topic", label: "Erklären: Photosynthese", status: "done", detail: null });
      emit({ type: "panel", id: "p" + id, kind: "explain", title: "Erklärt — Photosynthese", data: { topic: "Photosynthese", steps: [
        { title: "Worum geht es?", text: "Pflanzen bauen aus Licht, Wasser und Kohlendioxid Zucker. Dabei entsteht Sauerstoff." },
        { title: "Wo passiert das?", text: "In den Chloroplasten der Blätter. Der grüne Farbstoff Chlorophyll fängt das Licht ein." },
        { title: "Ein Beispiel", text: "Eine Topfpflanze am Fenster wächst zum Licht hin: Dort bekommt sie mehr Energie für die Photosynthese." },
      ], questions: [
        { question: "Was entsteht bei der Photosynthese neben Zucker?", options: ["Stickstoff", "Sauerstoff", "Kohlendioxid"], answer: 1, explanation: "Sauerstoff wird an die Luft abgegeben." },
        { question: "Wo findet die Photosynthese statt?", options: ["In den Wurzeln", "In den Chloroplasten", "Im Stamm"], answer: 1, explanation: "Chloroplasten enthalten das Chlorophyll." },
      ] } });
      if (!cancelled) await answer(id, "Los geht's: Die Erklärung steht rechts, Schritt für Schritt. Danach prüfen zwei Fragen, ob es sitzt.");
    } else if (/quiz|teste mich|test mich/i.test(text)) {
      emit({ type: "activity", id: "a" + id, tool: "quiz", label: "Quiz: Hauptstädte Europas", status: "done", detail: null });
      emit({ type: "panel", id: "p" + id, kind: "quiz", title: "Quiz — Hauptstädte Europas", data: { topic: "Hauptstädte Europas", questions: [
        { question: "Was ist die Hauptstadt von Österreich?", options: ["Salzburg", "Wien", "Graz", "Innsbruck"], answer: 1, explanation: "Wien ist die Hauptstadt Österreichs und zugleich ein eigenes Bundesland." },
        { question: "Welche Stadt ist die Hauptstadt der Schweiz?", options: ["Zürich", "Genf", "Bern", "Basel"], answer: 2, explanation: "Bern ist Bundesstadt und Sitz von Regierung und Parlament; Zürich ist nur die größte Stadt." },
        { question: "Wie heißt die Hauptstadt von Portugal?", options: ["Porto", "Lissabon", "Faro"], answer: 1, explanation: "Lissabon liegt an der Mündung des Tejo." },
        { question: "Welche Hauptstadt liegt an der Donau?", options: ["Prag", "Warschau", "Budapest", "Berlin"], answer: 2, explanation: "Budapest, Wien, Bratislava und Belgrad liegen an der Donau; Prag liegt an der Moldau." },
      ] } });
      if (!cancelled) await answer(id, "Das Quiz steht rechts. Klick dich durch, danach kannst du mir dein Ergebnis schicken und ich erkläre, was noch hakt.");
    } else if (/timer|pomodoro|lernzeit|konzentrier/i.test(text)) {
      const minutes = Number(text.match(/(\d+)\s*min/i)?.[1] ?? 25);
      const unit = minutes === 1 ? "Minute" : "Minuten";
      emit({ type: "activity", id: "a" + id, tool: "study_timer", label: `Lern-Timer: ${minutes} ${unit}`, status: "done", detail: null });
      emit({ type: "panel", id: "p" + id, kind: "timer", title: "Lern-Timer — Fokus", data: { minutes, break_minutes: 5, rounds: 4, label: "Fokus" } });
      if (!cancelled) await answer(id, `Der Timer läuft: **${minutes} ${unit}** Fokus, dann 5 Minuten Pause, vier Runden. Ich störe nicht.`);
    } else if (/lernkarte|karteikarte|vokabel|abfragen|lernen/i.test(text)) {
      if (/mach|erstell|leg.*an|neue/i.test(text)) {
        const deck = "Englisch: Reisen";
        const list: [string, string][] = [["the luggage", "das Gepäck"], ["the departure", "die Abfahrt"], ["to book", "buchen"], ["the receipt", "die Quittung"]];
        const confirm = "c" + id;
        emit({ type: "activity", id: "a" + id, tool: "flashcards_add", label: `${list.length} Lernkarten für „${deck}“`, status: "running", detail: null });
        const approved = await askUser(confirm, `${list.length} Lernkarten für „${deck}“`, `Werkzeug: flashcards_add\n\n${list.map(([f, b]) => `${f} → ${b}`).join("\n")}`, "flashcards_add");
        emit({ type: "activity", id: "a" + id, tool: "flashcards_add", label: `${list.length} Lernkarten für „${deck}“`, status: approved ? "done" : "denied", detail: null });
        if (!approved) { if (!cancelled) await answer(id, "In Ordnung, ich lege keine Karten an."); return; }
        addCards(deck, list);
        emit({ type: "panel", id: "p" + id, kind: "flashcards", title: `Lernkarten — ${deck}`, data: await flashcardsSession(deck) });
        if (!cancelled) await answer(id, `Vier neue Karten im Stapel **${deck}**. Dreh sie rechts um und bewerte, wie gut du sie wusstest.`);
      } else {
        try {
          const session = await flashcardsSession();
          emit({ type: "activity", id: "a" + id, tool: "flashcards_review", label: "Lernkarten abfragen", status: "done", detail: `${session.cards.length} fällig` });
          emit({ type: "panel", id: "p" + id, kind: "flashcards", title: "Lernkarten", data: session });
          if (!cancelled) await answer(id, session.cards.length ? `**${session.cards.length} Karten** sind fällig. Leertaste dreht um, 1 bis 4 bewertet.` : "Heute ist nichts mehr fällig. Stark!");
        } catch (e) { if (!cancelled) await answer(id, e instanceof Error ? e.message : String(e)); }
      }
    } else if (/wetter/i.test(text)) {
      const activity = "a" + id;
      emit({ type: "activity", id: activity, tool: "get_weather", label: "Wetter: Wien", status: "running", detail: null });
      if (!await pause(500)) {
        emit({ type: "activity", id: activity, tool: "get_weather", label: "Wetter: Wien", status: "denied", detail: "Abgebrochen" });
        return;
      }
      emit({
        type: "panel", id: "p" + id, kind: "weather", title: "Wetter — Wien",
        data: { city: "Wien", lat: 48.2082, lon: 16.3738, temp: 7, feels: 4, wind: 12, humidity: 72, desc: "teils bewölkt", icon: "⛅" },
      });
      emit({ type: "activity", id: activity, tool: "get_weather", label: "Wetter: Wien", status: "done", detail: "7 °C" });
      if (!cancelled) await answer(id, "In Wien sind es **7 Grad**, teils bewölkt.");
    } else if (/link|öffne/i.test(text)) {
      const activity = "a" + id;
      const confirm = "c" + id;
      emit({ type: "activity", id: activity, tool: "open_link", label: "Link im Browser öffnen", status: "running", detail: null });
      const approved = await askUser(confirm, "Link im Browser öffnen", "Werkzeug: open_link\n\n{\n  \"url\": \"https://de.wikipedia.org/wiki/Wien\"\n}", "open_link");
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
      if (!await pause(700)) {
        emit({ type: "activity", id: "a" + id, tool: "web_search", label: `Websuche: ${query}`, status: "denied", detail: "Abgebrochen" });
        return;
      }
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
      const approved = await askUser(confirm, `Merken: ${fact}`, `Werkzeug: remember\n\n${JSON.stringify({ fact }, null, 2)}`, "remember");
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
      await answer(id, "Mock-Modus aktiv. Im echten Fenster antwortet dein gewähltes Modell.\n\nProbier: *Erinner mich an Tee*, *Vergleiche zwei Laptops parallel*, *Nachrichten*, *26,2 Meilen in km*, *Frag meine Lernkarten ab*, *Mach mir Lernkarten*, *Quiz*, *Pomodoro*, *Recherchiere Hermes Agent*, *Meine Drive-Dateien*, *Merk dir, dass …*, *Was weißt du über mich?*, *Wetter*, *Aufgaben*, *Notizen*, *Einnahmen*, *12 * 3,5*, *Link öffnen* oder *lange Antwort*.");
    }
  };
  // Fähigkeiten und Routinen der Vorschau: ein markiertes Beispiel, damit das Fenster etwas zeigt.
  let demoSkills = [{ id: 1, name: "Beispiel: Wetter mit Kleidungstipp", use_when: "Wenn du morgens nach dem Wetter fragst",
    steps: "1. get_weather für die Heimatstadt\n2. Temperatur und Regen nennen\n3. Kurz sagen, ob Jacke oder Schirm nötig ist", uses: 3, source: "gelernt", updated: "2026-11-23 08:00" }];
  let demoRoutines: any[] = [];
  let demoEpisodes: EpisodeEntry[] = [
    { id: 2, updated: "2026-12-07 19:40", summary: "- Du: Was koche ich heute? — James: Gemüsecurry mit Reis, in 25 Minuten fertig.\n- Du: Ohne Kokosmilch? — James: Ja, mit Joghurt statt Kokosmilch." },
    { id: 1, updated: "2026-12-06 09:12", summary: "- Du: Erinnere mich morgen an den Zahnarzt — James: Erledigt, morgen um 8 Uhr." },
  ];
  // Autopilot der Vorschau: zeigt den Ablauf mit einem klar markierten Beispiel, reicht nichts ein.
  let pilot: any = { state: "idle", started: null, deadline: null, step: "", submitted: 0, limit: 3, results: [], demo: true,
    ledger: { income: {}, costs_usd: 0, pool_usd: 0, self_funded: false, percent: 50, price_per_million: 5, entries: [] } };
  let pilotTimers: ReturnType<typeof setTimeout>[] = [];
  const pilotUpdate = (change: object) => { pilot = { ...pilot, ...change }; emit({ type: "autopilot", status: pilot }); };
  const autopilot = async (action: "start" | "stop" | "status" | "check", duration?: number) => {
    if (action === "check") {
      // Vorschau: Jede Prüfung bringt das Beispiel einen Schritt weiter, damit der Geld-Weg sichtbar wird.
      const next: Record<string, string> = { "": "angenommen", offen: "angenommen", angenommen: "bezahlt" };
      const results = pilot.results.map((r: any) => r.status === "eingereicht" ? { ...r, pay: next[r.pay] ?? r.pay } : r);
      const good = results.filter((r: any) => r.status === "eingereicht" && (r.pay === "angenommen" || r.pay === "bezahlt"));
      // Vorschau-Kasse: Die bezahlte Beispielprämie kommt als Einnahme, dazu geschätzte KI-Kosten.
      if (results.some((r: any) => r.pay === "bezahlt") && !pilot.ledger.entries.length) {
        const now = Math.floor(Date.now() / 1000);
        const entries = [{ time: now, cents: 5000, kind: "einnahme", currency: "USD", text: "Prämie: Beispiel: Tippfehler in einer Anleitung" },
          { time: now - 60, cents: 35, kind: "kosten", currency: "USD", text: "KI-Kosten eines Laufs (geschätzt)" }];
        pilot = { ...pilot, ledger: { ...pilot.ledger, entries, income: { USD: 5000 }, costs_usd: 35, pool_usd: Math.floor(5000 * pilot.ledger.percent / 100) - 35 } };
      }
      pilotUpdate({ results, strategy: { works: good.length ? [{ repo: "beispiel/anleitung", sent: good.length, accepted: good.filter((r: any) => r.pay === "angenommen").length,
        paid: good.filter((r: any) => r.pay === "bezahlt").length, rejected: 0 }] : [], hint: "" } });
      return pilot;
    }
    if (action === "start") {
      if (pilot.state === "running") throw new Error("Der Autopilot läuft schon.");
      if (!duration || duration < 60 || duration > 8 * 3600) throw new Error("Der Autopilot läuft zwischen 1 Minute und 8 Stunden.");
      const now = Math.floor(Date.now() / 1000);
      pilotUpdate({ state: "running", started: now, deadline: now + duration, submitted: 0, step: "Sucht bezahlte Aufträge auf GitHub …" });
      const steps: [number, object][] = [
        [2500, { step: "Prüft, ob „Beispiel: Tippfehler in einer Anleitung“ machbar ist …" }],
        [5000, { step: "Arbeitet an „Beispiel: Tippfehler in einer Anleitung“ …" }],
        [7500, { step: "Prüft die eigene Lösung …" }],
        [10000, { step: "Wartet auf neue Aufträge …", submitted: 1, results: [...pilot.results,
          { title: "Beispiel: Tippfehler in einer Anleitung", url: "", reward: "$50", status: "eingereicht", detail: "Nur Vorschau: In der Desktop-App steht hier der Link zum Pull Request.", pr: "", pay: "offen" }] }],
      ];
      pilotTimers = steps.map(([ms, change]) => setTimeout(() => pilot.state === "running" && pilotUpdate(change), ms));
    } else if (action === "stop" && pilot.state === "running") {
      pilotTimers.forEach(clearTimeout);
      pilotUpdate({ state: "stopped", step: "Gestoppt." });
    }
    return pilot;
  };
  const autopilotConfig = async (selfFunded: boolean, percent: number, price: number) => {
    const ledger = { ...pilot.ledger, self_funded: selfFunded, percent, price_per_million: price };
    const usd = ledger.income.USD ?? 0;
    pilotUpdate({ ledger: { ...ledger, pool_usd: Math.floor(usd * percent / 100) - ledger.costs_usd } });
    return pilot;
  };
  // Money Engine der Vorschau: ein Zyklus erzeugt klar markierte Beispieldaten; echte KI und Dateien gibt es nur in der Desktop-App.
  let engine: any = { running: false, step: "", daily: false, folder: "", demo: true, report: "", log: [], ideas: [], products: [], approvals: [],
    pipeline: { ideas: 0, researched: 0, rejected: 0, products: 0, approvals_open: 0, freigegeben: 0, published: 0 },
    finance: { income: {}, expenses: {}, profit: {}, estimated_costs: {} } };
  const engineUpdate = (change: object) => { engine = { ...engine, ...change }; emit({ type: "money_engine", status: engine }); };
  const enginePipeline = () => {
    const count = (list: any[], ...states: string[]) => list.filter(i => states.includes(i.status)).length;
    engineUpdate({ pipeline: { ideas: engine.ideas.length, researched: count(engine.ideas, "recherchiert", "produkt"), rejected: count(engine.ideas, "verworfen"),
      products: engine.products.length, approvals_open: engine.approvals.length, freigegeben: count(engine.products, "freigegeben"),
      published: count(engine.products, "veröffentlicht") } });
  };
  const engineLog = (module: string, text: string) => engineUpdate({ log: [{ id: Date.now(), time: Math.floor(Date.now() / 1000), module, level: "info", text }, ...engine.log].slice(0, 15) });
  const moneyEngine = async (args: Record<string, unknown>) => {
    const now = Math.floor(Date.now() / 1000);
    const product = engine.products.find((p: any) => p.id === args.id);
    switch (args.action) {
      case "run": {
        if (engine.running) throw new Error("Die Money Engine arbeitet schon.");
        const steps: [number, string, () => void][] = [
          [0, "Opportunity Scanner: sucht Nischen …", () => {
            engine.ideas = [{ id: 1, status: "neu", data: { title: "Beispiel: Welpen-Checkliste zum Ausdrucken" }, created: now, updated: now },
              { id: 2, status: "neu", data: { title: "Beispiel: Umzugsplaner als Tabelle" }, created: now, updated: now }];
            engineLog("Opportunity Scanner", "2 neue Ideen gefunden (Beispiel).");
          }],
          [1500, "Market Research: prüft „Beispiel: Welpen-Checkliste“ …", () => {
            engine.ideas[0] = { ...engine.ideas[0], status: "produkt", data: { ...engine.ideas[0].data, research: { demand: 4, competition: 4 } } };
            engineLog("Market Research", "„Welpen-Checkliste“: Nachfrage 4, Konkurrenz 4 → weiter (Beispiel).");
          }],
          [3000, "Product Creator: erstellt „Beispiel: Welpen-Checkliste“ …", () => {
            engine.products = [{ id: 3, status: "freigabe_nötig", data: { name: "Beispiel: Welpen-Start-Checkliste", files: ["checkliste.html", "LIESMICH.md", "VERKAUFSTEXT.md"],
              listing: { price_eur: 4.9 } }, created: now, updated: now }];
            engine.approvals = [{ id: 4, status: "offen", data: { title: "Welpen-Checkliste zum Ausdrucken (Beispiel)", price_eur: 4.9, platform: "Etsy",
              text: "Alles für die ersten Wochen mit Welpen: Einkaufsliste, Tierarzttermine, Erziehungsplan. Druckfertig." }, created: now, updated: now }];
            engineLog("Sales Manager", "Freigabe angefragt (Beispiel).");
          }],
        ];
        engineUpdate({ running: true, step: "Startet …" });
        steps.forEach(([ms, step, run]) => setTimeout(() => { if (!engine.running) return; engineUpdate({ step }); run(); enginePipeline(); }, ms));
        setTimeout(() => {
          if (!engine.running) return;
          engineUpdate({ running: false, step: "", report: "Bericht (Beispiel)\nIdeen: 2 gesamt, 1 geprüft.\nProdukte: 1 erstellt, 1 wartet auf Freigabe.\nEchte Einnahmen: 0.\nNächster Schritt: Offene Freigaben prüfen." });
        }, 4500);
        return engine;
      }
      case "stop": engineUpdate({ running: false, step: "" }); return engine;
      case "daily": engineUpdate({ daily: !!args.daily }); return engine;
      case "approve": case "reject":
        engine.approvals = engine.approvals.filter((a: any) => a.id !== args.id);
        engine.products = engine.products.map((p: any) => ({ ...p, status: args.action === "approve" ? "freigegeben" : "abgelehnt",
          data: { ...p.data, todo: args.action === "approve" ? "Auf Etsy hochladen und danach die Adresse eintragen." : undefined } }));
        engineLog("Sales Manager", args.action === "approve" ? "Freigegeben (Beispiel)." : "Abgelehnt (Beispiel).");
        enginePipeline();
        return engine;
      case "published":
        if (product) Object.assign(product, { status: "veröffentlicht", data: { ...product.data, url: args.url, todo: undefined } });
        enginePipeline();
        return engine;
      case "sale": case "expense": {
        const key = args.action === "sale" ? "income" : "expenses";
        const finance = { ...engine.finance, [key]: { EUR: (engine.finance[key].EUR ?? 0) + Number(args.cents) } };
        finance.profit = { EUR: (finance.income.EUR ?? 0) - (finance.expenses.EUR ?? 0) };
        engineUpdate({ finance });
        engineLog("Revenue Tracker", args.action === "sale" ? "Verkauf eingetragen." : "Ausgabe eingetragen.");
        return engine;
      }
      case "support": return { reply: "Hallo! Danke für deine Nachricht. (Beispiel: In der Desktop-App entwirft die KI hier eine Antwort.)" };
      default: return engine;
    }
  };
  return {
    research,
    autopilot,
    autopilotConfig,
    moneyEngine,
    warmLocalModel: async () => {},
    stripeOverview: async () => {
      const now = Math.floor(Date.now() / 1000), day = 86400;
      return { demo: true, live: false, checked: now,
        available: [{ cents: 4410, currency: "EUR" }], pending: [{ cents: 980, currency: "EUR" }],
        payments: [
          { id: "ch_demo3", created: now - day / 2, cents: 490, currency: "EUR", refund: null, dispute: false, description: "Umzugskisten-Planer" },
          { id: "ch_demo2", created: now - day, cents: 490, currency: "EUR", refund: null, dispute: false, description: "Umzugskisten-Planer" },
          { id: "ch_demo1", created: now - 4 * day, cents: 490, currency: "EUR", refund: "full", dispute: false, description: "Umzugskisten-Planer" },
        ],
        payouts: [
          { id: "po_demo2", cents: 2940, currency: "EUR", arrival: now + 2 * day, status: "in_transit" },
          { id: "po_demo1", cents: 1960, currency: "EUR", arrival: now - 5 * day, status: "paid" },
        ] };
    },
    planWork: async () => { throw new Error("Der lokale Auftragsvergleich läuft in der Desktop-App."); },
    bootstrap: async () => ({
      settings,
      secrets,
      tools: ["get_weather", "clock", "add_note"],
      warnings: [],
      local_usage: usage,
    }),
    extractAttachment: async (name, data) => {
      const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
      const problem = validateAttachmentFile(name, bytes.length);
      if (problem) throw new Error(problem);
      const kind = detectAttachmentKind(name)!;
      if (kind === "txt" || kind === "csv") {
        const text = new TextDecoder().decode(bytes).trim();
        if (!text) throw new Error(`In „${name}“ wurde kein Text gefunden.`);
        return { name, kind, size_bytes: bytes.length, text, pages: null, sheets: [], ocr_used: false, truncated: false, location_hint: kind.toUpperCase() };
      }
      if (kind === "png" || kind === "jpeg") {
        throw new Error(`OCR für „${name}“ ist nur in der Windows-Desktop-App verfügbar.`);
      }
      return {
        name,
        kind,
        size_bytes: bytes.length,
        text: kind === "xlsx" ? `--- Tabellenblatt: Tabelle1 ---\nDemo-Vorschau für ${name}` : `--- Seite 1 ---\nDemo-Vorschau für ${name} (volle lokale Extraktion in der Desktop-App).`,
        pages: kind === "pdf" ? 1 : null,
        sheets: kind === "xlsx" ? ["Tabelle1"] : [],
        ocr_used: false,
        truncated: false,
        location_hint: kind === "xlsx" ? "1 Tabellenblatt" : kind === "pdf" ? "1 Seite" : "DOCX",
      };
    },
    previewSendRoute: async (text, attachmentBytes) => localRoutePreview(settings, secrets, text, attachmentBytes, lastCloud),
    send: async (text, attachments = [], endurance) => {
      if (busy) throw new Error("Bitte warte, bis die laufende Antwort beendet ist.");
      busy = true;
      cancelled = false;
      const id = ++turn;
      void run(id, text, attachments, endurance).finally(() => {
        if (cancelled) emit({ type: "assistant_done", turn: id, text: "Antwort abgebrochen." });
        busy = false;
        emit({ type: "state", state: "idle" });
      });
    },
    cancel: async () => {
      cancelled = true;
      confirms.forEach((resolve) => resolve(false));
    },
    resolveConfirm: async (id, approved) => { confirms.get(id)?.(approved); },
    saveSettings: async (value) => {
      if (contextChanged(settings, value)) currentConversation = null;
      settings = value;
    },
    setSecret: async (key, value) => { secrets[key.replace("_api_key", "")] = !!value; return !!value; },
    localModels: async () => { throw new Error("Lokale Modellserver lassen sich in der Desktop-App prüfen."); },
    localDownload: async () => { throw new Error("Modelle lassen sich in der Desktop-App laden."); },
    modelsSearch: async (query, sort) => {
      await new Promise(r => setTimeout(r, 250));
      const words = query.toLowerCase().split(/\s+/).filter(Boolean);
      const list = DEMO_MODELS.filter(m => words.every(w => m.id.toLowerCase().includes(w)));
      const key = sort === "likes" ? "likes" : sort === "updated" ? "updated" : "downloads";
      return [...list].sort((a, b) => key === "updated" ? b.updated.localeCompare(a.updated) : b[key] - a[key]);
    },
    modelsDetails: async (repo) => {
      const model = DEMO_MODELS.find(m => m.id === repo);
      if (!model) throw new Error("Dieses Modell gibt es nicht (mehr) oder es ist privat.");
      await new Promise(r => setTimeout(r, 300));
      const billions = Number(/(\d+)B/.exec(repo)?.[1] ?? 7);
      const variants = [["Q3_K_M", 0.49], ["Q4_K_M", 0.6], ["Q5_K_M", 0.71], ["Q8_0", 1.07]].map(([quant, factor]) =>
        ({ quant: quant as string, size: Math.round(billions * (factor as number) * 1024 ** 3), parts: 1, model: `hf.co/${repo}:${quant}` }));
      return { id: repo, gated: model.gated, license: "apache-2.0", task: model.task, variants };
    },
    modelsInstalled: async () => ({ installed: true, running: true, models: [...demoInstalled], pulling: demoPull, system: { vram: 8 * 1024 ** 3, ram: 32 * 1024 ** 3, disk_free: 120 * 1024 ** 3 } }),
    modelsPull: async (model) => {
      if (demoPull) throw new Error("Es lädt schon ein Modell. Bitte warten oder den Download abbrechen.");
      demoPull = { model, progress: 0 };
      demoPullCancelled = false;
      try {
        for (let step = 1; step <= 20; step++) {
          await new Promise(r => setTimeout(r, 200));
          if (demoPullCancelled) throw new Error("Download abgebrochen.");
          demoPull = { model, progress: step / 20 };
          emit({ type: "download", name: "model", progress: step / 20, done: false, error: null });
        }
        const quant = model.split(":")[1] ?? "";
        demoInstalled = [...demoInstalled.filter(m => m.name !== model), { name: model, size: 4.7 * 1024 ** 3, modified: new Date().toISOString().slice(0, 10), family: "demo", params: "7B", quant, chat: true }];
        emit({ type: "download", name: "model", progress: 1, done: true, error: null });
      } catch (e) {
        emit({ type: "download", name: "model", progress: 0, done: true, error: String((e as Error).message) });
        throw e;
      } finally { demoPull = null; }
    },
    modelsCancel: async () => { demoPullCancelled = !!demoPull; return demoPullCancelled; },
    modelsDelete: async (model) => { demoInstalled = demoInstalled.filter(m => m.name !== model); },
    modelsLoaded: async () => [...demoLoaded],
    modelsUnload: async () => { const count = demoLoaded.length; demoLoaded = []; return count; },
    modelsCompress: async (model, quant) => {
      const source = demoInstalled.find(m => m.name === model);
      if (!source || !/^(F16|BF16|F32)$/i.test(source.quant)) throw new Error("Dieses Modell ist schon komprimiert. Komprimieren geht nur bei F16-, BF16- oder F32-Modellen.");
      if (demoPull) throw new Error("Es lädt schon ein Modell. Bitte warten oder den Download abbrechen.");
      demoPull = { model, progress: 0, kind: "compress" };
      try { await new Promise(r => setTimeout(r, 2500)); } finally { demoPull = null; }
      const name = `${(/([^/:]+?)(?:-gguf)?(?::|$)/i.exec(model.split("/").pop() ?? model)?.[1] ?? "modell").toLowerCase()}:${quant.toLowerCase()}`;
      demoInstalled = [...demoInstalled.filter(m => m.name !== name), { ...source, name, quant: quant.toUpperCase(), size: source.size * (quant === "q8_0" ? 0.53 : 0.3), modified: new Date().toISOString().slice(0, 10) }];
      return name;
    },
    ollamaRestart: async () => { await new Promise(r => setTimeout(r, 800)); demoLoaded = []; },
    engineModels: async () => ({ files: [...demoFiles], loaded: demoEngineLoaded, pulling: demoPull, system: { vram: 6 * 1024 ** 3, ram: 16 * 1024 ** 3, disk_free: 120 * 1024 ** 3 }, gpu: false, folder: "C:\\Users\\Demo\\AppData\\Local\\James\\models" }),
    engineDownload: async (repo, quant) => {
      if (demoPull) throw new Error("Es lädt schon ein Modell. Bitte warten oder den Download abbrechen.");
      demoPull = { model: `${repo}:${quant}`, progress: 0 };
      demoPullCancelled = false;
      try {
        for (let step = 1; step <= 20; step++) {
          await new Promise(r => setTimeout(r, 200));
          if (demoPullCancelled) throw new Error("Download abgebrochen.");
          demoPull = { model: `${repo}:${quant}`, progress: step / 20 };
          emit({ type: "download", name: "model", progress: step / 20, done: false, error: null });
        }
        const file = `${(repo.split("/").pop() ?? "Modell").replace(/-GGUF$/i, "")}-${quant}.gguf`;
        demoFiles = [...demoFiles.filter(f => f.file !== file), { file, size: 4.7 * 1024 ** 3, quant, incomplete: false }];
        emit({ type: "download", name: "model", progress: 1, done: true, error: null });
        return file;
      } catch (e) {
        emit({ type: "download", name: "model", progress: 0, done: true, error: String((e as Error).message) });
        throw e;
      } finally { demoPull = null; }
    },
    engineDelete: async (file) => { demoFiles = demoFiles.filter(f => f.file !== file); if (demoEngineLoaded?.file === file) demoEngineLoaded = null; },
    engineUnload: async () => { const was = !!demoEngineLoaded; demoEngineLoaded = null; return was; },
    engineCompress: async (file, quant) => {
      const source = demoFiles.find(f => f.file === file);
      if (!source || !/^(F16|BF16|F32)$/i.test(source.quant)) throw new Error("Komprimieren geht nur bei einteiligen Modellen in F16, BF16 oder F32.");
      if (demoPull) throw new Error("Es lädt schon ein Modell. Bitte warten oder den Download abbrechen.");
      demoPull = { model: file, progress: 0, kind: "compress" };
      try { await new Promise(r => setTimeout(r, 2500)); } finally { demoPull = null; }
      const name = file.replace(/(F16|BF16|F32)\.gguf$/i, `${quant.toUpperCase()}.gguf`);
      demoFiles = [...demoFiles.filter(f => f.file !== name), { file: name, quant: quant.toUpperCase(), size: source.size * (quant.toUpperCase() === "Q8_0" ? 0.53 : 0.3), incomplete: false }];
      return name;
    },
    cloudStatus: async () => cloudView(),
    cloudSchema: async () => "-- Das SQL steht in der Desktop-App und in supabase/schema.sql.",
    cloudConfigure: async (url, key) => {
      if (!/^https:\/\/[^/\s]+\/?$/.test(url.trim())) throw new Error("Bitte die Projekt-Adresse wie https://abcdefgh.supabase.co eingeben.");
      if (key.trim().startsWith("sb_secret_")) throw new Error("Das ist ein geheimer Schlüssel. Er gehört nie in eine App. Bitte den öffentlichen Schlüssel (anon oder publishable) nehmen.");
      if (!key.trim()) throw new Error("Bitte den öffentlichen Schlüssel (anon oder publishable) einfügen.");
      demoCloud = { ...demoCloud, configured: true, url: url.trim().replace(/\/$/, "") };
      return cloudView();
    },
    cloudReset: async () => { demoCloud = { ...demoCloud, configured: false, url: "", signed_in: false, email: "" }; return cloudView(); },
    cloudSignUp: async (email, password) => {
      if (password.length < 8) throw new Error("Bitte ein Passwort mit mindestens 8 Zeichen wählen.");
      if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email.trim())) throw new Error("Bitte eine gültige E-Mail-Adresse eingeben.");
      return { signed_in: false, confirm: true };
    },
    cloudSignIn: async (email, password) => {
      if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email.trim())) throw new Error("Bitte eine gültige E-Mail-Adresse eingeben.");
      if (!password) throw new Error("Bitte das Passwort eingeben.");
      demoCloud = { ...demoCloud, signed_in: true, email: email.trim().toLowerCase() };
      return cloudView();
    },
    cloudSignInGoogle: async () => { demoCloud = { ...demoCloud, signed_in: true, email: "demo@gmail.com" }; return cloudView(); },
    cloudSignOut: async () => { demoCloud = { ...demoCloud, signed_in: false, email: "" }; return cloudView(); },
    cloudSync: async () => {
      if (!demoCloud.signed_in) throw new Error("Nicht angemeldet.");
      demoCloud = { ...demoCloud, syncing: true };
      emit({ type: "cloud", status: cloudView() });
      await new Promise(r => setTimeout(r, 700));
      demoCloud = { ...demoCloud, syncing: false, last_sync: Math.floor(Date.now() / 1000), summary: "Alles auf dem neuesten Stand.", error: "" };
      emit({ type: "cloud", status: cloudView() });
      return cloudView();
    },
    cloudSetAuto: async (enabled) => { demoCloud = { ...demoCloud, auto: enabled }; return cloudView(); },
    cloudDeleteAccount: async () => { demoCloud = { ...demoCloud, signed_in: false, email: "" }; return cloudView(); },
    localUsage: async () => usage,
    resetLocalUsage: async () => {
      usage = { today: emptyTotals(), month: emptyTotals(), total: emptyTotals(), last: null };
      emit({ type: "local_usage", usage });
      return usage;
    },
    refreshConnectors: async () => (settings.connectors ?? []).filter((c: Connector) => c.enabled).map((c: Connector) => ({ id: c.id, name: c.name, ok: false, tools: [], error: "Verbindungen laufen in der Desktop-App.", has_token: !!secrets[`connector_${c.id}_token`] })),
    checkConnector: async () => { throw new Error("Verbindungen lassen sich in der Desktop-App prüfen."); },
    checkApiKey: async () => { throw new Error("Die Schlüsselprüfung ist nur in der Desktop-App verfügbar."); },
    clearHistory: async () => { currentConversation = null; },
    listJobs: async () => [],
    cancelJob: async () => {},
    checkJobActions: async () => [],
    resolveJobAction: async () => [],
    retryJob: async () => [],
    listConversations: async () => conversations.map(({ id, title, updated }) => ({ id, title, updated })),
    openConversation: async (id) => {
      const entry = conversations.find((c) => c.id === id);
      if (!entry) throw new Error("Dieses Gespräch gibt es nicht mehr.");
      currentConversation = id;
      return [...entry.lines];
    },
    deleteConversation: async (id) => {
      const before = conversations.length;
      conversations = conversations.filter((c) => c.id !== id);
      if (currentConversation === id) {
        currentConversation = null;
        emit({ type: "conversation_cleared" });
      }
      return conversations.length < before;
    },
    flashcardsSession,
    learnMistakes: async (deck, list) => {
      if (settings.tool_permissions?.notes === false) throw new Error("Aktiviere „Notizen, Aufgaben & Lernkarten“ in den Einstellungen.");
      let added = 0, known = 0;
      for (const { front, back } of list) {
        const card = cards.find(c => c.deck === deck && c.front.toLowerCase() === front.toLowerCase());
        if (card) { card.weak = Math.min(card.weak + 1, 5); card.due = Math.min(card.due, today()); known++; }
        else { cards.push({ id: ++cardId, deck, front, back, reps: 0, interval: 0, ease: 2.5, lapses: 0, due: today(), weak: 1 }); added++; }
      }
      return { deck, added, known, stats: studyStats() };
    },
    telemetryStatus,
    telemetrySet: async consent => { telemetryConsent = consent ? "on" : "off"; if (!consent) telemetryCounts.clear(); return telemetryStatus(); },
    telemetryForget: async () => { telemetryCounts.clear(); return telemetryStatus(); },
    telemetryTrack: async event => { if (telemetryConsent === "on") telemetryCounts.set(event, (telemetryCounts.get(event) ?? 0) + 1); },
    flashcardsGrade: async (id, grade) => {
      if (settings.tool_permissions?.notes === false) throw new Error("Aktiviere „Notizen, Aufgaben & Lernkarten“ in den Einstellungen.");
      const card = cards.find(c => c.id === id);
      if (!card) throw new Error("Lernkarte nicht gefunden.");
      const now = today();
      const next = schedule(card, grade, now);
      Object.assign(card, next, { weak: grade === "again" ? Math.min(card.weak + 1, 5) : grade === "hard" ? card.weak : Math.max(card.weak - 1, 0) });
      const row = studyDays.get(now) ?? { reviews: 0, correct: 0 };
      studyDays.set(now, { reviews: row.reviews + 1, correct: row.correct + (grade === "again" ? 0 : 1) });
      return { card: { ...cardView(card), next: duePhrase(next.due - now) }, stats: studyStats() };
    },
    listReminders: async () => reminders,
    deleteSkill: async (id) => { const before = demoSkills.length; demoSkills = demoSkills.filter(s => s.id !== id); return demoSkills.length < before; },
    deleteRoutine: async (id) => { const before = demoRoutines.length; demoRoutines = demoRoutines.filter(r => r.id !== id); return demoRoutines.length < before; },
    cancelReminder: async (id) => {
      const timer = reminderTimers.get(id);
      if (timer) clearTimeout(timer);
      reminderTimers.delete(id);
      const before = reminders.length;
      reminders = reminders.filter(r => r.id !== id);
      return reminders.length < before;
    },
    listMemory: async () => memory,
    deleteMemory: async (id) => { const before = memory.length; memory = memory.filter((m) => m.id !== id); return memory.length < before; },
    memoryOverview: async () => ({ enabled: true, episodes_enabled: true, facts: memory, episodes: demoEpisodes, skills: demoSkills, max_facts: 150 }),
    addMemory: async (fact) => {
      const clean = fact.trim().replace(/\s+/g, " ");
      if (!clean) throw new Error("Der Eintrag ist leer.");
      if (memory.some(m => m.fact.toLowerCase() === clean.toLowerCase())) throw new Error("Das weiß James schon.");
      memory = [...memory, { id: ++memoryId, fact: clean, created: new Date().toISOString().slice(0, 16).replace("T", " ") }];
      return memoryId;
    },
    updateMemory: async (id, fact) => {
      const clean = fact.trim().replace(/\s+/g, " ");
      if (!clean) throw new Error("Der Eintrag ist leer.");
      const found = memory.some(m => m.id === id);
      memory = memory.map(m => m.id === id ? { ...m, fact: clean } : m);
      return found;
    },
    deleteEpisode: async (id) => { const before = demoEpisodes.length; demoEpisodes = demoEpisodes.filter(e => e.id !== id); return demoEpisodes.length < before; },
    clearEpisodes: async () => { const count = demoEpisodes.length; demoEpisodes = []; return count; },
    previewVoice: async () => { throw new Error("Die Vorschau der Online-Stimmen benötigt die Desktop-App."); },
    synthesizeSpeech: async () => { throw new Error("Online-Stimmen sind nur in der Desktop-App verfügbar."); },
    voiceServerStatus: async () => ({ installed: false, running: false, ready: false, device: "", error: "" }),
    voiceServerInstall: async () => { throw new Error("Die Qwen-Stimme lässt sich in der Desktop-App einrichten."); },
    voiceServerStart: async () => { throw new Error("Die Qwen-Stimme läuft nur in der Desktop-App."); },
    voiceServerSpeak: async () => { throw new Error("Die Qwen-Stimme läuft nur in der Desktop-App."); },
    miniWindows: async () => [],
    miniPreview: async () => { throw new Error("James Mini ist in der Windows-App verfügbar."); },
    miniStep: async () => { throw new Error("James Mini ist in der Windows-App verfügbar."); },
    miniCancel: async () => {},
    miniDock: async () => {},
    startLive: async () => { throw new Error("James Live ist in der Windows-App verfügbar."); },
    transcribeAudio: async () => { throw new Error("Spracherkennung ist nur in der Desktop-App verfügbar."); },
    connectChatgpt: async () => { throw new Error("Nur in der Desktop-App verfügbar."); },
    screenshotText: async () => { throw new Error("Die lokale Texterkennung ist in der Windows-App verfügbar."); },
    disconnectChatgpt: async () => {},
    chatgptModels: async () => [],
    googleStatus: async () => ({ configured: false, connected: false, legacy: false, requested: [], grants: [] }),
    cancelGoogleLogin: async () => {},
    checkGoogle: async () => { throw new Error("Nur in der Desktop-App verfügbar."); },
    connectGoogle: async () => { throw new Error("Nur in der Desktop-App verfügbar."); },
    disconnectGoogle: async () => {},
    walletOptions: async () => ({ issuers: [], networks: [] }),
    createWalletPass: async () => { throw new Error("Die Signatur ist in der Windows-App verfügbar."); },
    walletTransferStatus: async () => "cancelled",
    cancelWalletTransfer: async () => {},
    openUrl: async (url) => void window.open(url, "_blank", "noopener"),
    minimize: () => {},
    toggleMaximize: () => {},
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
  if (!singleton) singleton = (isDesktop ? realBackend() : Promise.resolve(mockBackend()))
    .catch(error => { singleton = null; throw error; });
  return singleton;
}

export type { Backend };
