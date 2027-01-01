// Brücke zum Rust-Kern. Im echten Fenster über Tauri-IPC; im Browser (Vite-Dev
// ohne Tauri) über einen Mock, damit Oberfläche und Panels auch so testbar sind.

import type { WalletDraft, WalletOptions, WalletShare, WalletPhase } from "./walletLogic";
import type { GoogleAccess, GoogleStatus, GoogleCheck } from "./workspaceAccess";
import type { MiniTask, MiniView, MiniWindow } from "./miniLogic";
import type { EnduranceLimits } from "./enduranceLogic";
import type { Job, UiEvent } from "./types";
import type { UsageSummary } from "./usageLogic";
import type { Flashcard, FlashcardSession, Grade, StudyStats } from "./learnLogic";
import type { PlanRequest, PaidPlan, ResearchAction, ResearchStatus } from "./earnings";
import type { ExtractedAttachment, RoutePreview, SendAttachment } from "./attachmentLogic";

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
export interface EngineLoaded { file: string; size: number; context: number; gpu_layers?: number; layers?: number }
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
  localModels(provider: string): Promise<{ port: number; models: string[]; incomplete?: string[]; sizes?: Record<string, number>; running?: boolean }>;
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
  /** Native Spracherkennung im Rust-Kern: fehlende Dateien [Datei, Adresse im Zwischenspeicher]. */
  sttNativeMissing(): Promise<[string, string][]>;
  sttNativeImport(file: string, data: string): Promise<boolean>;
  sttNativePrepare(): Promise<void>;
  /** 16-kHz-Mono als Base64 (Float32, Little Endian). */
  sttNativeRecognize(audio: string, quick?: boolean): Promise<string>;
  sttNativeKeep(on: boolean): Promise<void>;
  /** Lädt die genaue Erkennung vor, während noch aufgenommen wird. */
  sttNativeWarm(): Promise<void>;
  /** Native Stimme James im Rust-Kern: fehlende Dateien [Datei, Adresse im Zwischenspeicher]. */
  ttsNativeMissing(): Promise<[string, string][]>;
  /** Ein Stück einer Stimmdatei (Base64) ab `offset`; true = Datei vollständig. */
  ttsNativeImport(file: string, offset: number, data: string): Promise<boolean>;
  ttsNativeDownload(onProgress: (part: number) => void): Promise<void>;
  /** Abtastrate (u32) und danach Mono-Samples (f32), Little Endian. */
  ttsNativeSpeak(text: string, speed: number, fine?: boolean): Promise<ArrayBuffer>;
  ttsNativeWarm(): Promise<void>;
  ttsNativeRemove(): Promise<void>;
  previewVoice(voice: string, gender: string, engine?: string): Promise<string>;
  synthesizeSpeech(text: string): Promise<string>;
  /** Lokaler Stimm-Server (Qwen3-TTS auf der Grafikkarte). */
  voiceServerStatus(): Promise<VoiceServerStatus>;
  voiceServerInstall(): Promise<void>;
  voiceServerStart(): Promise<void>;
  /** WAV als Base64. */
  voiceServerSpeak(text: string, gender?: string): Promise<string>;
  /** Fällige Lernkarten eines Stapels (leer = alle) samt Übersicht; `weak` = Schwächen statt fälliger Karten. */
  flashcardsSession(deck?: string, weak?: boolean, practice?: boolean): Promise<FlashcardSession>;
  flashcardsCreate(deck: string, cards: { front: string; back: string }[]): Promise<MistakeResult>;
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
  const listeners: Listener[] = [];
  const [core, { listen }] = await Promise.all([
    import("@tauri-apps/api/core"),
    import("@tauri-apps/api/event"),
  ]);
  const invoke: Invoke = core.invoke;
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
    sttNativeMissing: () => invoke("stt_native_missing"),
    sttNativeImport: (file, data) => invoke("stt_native_import", { file, data }),
    sttNativePrepare: () => invoke("stt_native_prepare"),
    sttNativeRecognize: (audio, quick = false) => invoke("stt_native_recognize", { audio, quick }),
    sttNativeKeep: on => invoke("stt_native_keep", { on }),
    sttNativeWarm: () => invoke("stt_native_warm"),
    ttsNativeMissing: () => invoke("tts_native_missing"),
    ttsNativeImport: (file, offset, data) => invoke("tts_native_import", { file, offset, data }),
    ttsNativeDownload: onProgress => invoke("tts_native_download", { progress: new core.Channel<number>(onProgress) }),
    ttsNativeSpeak: (text, speed, fine = false) => invoke("tts_native_speak", { text, speed, fine }),
    ttsNativeWarm: () => invoke("tts_native_warm"),
    ttsNativeRemove: () => invoke("tts_native_remove"),
    previewVoice: (voice, gender, engine) => invoke("preview_voice", { voice, gender, engine: engine ?? null }),
    synthesizeSpeech: (text) => invoke("synthesize_speech", { text }),
    voiceServerStatus: () => invoke("voice_server_status"),
    voiceServerInstall: () => invoke("voice_server_install"),
    voiceServerStart: () => invoke("voice_server_start"),
    voiceServerSpeak: (text, gender) => invoke("voice_server_speak", { text, gender: gender ?? null }),
    flashcardsSession: (deck, weak, practice) => invoke("flashcards_session", { deck: deck ?? "", weak: !!weak, practice: !!practice }),
    flashcardsCreate: (deck, cards) => invoke("flashcards_create", { deck, cards }),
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

let singleton: Promise<Backend> | null = null;
export function getBackend(): Promise<Backend> {
  if (!singleton) singleton = (isDesktop ? realBackend() : import("./browserBackend").then(module => module.mockBackend()))
    .catch(error => { singleton = null; throw error; });
  return singleton;
}

export type { Backend };
