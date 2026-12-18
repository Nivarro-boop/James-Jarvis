import { base64ToBlob, stopVoice } from "./voiceOutput";
import { useEffect, useRef, useState } from "react";
import { getBackend, isDesktop, type Connector, type ConnectorStatus, type MemoryEntry, type VoiceServerStatus } from "./backend";
import { localModelAvailable, setupProblems, verifyAndSaveKey } from "./setupLogic";
import { sortVoices, speakText, speechText, spokenForm, voiceGender } from "./speech";
import { localVoiceLabel, localVoiceStored, nativeRate } from "./localTts";
import { permissionGroups, permissionsFrom } from "./security";
import { prepareLocalVoice, useStore } from "./store";
import { GOOGLE_VOICES, VOICE_CHOICES, localVoice, voiceChoice } from "./voiceChoice";
import { loadLocalStt, localVoiceRemove, localVoiceSynthesize } from "./voiceHost";
import { AudioLines, Cpu, MessageCircle, Plug, Trash2, X } from "lucide-react";
import { BrandMark } from "./Navigation";
import { UsageDetails } from "./LocalUsage";
import { useWorkspaceDialog } from "./workspaceDialog";
import { Account } from "./Account";
import { TelemetrySettings } from "./TelemetryConsent";
import { EngineSetup } from "./EngineSetup";
import { STANDARD_MODEL } from "./modelsLogic";
import { Wallet } from "./TicketTools";
import { MEASUREMENT_LABEL, clampPrice, clampWatts, formatEnergy, formatTokens, measurement, powerWatts, totalEnergyWh } from "./usageLogic";

export type SettingsSection = "general" | "voice" | "account" | "advanced" | "usage" | "connections" | "privacy" | "desktop";
type Tab = "general" | "voice" | "account" | "advanced";
/** Ältere Bereiche liegen in vier Reitern: Fenster und Start unter Allgemein, der Rest unter Erweitert. */
const tabOf = (section: SettingsSection): Tab => section === "voice" || section === "account" ? section : section === "general" || section === "desktop" ? "general" : "advanced";
type Props = { initialSection?: SettingsSection; settings: any; onSaved: (settings: any) => void; onClose: () => void; onModels?: () => void };
type Model = { slug: string; display_name: string };
const names: Record<string, string> = { openai: "OpenAI", anthropic: "Anthropic", gemini: "Gemini" };
/** Chatmodell, das James für lokale KI selbst lädt: klein genug, dass die Grafikkarte Platz für die Stimme behält. */
const DEFAULT_LOCAL_MODEL = { lmstudio: "qwen/qwen3.5-2b", ollama: "qwen3.5:2b" };
const DEFAULT_LOCAL_LABEL = "Qwen 3.5 2B";
type LocalProvider = keyof typeof DEFAULT_LOCAL_MODEL;
const LOCAL_PROVIDERS: LocalProvider[] = ["lmstudio", "ollama"];
const LOCAL_NAMES: Record<LocalProvider, string> = { lmstudio: "LM Studio", ollama: "Ollama" };
/** Cloud-Anbieter für die Automatik (schwierige Fragen). */
const CLOUD_NAMES: Record<string, string> = { chatgpt: "ChatGPT-Konto", anthropic: "Claude (API-Schlüssel)", openai: "OpenAI (API-Schlüssel)", gemini: "Gemini (API-Schlüssel)" };
type LocalScan = { status: "loading" | "downloading" | "ready" | "error" | "download-error"; models: string[]; port: number; message: string; running?: boolean };
const defaults = { local: STANDARD_MODEL, lmstudio: DEFAULT_LOCAL_MODEL.lmstudio, ollama: DEFAULT_LOCAL_MODEL.ollama, openai: "gpt-6-luna", anthropic: "claude-sonnet-5-5", gemini: "gemini-2.5-flash", chatgpt: "" };
const keyPages: Record<string, string> = {
  openai: "https://platform.openai.com/api-keys",
  anthropic: "https://platform.claude.com/settings/keys",
  gemini: "https://aistudio.google.com/app/apikey",
};
/** Diese Stimmen stehen oben in der Auswahl, alle anderen unter „Weitere Stimmen“. */
const MAIN_VOICES = new Set<string>(["james", "google_male", "google_female", "openai", "system"]);
const SECTIONS: [Tab, string][] = [["general", "Allgemein"], ["voice", "Stimme"], ["account", "Konto"], ["advanced", "Erweitert"]];
/** Offizielle Download-Seiten der Programme für lokale KI. */
const LOCAL_DOWNLOADS: Record<LocalProvider, string> = { ollama: "https://ollama.com/download/windows", lmstudio: "https://lmstudio.ai/download" };
/** Auswahl bei der Einrichtung: zwei große Karten, seltene Wege als Links darunter. */
const SETUP_CHOICES = [
  { id: "local", icon: Cpu, title: "Auf diesem PC", text: "Kostenlos und privat.", badge: "Empfohlen" },
  { id: "chatgpt", icon: MessageCircle, title: "ChatGPT-Konto", text: "Nutzt dein ChatGPT-Abo (Go, Plus, Pro oder Business), ohne Kosten pro Frage.", badge: "" },
] as const;
const SETUP_EXTRAS = [{ id: "api", label: "mit API-Schlüssel" }, { id: "mock", label: "nur ausprobieren" }] as const;
const choiceOf = (provider: string) => provider === "local" || provider === "lmstudio" || provider === "ollama" ? "local" : provider in names ? "api" : provider;
const TEST_TEXT = "Hallo, ich bin James. Dein Termin ist um 9:05 Uhr. Soll ich dich 10 Min. vorher erinnern?";
const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);

/** Vorlagen für häufige Verbindungen. Alles bleibt danach änderbar. */
const PRESETS = [
  { id: "custom_http", label: "Eigener Server (Adresse)", kind: "http", name: "", url: "https://", command: "", args: "", hint: "Adresse eines MCP-Servers mit Streamable HTTP, zum Beispiel aus Zapier, Make oder deinem eigenen Dienst." },
  { id: "custom_stdio", label: "Programm auf diesem PC", kind: "stdio", name: "", url: "", command: "npx", args: "-y\n", hint: "Startet einen MCP-Server auf diesem PC. Ein Argument pro Zeile." },
  { id: "files", label: "Dateien in einem Ordner", kind: "stdio", name: "Dateien", url: "", command: "npx", args: "-y\n@modelcontextprotocol/server-filesystem\nC:\\Users\\Name\\Documents", hint: "Lesen und Schreiben nur im angegebenen Ordner. Benötigt Node.js. Passe den Ordner in der letzten Zeile an." },
  { id: "github", label: "GitHub", kind: "http", name: "GitHub", url: "https://api.githubcopilot.com/mcp/", command: "", args: "", hint: "Trage ein persönliches GitHub-Token als Zugangsschlüssel ein." },
] as const;

/** Kennung aus dem Namen: Kleinbuchstaben und Ziffern, eindeutig. */
function connectorId(name: string, taken: string[]): string {
  const base = name.toLowerCase().replace(/ä/g, "ae").replace(/ö/g, "oe").replace(/ü/g, "ue").replace(/ß/g, "ss").replace(/[^a-z0-9]/g, "").slice(0, 16) || "app";
  let id = base;
  for (let i = 2; taken.includes(id); i++) id = `${base}${i}`;
  return id;
}

function Connections({ connected, act, working }: { connected: Record<string, boolean>; act: (action: () => Promise<void>, success: string) => Promise<void>; working: boolean }) {
  const saved: Connector[] = useStore(s => s.settings.connectors ?? []);
  const [status, setStatus] = useState<ConnectorStatus[] | null>(null);
  const [preset, setPreset] = useState<string>("");
  const [form, setForm] = useState({ name: "", kind: "http" as "http" | "stdio", url: "", command: "", args: "", token: "" });
  const [found, setFound] = useState<string[] | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [tokens, setTokens] = useState<Record<string, string>>({});
  useEffect(() => {
    let current = true;
    void getBackend().then(b => b.refreshConnectors()).then(list => { if (current) setStatus(list); }).catch(() => {});
    return () => { current = false; };
  }, []);
  const choose = (id: string) => {
    const template = PRESETS.find(p => p.id === id);
    setPreset(id);
    setFound(null);
    setError("");
    if (template) setForm({ name: template.name, kind: template.kind, url: template.url, command: template.command, args: template.args, token: "" });
  };
  const draft = (): Connector => ({
    id: connectorId(form.name, saved.map(c => c.id)), name: form.name.trim(), kind: form.kind,
    command: form.kind === "stdio" ? form.command.trim() : "", args: form.kind === "stdio" ? form.args.split("\n").map(a => a.trim()).filter(Boolean) : [],
    url: form.kind === "http" ? form.url.trim() : "", enabled: true,
  });
  // Speichert sofort, ohne die anderen offenen Einstellungen zu übernehmen.
  const store = async (connectors: Connector[]) => {
    const backend = await getBackend();
    const current = useStore.getState().settings;
    await backend.saveSettings({ ...current, connectors });
    const boot = await backend.bootstrap();
    useStore.getState().updateSettings(boot.settings ?? { ...current, connectors });
  };
  const refresh = async () => setStatus(await (await getBackend()).refreshConnectors());
  const run = async (task: () => Promise<void>) => {
    setBusy(true); setError("");
    try { await task(); } catch (e) { setError(messageOf(e)); } finally { setBusy(false); }
  };
  const check = () => run(async () => {
    setFound(null);
    if (!form.name.trim()) throw new Error("Bitte gib der Verbindung einen Namen.");
    setFound(await (await getBackend()).checkConnector(draft(), form.token));
  });
  const add = () => run(async () => {
    if (!form.name.trim()) throw new Error("Bitte gib der Verbindung einen Namen.");
    const connector = draft();
    await store([...saved, connector]);
    if (form.token.trim()) await (await getBackend()).setSecret(`connector_${connector.id}_token`, form.token.trim());
    setPreset(""); setFound(null);
    await refresh();
  });
  const toggle = (id: string, enabled: boolean) => run(async () => { await store(saved.map(c => c.id === id ? { ...c, enabled } : c)); await refresh(); });
  const remove = (id: string) => run(async () => {
    // Erst den Schlüssel löschen: scheitert das, bleibt die Verbindung sichtbar und man kann es erneut versuchen.
    await (await getBackend()).setSecret(`connector_${id}_token`, "");
    await store(saved.filter(c => c.id !== id));
    await refresh();
  });
  const saveToken = (id: string) => run(async () => {
    await (await getBackend()).setSecret(`connector_${id}_token`, (tokens[id] ?? "").trim());
    setTokens(old => ({ ...old, [id]: "" }));
    await refresh();
  });
  const template = PRESETS.find(p => p.id === preset);
  return <>
    <h3>Verbindungen</h3>
    <p>Verbinde James mit anderen Apps, ähnlich wie Apps in ChatGPT. James nutzt dafür das offene Model Context Protocol (MCP). Jeder Aufruf einer verbundenen App braucht deine Freigabe.</p>
    <div className="setting-card"><h4>Google <span className="connection">{connected.google ? "Verbunden" : "Nicht verbunden"}</span></h4>
      <p>James kann Gmail durchsuchen und Mails senden, Drive-Dateien und Kontakte lesen sowie Termine und Aufgaben abrufen und anlegen. Google verlangt dafür auch Rechte zum Bearbeiten von Terminen und Aufgaben.</p>
      <p>Im Chat fragt James vor jedem Zugriff nach. Ergebnisse gehen an das gewählte KI-Modell und bei Cloud-Modellen an dessen Anbieter. Antworten können im Verlauf und bei aktivierter Kontosynchronisierung online gespeichert werden.</p>
      <p>Schreibzugriffe gibst du zusätzlich unter Datenschutz und Gedächtnis frei. Nur wenn du die automatische Ticketzustellung einschaltest, prüft James Gmail im Hintergrund ohne KI und sendet erkannte Ticketanhänge ohne Rückfrage an die bestätigte Adresse.</p>
      <p>James speichert die Google-Anmeldung verschlüsselt auf diesem PC. „Google trennen“ beendet auch die Ticketzustellung.</p>
      {!connected.google && <details><summary>Google meldet „Zugriff blockiert“?</summary><p>Prüfe, welches Google-Konto im Browser ausgewählt ist. Nennt Google ausdrücklich einen Test, muss dieses Konto für die Testphase freigeschaltet sein. Bei einem verwalteten Konto können auch Regeln deiner Schule oder Firma den Zugriff sperren.</p></details>}
      {!connected.google ? <button disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.connectGoogle(); }, "Google verbunden.")}>{working ? "Warte auf Google …" : "Mit Google verbinden"}</button>
        : <button disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.disconnectGoogle(); }, "Google getrennt.")}>Google trennen</button>}
    </div>
    <Wallet settings />
    {saved.length > 0 && <ul className="connector-list" aria-label="Verbundene Apps">
      {saved.map(c => {
        const state = status?.find(s => s.id === c.id);
        return <li key={c.id} className="setting-card">
          <h4><Plug /> {c.name} <span className={`connection${state && !state.ok && c.enabled ? " bad" : ""}`}>
            {!c.enabled ? "Aus" : !state ? "Wird geprüft …" : state.ok ? `${state.tools.length} Werkzeuge` : "Fehler"}</span></h4>
          <p className="muted">{c.kind === "http" ? c.url : [c.command, ...c.args].join(" ")}</p>
          {state && !state.ok && c.enabled && <p className="settings-error">{state.error}</p>}
          {state?.ok && state.tools.length > 0 && <details><summary>Werkzeuge anzeigen</summary><p>{state.tools.join(", ")}</p></details>}
          {c.kind === "http" && <label>Zugangsschlüssel {state?.has_token ? "(gespeichert)" : "(optional)"}<input type="password" autoComplete="off" value={tokens[c.id] ?? ""}
            onChange={e => setTokens(old => ({ ...old, [c.id]: e.target.value }))} placeholder={state?.has_token ? "Zum Ersetzen eingeben" : "Token oder API-Schlüssel"} /></label>}
          <div className="setting-actions">
            {c.kind === "http" && <button type="button" disabled={busy || !(tokens[c.id] ?? "").trim()} onClick={() => void saveToken(c.id)}>Schlüssel speichern</button>}
            <button type="button" disabled={busy} onClick={() => void toggle(c.id, !c.enabled)}>{c.enabled ? "Ausschalten" : "Einschalten"}</button>
            <button type="button" disabled={busy} onClick={() => void remove(c.id)}><Trash2 /> Entfernen</button>
          </div>
        </li>;
      })}
    </ul>}
    <div className="setting-card"><h4>App hinzufügen</h4>
      <label>Vorlage<select value={preset} onChange={e => choose(e.target.value)}>
        <option value="">Vorlage auswählen …</option>
        {PRESETS.map(p => <option key={p.id} value={p.id}>{p.label}</option>)}
      </select></label>
      {template && <>
        <p>{template.hint}</p>
        <label>Name<input value={form.name} maxLength={60} onChange={e => setForm({ ...form, name: e.target.value })} placeholder="z. B. Notizen-App" /></label>
        {form.kind === "http" ? <>
          <label>Adresse<input value={form.url} onChange={e => setForm({ ...form, url: e.target.value })} placeholder="https://…/mcp" /></label>
          <label>Zugangsschlüssel (optional)<input type="password" autoComplete="off" value={form.token} onChange={e => setForm({ ...form, token: e.target.value })} /></label>
        </> : <>
          <label>Befehl<input value={form.command} onChange={e => setForm({ ...form, command: e.target.value })} placeholder="npx" /></label>
          <label>Argumente (eines pro Zeile)<textarea rows={4} value={form.args} onChange={e => setForm({ ...form, args: e.target.value })} /></label>
          <p className="muted">Das Programm läuft mit deinen Windows-Rechten. Füge nur Server hinzu, denen du vertraust.</p>
        </>}
        <div className="setting-actions">
          <button type="button" disabled={busy || !isDesktop} onClick={() => void check()}>{busy ? "Bitte warten …" : "Verbindung testen"}</button>
          <button type="button" className="primary" disabled={busy || !form.name.trim()} onClick={() => void add()}>Hinzufügen</button>
        </div>
        {found && <p className="settings-notice">Verbunden · {found.length} Werkzeuge{found.length ? `: ${found.slice(0, 12).join(", ")}${found.length > 12 ? " …" : ""}` : ""}</p>}
      </>}
      {error && <p className="settings-error" role="alert">{error}</p>}
    </div>
  </>;
}

export function Settings({ initialSection = "general", settings, onSaved, onClose, onModels }: Props) {
  const dialog = useWorkspaceDialog();
  const onboarding = !settings.setup_done;
  const [voices, setVoices] = useState<SpeechSynthesisVoice[]>([]);
  useEffect(() => {
    if (typeof speechSynthesis === "undefined") return;
    const refreshVoices = () => setVoices(sortVoices(speechSynthesis.getVoices()));
    refreshVoices();
    speechSynthesis.addEventListener("voiceschanged", refreshVoices);
    return () => { speechSynthesis.removeEventListener("voiceschanged", refreshVoices); speechSynthesis.cancel(); };
  }, []);
  // Bei der Einrichtung gilt die neue Standardstimme, auch wenn noch die frühere Voreinstellung gespeichert ist.
  // Bei der Einrichtung ist das Mikrofon an; James ist ein Sprachassistent. Abwählen bleibt möglich.
  const [draft, setDraft] = useState({ ...settings, ...(!settings.setup_done && ["", "auto", "martin", "piper_hd", "canora"].includes(settings.tts_engine ?? "") ? { tts_engine: "james" } : {}),
    ...(!settings.setup_done ? { mic_enabled: true, wake_word: true, transcription_model: "local" } : {}),
    tool_permissions: permissionsFrom(settings.tool_permissions), models: { ...defaults, ...settings.models } });
  const [section, setTab] = useState<Tab>(onboarding && initialSection !== "voice" ? "general" : tabOf(initialSection));
  /** Aufgeklappte Gruppe unter „Erweitert“. */
  const [focus, setFocus] = useState<SettingsSection>(initialSection);
  const setSection = (target: SettingsSection) => { setTab(tabOf(target)); setFocus(target); };
  const [keys, setKeys] = useState<Record<string, string>>({});
  const [connected, setConnected] = useState<Record<string, boolean>>(useStore.getState().secrets);
  // Lokale Modellserver: LM Studio und Ollama werden gemeinsam gesucht, ohne Port-Eingabe.
  const [localScans, setLocalScans] = useState<Partial<Record<LocalProvider, LocalScan>>>({});
  const [engineReady, setEngineReady] = useState(false);
  const autoDownloaded = useRef(new Set<string>());
  const scanGeneration = useRef(0);
  const skipScan = useRef(false);
  const [models, setModels] = useState<Model[]>([]);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [working, setWorking] = useState(false);
  // Lokale Stimme: null = wird geprüft, sonst ob das Modell auf dem Rechner liegt.
  const [piperReady, setPiperReady] = useState<boolean | null>(null);
  const download = useStore(s => s.voiceDownload);
  const testAudio = useRef<HTMLAudioElement | null>(null);
  const previewGeneration = useRef(0);
  // Gedächtnis: null = noch nicht geladen.
  const [memory, setMemory] = useState<MemoryEntry[] | null>(null);
  const update = (name: string, value: unknown) => { setError(""); setNotice(""); setDraft((s: any) => ({ ...s, [name]: value })); };
  const refresh = async () => { const b = await getBackend(); const boot = await b.bootstrap(); setConnected(boot.secrets ?? {}); useStore.setState({ secrets: boot.secrets ?? {} }); return boot; };
  const loadModels = async () => {
    const backend = await getBackend();
    const list = await backend.chatgptModels();
    setModels(list);
    if (!list.length) throw new Error("Dein Konto hat keine verfügbaren ChatGPT-Modelle geliefert. Bitte prüfe die Freigabe für die Plannutzung und versuche es erneut.");
    setDraft((previous: any) => list.some(m => m.slug === previous.models.chatgpt) ? previous : { ...previous, models: { ...previous.models, chatgpt: list[0].slug } });
    return list;
  };
  useEffect(() => { if (connected.chatgpt) void loadModels().catch(e => setError(messageOf(e))); }, []);
  const act = async (action: () => Promise<void>, success: string) => {
    setWorking(true); setError(""); setNotice("");
    try { await action(); await refresh(); setNotice(success); } catch (e) { await refresh().catch(() => {}); setError(messageOf(e)); } finally { setWorking(false); }
  };
  const finishChatgptLogin = async () => { await loadModels(); };
  const setKey = async (provider: string, remove = false) => act(async () => {
    const value = remove ? "" : (keys[provider] ?? "").trim();
    const b = await getBackend();
    if (remove) {
      await b.setSecret(`${provider}_api_key`, "");
      // Ohne Schlüssel keine Automatik zu diesem Anbieter, sonst springt sie beim nächsten Schlüssel unbemerkt wieder an.
      if (draft.auto_cloud === provider) update("auto_cloud", "");
    }
    else await verifyAndSaveKey(b, provider, value);
    setKeys(old => ({ ...old, [provider]: "" }));
  }, remove ? "Schlüssel entfernt." : "Schlüssel vom Anbieter akzeptiert und gespeichert.");
  const openKeyPage = async (provider: string) => {
    try { const b = await getBackend(); await b.openUrl(keyPages[provider]); }
    catch { setError("Die Seite konnte nicht geöffnet werden. Bitte Internetverbindung und Standardbrowser prüfen."); }
  };
  const problems = setupProblems(draft, connected, keys);
  /** Bei der Einrichtung lädt die Stimme nach dem Start im Hintergrund (`updateSettings`). */
  const save = async (): Promise<boolean> => {
    if (startBlocked) return false;
    if (engine && !engineReady && draft.models.local !== (settings.models?.local || STANDARD_MODEL)) {
      setError("Bitte lade das gewählte Modell zuerst oder wähle ein installiertes Modell.");
      return false;
    }
    const accountProblems = setupProblems(draft, connected, keys, false);
    if (accountProblems.length) {
      setError(accountProblems.join(" "));
      setSection("general");
      return false;
    }
    if (onboarding && draft.provider === "chatgpt" && !models.some(m => m.slug === draft.models.chatgpt)) {
      setError("Bitte lade zuerst die verfügbaren ChatGPT-Modelle erneut.");
      setSection("general");
      return false;
    }
    if (problems.length) {
      setError(problems.join(" "));
      setSection("voice");
      return false;
    }
    setWorking(true); setError(""); setNotice("");
    try {
      const backend = await getBackend();
      // Text left in a key field is part of the user's Save action, too.
      for (const [provider, value] of Object.entries(keys)) {
        if (value.trim()) {
          try { await verifyAndSaveKey(backend, provider, value); }
          catch (e) { throw new Error(`${names[provider] ?? provider}: ${messageOf(e)}`); }
        }
      }
      // Verbindungen werden im eigenen Bereich sofort gespeichert.
      // Halb getippte Zahlen im Verbrauch nie als ungültige Einstellung speichern.
      const power = {
        ...(draft.power_watts !== undefined ? { power_watts: clampWatts(draft.power_watts) } : {}),
        ...(draft.power_price !== undefined ? { power_price: clampPrice(draft.power_price) } : {}),
      };
      const next = { ...draft, ...power, connectors: useStore.getState().settings.connectors ?? [], setup_done: true };
      await backend.saveSettings(next);
      const boot = await backend.bootstrap();
      useStore.setState({ secrets: boot.secrets ?? {} });
      onSaved(boot.settings ?? next);
      return true;
    } catch (e) {
      // Keys may already be stored although the settings were rejected.
      await refresh().catch(() => {});
      setError(messageOf(e));
      return false;
    } finally { setWorking(false); }
  };

  const choice = voiceChoice(draft);
  const local = localVoice(draft);
  const chooseVoice = (id: string) => {
    const option = VOICE_CHOICES.find(v => v.id === id);
    if (!option) return;
    setError(""); setNotice("");
    setDraft((s: any) => ({ ...s, tts_engine: option.engine, voice_gender: option.gender || s.voice_gender }));
  };
  useEffect(() => {
    if (local === null) { setPiperReady(null); return; }
    let current = true;
    setPiperReady(null);
    void localVoiceStored(local).then((stored) => { if (current) setPiperReady(stored); });
    return () => { current = false; };
  }, [local, download === null]);
  const sttEngine = draft.transcription_model || "local";
  // Lokale Erkennung: null = nicht geladen, Zahl = Fortschritt, "done" = bereit.
  const [sttDownload, setSttDownload] = useState<number | "done" | null>(null);
  const loadStt = async () => {
    setError("");
    setSttDownload(0);
    try { await loadLocalStt(part => setSttDownload(old => old === "done" ? old : part)); setSttDownload("done"); }
    catch (e) { setSttDownload(null); setError(`Lokale Erkennung: ${messageOf(e)}`); }
  };
  // Qwen-Stimme: null = wird geprüft; qwenBusy = laufender Schritt als Text.
  const [qwen, setQwen] = useState<VoiceServerStatus | null>(null);
  const [qwenBusy, setQwenBusy] = useState("");
  useEffect(() => {
    if (draft.tts_engine !== "qwen") return;
    let current = true;
    void getBackend().then(b => b.voiceServerStatus()).then(s => { if (current) setQwen(s); }).catch(() => {});
    return () => { current = false; };
  }, [draft.tts_engine]);
  const qwenAction = async (label: string, step: (b: Awaited<ReturnType<typeof getBackend>>) => Promise<void>) => {
    setError(""); setQwenBusy(label);
    try { const b = await getBackend(); await step(b); setQwen(await b.voiceServerStatus()); setNotice("Qwen-Stimme bereit."); }
    catch (e) { setError(messageOf(e)); setQwen(await (await getBackend()).voiceServerStatus().catch(() => null)); }
    finally { setQwenBusy(""); }
  };
  const downloadVoice = async () => {
    setError(""); setNotice("");
    await prepareLocalVoice(draft, true);
    if (local !== null && await localVoiceStored(local)) { setPiperReady(true); setNotice("Stimme geladen."); }
  };
  const stopTest = () => {
    previewGeneration.current++;
    if (typeof speechSynthesis !== "undefined") speechSynthesis.cancel();
    const audio = testAudio.current;
    testAudio.current = null;
    if (audio) {
      audio.onended = null;
      audio.pause();
      URL.revokeObjectURL(audio.src);
    }
  };
  const testVoice = async () => {
    stopTest(); stopVoice(); setError("");
    const gender = (draft.voice_gender ?? "") as "" | "female" | "male";
    if (local === null && draft.tts_engine !== "openai" && draft.tts_engine !== "google" && draft.tts_engine !== "qwen") { speakText(TEST_TEXT, draft.system_voice, true, undefined, gender, undefined, draft.speech_rate ?? 1); return; }
    setWorking(true);
    const generation = previewGeneration.current;
    const rate = draft.speech_rate ?? 1;
    try {
      const blob = draft.tts_engine === "qwen" ? base64ToBlob(await (await getBackend()).voiceServerSpeak(spokenForm(speechText(TEST_TEXT)), gender), "audio/wav")
        : local !== null ? await localVoiceSynthesize(spokenForm(speechText(TEST_TEXT)), local, rate)
        : draft.tts_engine === "google" ? base64ToBlob(await (await getBackend()).previewVoice(draft.google_voice ?? "", gender, "google"), "audio/wav")
        : base64ToBlob(await (await getBackend()).previewVoice(draft.openai_voice ?? "", gender), "audio/mpeg");
      if (generation !== previewGeneration.current) return;
      const audio = new Audio(URL.createObjectURL(blob));
      audio.playbackRate = local !== null && nativeRate(local) ? 1 : rate;
      testAudio.current = audio;
      audio.onended = () => {
        if (testAudio.current === audio) {
          URL.revokeObjectURL(audio.src);
          testAudio.current = null;
        }
      };
      await audio.play();
    } catch (e) {
      if (generation === previewGeneration.current) {
        stopTest();
        setError(`Stimmprobe: ${messageOf(e)}`);
      }
    } finally { setWorking(false); }
  };
  useEffect(() => stopTest, [section, draft.tts_engine, draft.voice_gender, draft.openai_voice, draft.google_voice, draft.system_voice, draft.speech_rate]);
  useEffect(() => {
    if (section !== "advanced") return;
    let current = true;
    void getBackend().then((b) => b.listMemory()).then((list) => { if (current) setMemory(list); }).catch((e) => { if (current) setError(String(e)); });
    return () => { current = false; };
  }, [section]);
  const forget = async (id: number) => {
    setError("");
    try {
      const backend = await getBackend();
      await backend.deleteMemory(id);
      setMemory(await backend.listMemory());
    } catch (e) { setError(String(e)); }
  };
  const selected = draft.provider as string;
  const isLocal = selected === "ollama" || selected === "lmstudio";
  const chooseLocal = (provider: LocalProvider, port: number, found: string[], model?: string) => {
    const standard = DEFAULT_LOCAL_MODEL[provider];
    if (provider !== selected) skipScan.current = true;
    setDraft((s: any) => ({
      ...s,
      provider,
      ...(provider === "lmstudio" ? { lmstudio_port: port } : {}),
      models: { ...s.models, [provider]: model ?? (found.includes(s.models[provider]) ? s.models[provider] : found.includes(standard) ? standard : found[0] ?? "") },
    }));
  };
  const scanLocal = async (download = false, retry = false) => {
    if (!isLocal) return;
    const generation = ++scanGeneration.current;
    const stale = () => generation !== scanGeneration.current;
    const primary = selected as LocalProvider;
    const setScan = (provider: LocalProvider, scan: Partial<LocalScan>) =>
      setLocalScans(s => ({ ...s, [provider]: { status: "ready", models: [], port: 0, message: "", ...scan } }));
    const loading: LocalScan = { status: "loading", models: [], port: 0, message: "" };
    setLocalScans({ lmstudio: loading, ollama: loading });
    let backend: Awaited<ReturnType<typeof getBackend>>;
    try { backend = await getBackend(); } catch (e) { LOCAL_PROVIDERS.forEach(p => setScan(p, { status: "error", message: messageOf(e) })); return; }
    const scanOne = async (provider: LocalProvider) => {
      try {
        const found = await backend.localModels(provider);
        if (!stale()) setScan(provider, { models: found.models, port: found.port, running: found.running !== false });
        return found;
      } catch (e) {
        if (!stale()) setScan(provider, { status: "error", message: messageOf(e) });
        return null;
      }
    };
    const results = await Promise.all(LOCAL_PROVIDERS.map(scanOne));
    if (stale()) return;
    const found = (provider: LocalProvider) => results[LOCAL_PROVIDERS.indexOf(provider)];
    // Bei der Einrichtung: vorhandene Modelle bevorzugen; erst wenn keine Quelle eines hat, Qwen herunterladen.
    // Laufende Server zuerst: deren Modelle antworten sofort.
    const live = (p: LocalProvider) => (found(p)?.running === false ? 0 : 1);
    const order = [primary, ...LOCAL_PROVIDERS.filter(p => p !== primary)].sort((a, b) => live(b) - live(a));
    let target: LocalProvider = primary;
    let wantDownload = download;
    if (onboarding && !download) {
      const withStandard = order.find(p => found(p)?.models.includes(DEFAULT_LOCAL_MODEL[p]));
      const withAny = order.find(p => (found(p)?.models.length ?? 0) > 0);
      const reachable = order.find(p => found(p));
      target = withStandard ?? withAny ?? reachable ?? primary;
      wantDownload = !withAny && !!reachable && (retry || !autoDownloaded.current.has(target));
    }
    let result = found(target);
    if (wantDownload && result && !result.models.includes(DEFAULT_LOCAL_MODEL[target])) {
      autoDownloaded.current.add(target);
      setScan(target, { status: "downloading", port: result.port });
      try {
        await backend.localDownload(target, DEFAULT_LOCAL_MODEL[target]);
        result = await backend.localModels(target);
        if (stale()) return;
        setScan(target, { models: result.models, port: result.port, running: result.running !== false });
      } catch (e) {
        if (!stale()) setScan(target, { status: "download-error", models: result.models, port: result.port, message: messageOf(e) });
        return;
      }
    }
    if (result) chooseLocal(target, result.port, result.models);
  };
  useEffect(() => {
    if (section !== "general" || !isLocal) { scanGeneration.current++; return; }
    if (skipScan.current) skipScan.current = false;
    else void scanLocal();
    return () => { scanGeneration.current++; };
  }, [selected, section]);
  // Nach der Installation von Ollama oder LM Studio: beim Zurückkehren ins Fenster selbst weitersuchen.
  useEffect(() => {
    if (section !== "general" || !isLocal) return;
    const again = () => {
      const scans = LOCAL_PROVIDERS.map(p => localScans[p]);
      if (scans.some(s => !s || s.status === "loading" || s.status === "downloading" || s.status === "download-error")) return;
      if (scans.some(s => s!.status === "ready" && s!.models.length > 0)) return;
      void scanLocal();
    };
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [section, isLocal, selected, localScans]);
  const scan = isLocal ? localScans[selected as LocalProvider] : undefined;
  const localBusy = LOCAL_PROVIDERS.some(p => localScans[p]?.status === "loading" || localScans[p]?.status === "downloading");
  const localReady = LOCAL_PROVIDERS.filter(p => localScans[p]?.status === "ready" && localScans[p]!.models.length > 0);
  const localMissing = isLocal && LOCAL_PROVIDERS.every(p => localScans[p]?.status === "error");
  const localDownloading = LOCAL_PROVIDERS.some(p => localScans[p]?.status === "downloading");
  // Bei der Einrichtung startet James erst, wenn ein lokales Modell da ist; sonst schlüge die erste Frage fehl.
  const selectedModelReady = localModelAvailable(draft.models[selected], scan);
  const engine = selected === "local";
  const startBlocked = onboarding && ((isLocal && (localBusy || !selectedModelReady)) || (engine && !engineReady));
  const downloadError = LOCAL_PROVIDERS.map(p => localScans[p]).find(s => s?.status === "download-error");
  const startLabel = working ? "Bitte warten …" : !onboarding ? "Speichern" : engine ? (engineReady ? "James starten" : "Modell fehlt") : !isLocal ? "James starten"
    : localDownloading ? "Modell lädt …" : localBusy ? "Suche Modelle …" : localMissing ? "KI-Programm fehlt" : !selectedModelReady ? "Modell fehlt" : "James starten";
  const usage = useStore(s => s.localUsage);
  const modelDownload = useStore(s => s.modelDownload);
  const chooseSetup = (id: string) => {
    if (id === choiceOf(selected)) return;
    update("provider", id === "api" ? "openai" : id);
  };
  const openDownload = (provider: LocalProvider) => void getBackend().then(b => b.openUrl(LOCAL_DOWNLOADS[provider]))
    .catch(() => setError("Die Seite konnte nicht geöffnet werden. Bitte Internetverbindung und Standardbrowser prüfen."));
  const voiceCanTest = draft.tts_engine === "qwen" ? !!qwen?.installed : local !== null ? !!piperReady : draft.tts_engine === "openai" ? !!connected.openai : draft.tts_engine === "google" ? !!connected.gemini : voices.length > 0;
  return <dialog ref={dialog} className={onboarding ? "settings setup-dialog" : "settings preferences"}
    aria-labelledby="settings-title" onCancel={e => { e.preventDefault(); if (!working && !onboarding) onClose(); }}>
    <div className="settings-heading"><div className="dialog-title">{onboarding && <BrandMark />}
      <h2 id="settings-title">{onboarding ? "Willkommen bei James" : "Einstellungen"}</h2></div>
      {!onboarding && <button type="button" className="icon-btn" disabled={working} onClick={onClose} aria-label="Schließen"><X /></button>}
    </div>
    {onboarding ? <p className="setup-intro">Wie soll James denken? Den Rest richtet James selbst ein.</p> : <nav className="settings-nav" aria-label="Einstellungsbereiche">
      {SECTIONS.map(([id, label]) => <button key={id} type="button" disabled={working} aria-pressed={section === id} onClick={() => setSection(id)}>{label}</button>)}
    </nav>}
    <div key={section} className="settings-scroll"><fieldset className="settings-content" disabled={working}>
    {section === "general" && <>
      {onboarding && <label>Dein Name<input value={draft.user_name ?? ""} onChange={e => update("user_name", e.target.value)} placeholder="Für die Anrede und den iPhone-Namen" /></label>}
      {!onboarding && <div className="settings-grid"><label>Dein Name<input value={draft.user_name ?? ""} onChange={e => update("user_name", e.target.value)} placeholder="Wie soll James dich nennen?" /></label><label>Heimatstadt<input value={draft.city ?? ""} onChange={e => update("city", e.target.value)} placeholder="Für das Wetter" /></label></div>}
      {onboarding && <div className="setup-choices" role="radiogroup" aria-label="Wie soll James denken?">
        {SETUP_CHOICES.map(c => {
          const Icon = c.icon;
          const active = choiceOf(selected) === c.id;
          return <button type="button" key={c.id} role="radio" aria-checked={active} className={active ? "setup-choice active" : "setup-choice"} onClick={() => chooseSetup(c.id)}>
            <Icon aria-hidden="true" /><strong>{c.title}{c.badge && <em>{c.badge}</em>}</strong><span>{c.text}</span></button>;
        })}
      </div>}
      {onboarding && <p className="setup-more">Oder {SETUP_EXTRAS.map((c, i) => <span key={c.id}>{i > 0 && " · "}<button type="button" className="link-btn" aria-pressed={choiceOf(selected) === c.id} onClick={() => chooseSetup(c.id)}>{c.label}</button></span>)}</p>}
      {onboarding && choiceOf(selected) === "api" && <label>Anbieter<select value={selected} onChange={e => update("provider", e.target.value)}>
        {Object.entries(names).map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></label>}
      {!onboarding && <label>KI-Anbieter<select value={selected} onChange={e => update("provider", e.target.value)}><option value="local">Auf diesem PC (eingebaut, ohne Ollama)</option><option value="chatgpt">ChatGPT-Konto</option><option value="openai">OpenAI API</option><option value="anthropic">Anthropic API</option><option value="gemini">Gemini API</option><option value="lmstudio">LM Studio auf diesem PC</option><option value="ollama">Ollama auf diesem PC</option><option value="mock">Demo ohne KI</option></select></label>}
      {selected === "chatgpt" && <div className="setting-card setup-primary"><h4>Mit ChatGPT anmelden <span className="connection">{connected.chatgpt ? "Verbunden" : "Ohne API-Schlüssel"}</span></h4><p>Im Browser bei ChatGPT anmelden und die Nutzung deines Plans erlauben. Nötig ist ein kostenpflichtiges ChatGPT-Abo (laut OpenAI Go, Plus, Pro oder Business). James verbraucht dessen Kontingent, das du auch in ChatGPT nutzt, und kostet pro Frage nichts extra. Geld kostet es nur, wenn du in ChatGPT selbst Credits für Apps freigibst.</p><div className="setting-actions">
        {!connected.chatgpt && <button className="primary" disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.connectChatgpt(); await finishChatgptLogin(); }, "ChatGPT verbunden.")}>{working ? "Warte auf Anmeldung …" : "Mit ChatGPT verbinden"}</button>}
        {connected.chatgpt && <><button disabled={working} onClick={() => void act(finishChatgptLogin, "ChatGPT-Modelle aktualisiert.")}>Verbindung prüfen</button><button disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.disconnectChatgpt(); setModels([]); }, "Abgemeldet.")}>Abmelden</button></>}
      </div>
      {connected.chatgpt && models.length > 0 && <label>ChatGPT-Modell<select value={draft.models.chatgpt ?? ""} onChange={e => update("models", { ...draft.models, chatgpt: e.target.value })}>{models.map(m => <option key={m.slug} value={m.slug}>{m.display_name || m.slug}</option>)}</select></label>}</div>}
      {selected in names && <div className="setting-card"><h4>{names[selected]} verbinden <span className="connection">{connected[selected] ? "Schlüssel gespeichert" : "Schlüssel benötigt"}</span></h4>
        <p>Erstelle auf der Seite des Anbieters einen API-Schlüssel und füge ihn hier ein.</p>
        <label>API-Schlüssel<input type="password" autoComplete="off" value={keys[selected] ?? ""} onChange={e => setKeys({ ...keys, [selected]: e.target.value })} placeholder={connected[selected] ? "Gespeichert – nur zum Ersetzen eingeben" : "Schlüssel hier einfügen"} /></label>
        <div className="setting-actions"><button type="button" disabled={working} onClick={() => void openKeyPage(selected)}>Schlüsselseite öffnen ↗</button><button disabled={working || !(keys[selected] ?? "").trim()} onClick={() => void setKey(selected)}>Prüfen und speichern</button>{connected[selected] && <button disabled={working} onClick={() => void setKey(selected, true)}>Entfernen</button>}</div>
        <details><summary>Modell ändern</summary><label>Modellname<input value={draft.models[selected] ?? ""} onChange={e => update("models", { ...draft.models, [selected]: e.target.value })} /></label></details>
      </div>}
      {engine && <EngineSetup model={draft.models.local ?? ""} onboarding={onboarding} onReady={setEngineReady}
        onModel={file => setDraft((d: any) => ({ ...d, models: { ...d.models, local: file } }))}
        onModels={onModels && (() => void save().then(ok => { if (ok) onModels(); }))} />}
      {isLocal && onboarding && <div className="setting-card local-model setup-local" role="status">
        {localDownloading ? <span className="local-scan">{modelDownload !== null
          ? <><progress className="voice-progress" max={1} value={modelDownload} aria-label={`${DEFAULT_LOCAL_LABEL} wird geladen`} />Lade {DEFAULT_LOCAL_LABEL} · {Math.floor(modelDownload * 100)} %</>
          : <><span className="spinner" aria-hidden="true" />Lade {DEFAULT_LOCAL_LABEL} (rund 3 GB, einmalig) …</>}</span>
          : localBusy ? <span className="local-scan"><span className="spinner" aria-hidden="true" />Suche KI auf diesem PC …</span>
          : selectedModelReady ? <span className="connection">Bereit · {draft.models[selected]}</span>
          : localMissing ? <div className="local-install">
            <p>Dafür braucht es das kostenlose Programm Ollama. Installieren, zurückkommen, fertig.</p>
            <div className="setting-actions">
              <button type="button" className="primary" disabled={working} onClick={() => openDownload("ollama")}>Ollama herunterladen ↗</button>
              <button type="button" className="link-btn" disabled={working} onClick={() => chooseSetup("mock")}>Erst nur ausprobieren</button>
            </div>
          </div>
          : <div className="setting-actions"><span className="local-error">{downloadError?.message || "Kein Modell gefunden."}</span><button type="button" disabled={working} onClick={() => void scanLocal(false, true)}>{downloadError ? "Download erneut versuchen" : "Erneut suchen"}</button></div>}
      </div>}
      {isLocal && !onboarding && <div className="setting-card local-model">
        <h4>Lokale Modelle{localReady.length > 0 && <span className="connection">Verbunden</span>}{!localBusy && localReady.length === 0 && <span className="connection bad">Keine Modelle</span>}</h4>
        <ul className="local-sources">{LOCAL_PROVIDERS.map(p => {
          const s = localScans[p];
          return <li key={p}><strong>{LOCAL_NAMES[p]}</strong>
            {!s || s.status === "loading" ? <span className="local-scan" role="status"><span className="spinner" aria-hidden="true" />Suche Modelle …</span>
              : s.status === "downloading" ? <span className="local-scan" role="status">{modelDownload !== null
                ? <><progress className="voice-progress" max={1} value={modelDownload} aria-label={`${DEFAULT_LOCAL_LABEL} wird geladen`} />Lade {DEFAULT_LOCAL_LABEL} · {Math.floor(modelDownload * 100)} % von rund 3 GB</>
                : <><span className="spinner" aria-hidden="true" />Lade {DEFAULT_LOCAL_LABEL} herunter (rund 3 GB, einmalig) …</>}</span>
            : s.status === "error" || s.status === "download-error" ? <span className="local-error">{s.message}</span>
              : <span className="muted">{s.models.length === 1 ? "1 Modell" : `${s.models.length} Modelle`}{s.running === false ? " installiert · startet beim ersten Chat" : ""}</span>}
          </li>;
        })}</ul>
        {localReady.length > 0 && <label>Modell<select value={`${selected}|${draft.models[selected] ?? ""}`} onChange={e => {
          const [provider, ...rest] = e.target.value.split("|");
          const s = localScans[provider as LocalProvider];
          if (s) chooseLocal(provider as LocalProvider, s.port, s.models, rest.join("|"));
        }}>{localReady.map(p => <optgroup key={p} label={LOCAL_NAMES[p]}>{localScans[p]!.models.map(id => <option key={id} value={`${p}|${id}`}>{id}</option>)}</optgroup>)}</select></label>}
        {localMissing && <div className="local-install">
          <h5>Noch kein KI-Programm bereit</h5>
          <ol>
            <li>Installiere <strong>Ollama</strong> (kostenlos, am einfachsten) oder LM Studio.</li>
            <li>Komm zurück zu James. James sucht dann selbst weiter und lädt {DEFAULT_LOCAL_LABEL} (rund 3 GB, einmalig).</li>
          </ol>
          <div className="setting-actions">
            <button type="button" className="primary" disabled={working} onClick={() => openDownload("ollama")}>Ollama herunterladen ↗</button>
            <button type="button" disabled={working} onClick={() => openDownload("lmstudio")}>LM Studio herunterladen ↗</button>
          </div>
        </div>}
        {usage && <p className="muted usage-line">Heute gerechnet: {formatTokens(usage.today.prompt_tokens + usage.today.completion_tokens)} Tokens · {formatEnergy(totalEnergyWh(usage.today, powerWatts(draft)))} {MEASUREMENT_LABEL[measurement(usage.today)]}.{" "}
          <button type="button" className="link-btn" onClick={() => setSection("usage")}>Verbrauch ansehen</button></p>}
        {!localBusy && <div className="setting-actions">
          {scan?.status === "ready" && !scan.models.includes(DEFAULT_LOCAL_MODEL[selected as LocalProvider]) && <button type="button" className={localReady.length ? "" : "primary"} disabled={working} onClick={() => void scanLocal(true)}>{DEFAULT_LOCAL_LABEL} mit {LOCAL_NAMES[selected as LocalProvider]} herunterladen</button>}
          <button type="button" className={localReady.length ? "link-btn" : localMissing ? "" : "primary"} disabled={working} onClick={() => void scanLocal()}>{localReady.length ? "Liste aktualisieren" : "Erneut suchen"}</button>
          {onModels && <button type="button" disabled={working} onClick={() => void save().then(ok => { if (ok) onModels(); })}>Weitere Modelle (Hugging Face) …</button>}
        </div>}
      </div>}
      {(isLocal || engine) && !onboarding && <div className="setting-card auto-route">
        <h4>Automatik{draft.auto_cloud && <span className="connection">An · {CLOUD_NAMES[draft.auto_cloud] ?? draft.auto_cloud}</span>}</h4>
        <p>Leichte Fragen beantwortet das Modell auf diesem PC. Schwierige wie Programmieren, lange Texte, Analysen oder Übersetzungen gibt James an einen starken Cloud-Anbieter. Im Gespräch steht jeweils, wer geantwortet hat. Autopilot und Money Engine arbeiten dann auch mit der Cloud.</p>
        <label>Schwierige Fragen an<select value={draft.auto_cloud ?? ""} onChange={e => update("auto_cloud", e.target.value)}>
          <option value="">Aus · alles auf diesem PC</option>
          {Object.entries(CLOUD_NAMES).map(([id, name]) => <option key={id} value={id} disabled={!connected[id] && draft.auto_cloud !== id}>{name}{connected[id] ? "" : " · erst verbinden"}</option>)}
        </select></label>
        {draft.auto_cloud && !connected[draft.auto_cloud] && <p className="local-error">{CLOUD_NAMES[draft.auto_cloud] ?? draft.auto_cloud} ist nicht verbunden. Bis dahin antwortet alles lokal.</p>}
        {!Object.keys(CLOUD_NAMES).some(id => connected[id]) && <p className="muted">Noch kein Cloud-Anbieter verbunden: Wähle oben unter KI-Anbieter zum Beispiel ChatGPT-Konto, melde dich an und stell danach wieder Ollama ein.</p>}
      </div>}
      {selected === "mock" && <div className="setting-card"><h4>Demo ohne KI</h4><p>Zum Ausprobieren. Die Demo beantwortet nur einfache, vorbereitete Fragen und braucht kein Konto.</p></div>}
      {onboarding && <label className="check setup-mic"><input type="checkbox" checked={!!draft.mic_enabled} onChange={e => update("mic_enabled", e.target.checked)} /> Mit James sprechen (Mikrofon, „Hey James“)</label>}
      {!onboarding && <details className="settings-group" open={focus === "desktop"}><summary>Fenster und Start</summary>
        <label className="check"><input type="checkbox" checked={!!draft.autostart} onChange={e => update("autostart", e.target.checked)} /> James bei Windows-Anmeldung starten</label>
        <label>Tastenkürzel zum Öffnen<input value={draft.hotkey ?? ""} onChange={e => update("hotkey", e.target.value)} placeholder="Alt+J" /></label>
        <p className="muted">Leer lassen schaltet das Kürzel aus. Beim Schließen bleibt James im Infobereich.</p>
      </details>}
    </>}
    {section === "voice" && <>
      <div className="setting-card"><h4>Vorlesen</h4>
        <label className="check"><input type="checkbox" checked={draft.speak !== false} onChange={e => update("speak", e.target.checked)} /> Antworten automatisch vorlesen</label>
        <label>Stimme<select value={choice} disabled={download !== null} onChange={e => chooseVoice(e.target.value)}>
          {VOICE_CHOICES.filter(v => MAIN_VOICES.has(v.id)).map(v => <option key={v.id} value={v.id}>{v.label}</option>)}
          <optgroup label="Weitere Stimmen">{VOICE_CHOICES.filter(v => !MAIN_VOICES.has(v.id)).map(v => <option key={v.id} value={v.id}>{v.label}</option>)}</optgroup>
        </select></label>
        {local !== null && <p>{localVoiceLabel(local)} spricht offline auf diesem PC; deine Texte verlassen den Rechner nicht. Das Modell wird einmalig von Hugging Face geladen{draft.tts_engine === "james" ? " (rund 400 MB)" : ""}.</p>}
        {draft.tts_engine === "james" && <p className="muted">Eigene Stimme von James mit deutscher Aussprache, gebaut auf Supertonic 3 von Supertone (Lizenz <a href="https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE" onClick={e => { e.preventDefault(); const url = e.currentTarget.href; void getBackend().then(b => b.openUrl(url)).catch(() => {}); }}>OpenRAIL-M</a>). Die Stimme ist computergeneriert; die Lizenz verbietet zum Beispiel Täuschung, das Nachahmen echter Personen und Belästigung.</p>}
        {local !== null && <div className="setting-actions">
          {download !== null ? <><span className="muted">Lädt … {Math.round(download * 100)} %</span><progress className="voice-progress" max={1} value={download} /></>
            : piperReady === false ? <button type="button" onClick={() => void downloadVoice()}>Stimme jetzt laden</button>
            : piperReady ? <><span className="connection">Bereit</span><button type="button" disabled={working} onClick={() => void localVoiceRemove(local).then(() => setPiperReady(false)).catch(e => setError(String(e)))}>Stimme löschen</button></>
            : <span className="muted">Wird geprüft …</span>}
        </div>}
        {draft.tts_engine === "qwen" && <>
          <p>Qwen3-TTS spricht auf diesem PC mit deiner Grafikkarte; deine Texte verlassen den Rechner nicht. Klingt sehr natürlich, braucht aber pro Satz mehrere Sekunden. Für sofortige Antworten ist Martin besser. Die Einrichtung lädt einmalig rund 8 GB (Python, PyTorch und Modell).</p>
          <div className="setting-actions">
            {qwen === null ? <span className="muted">Wird geprüft …</span>
              : qwenBusy ? <><span className="spinner" aria-hidden="true" /><span className="muted">{qwenBusy}</span></>
              : !qwen.installed ? <button type="button" className="primary" disabled={working} onClick={() => void qwenAction("Richte ein … das dauert einige Minuten", b => b.voiceServerInstall().then(() => b.voiceServerStart()))}>Qwen-Stimme einrichten</button>
              : qwen.ready ? <span className="connection">Bereit{qwen.device ? ` · ${qwen.device}` : ""}</span>
              : <button type="button" disabled={working} onClick={() => void qwenAction("Lädt das Modell …", b => b.voiceServerStart())}>Stimme starten</button>}
          </div>
          {qwen?.error && <p className="local-error">{qwen.error}</p>}
        </>}
        {draft.tts_engine === "openai" && <p>Die Antworttexte gehen zur Vertonung an OpenAI. Das kostet pro vorgelesener Antwort Geld über deinen API-Schlüssel. Ohne Schlüssel lässt sich diese Stimme nicht speichern.</p>}
        {draft.tts_engine === "google" && <>
          <p>Die Antworttexte gehen zur Vertonung an Google (Gemini). Dafür genügt ein Gemini-API-Schlüssel; ohne ihn lässt sich diese Stimme nicht speichern. Ob das Geld kostet, hängt von deinem Google-Projekt ab (kostenloses Kontingent oder Abrechnung).</p>
          {!connected.gemini ? <><label>Gemini API-Schlüssel<input type="password" autoComplete="off" value={keys.gemini ?? ""} onChange={e => setKeys({ ...keys, gemini: e.target.value })} placeholder="AIza…" /></label>
            <div className="setting-actions"><button type="button" disabled={working} onClick={() => void openKeyPage("gemini")}>Schlüsselseite öffnen ↗</button><button disabled={working || !(keys.gemini ?? "").trim()} onClick={() => void setKey("gemini")}>Prüfen und speichern</button></div></>
            : <p className="settings-notice">Gemini-Schlüssel gespeichert.</p>}
        </>}
        <label>Sprechtempo · {(draft.speech_rate ?? 1).toLocaleString("de-AT")}×<input type="range" min="0.75" max="1.5" step="0.05" value={draft.speech_rate ?? 1} onChange={e => update("speech_rate", Number(e.target.value))} /></label>
        <div className="setting-actions"><button disabled={working || !voiceCanTest} onClick={() => void testVoice()}><AudioLines /> Stimme testen</button>
          <button onClick={stopTest}>Stopp</button></div>
        {(draft.tts_engine === "system" || draft.tts_engine === "openai" || draft.tts_engine === "google") && <details><summary>Weitere Stimmoptionen</summary>
          {draft.tts_engine === "openai" && <label>OpenAI-Stimme<select value={draft.openai_voice ?? ""} onChange={e => update("openai_voice", e.target.value)}>
            <option value="">Standard</option>
            {["marin", "cedar", "coral", "nova", "sage", "shimmer", "alloy", "ash", "ballad", "echo", "fable", "onyx", "verse"].map(v => <option key={v} value={v}>{v[0].toUpperCase() + v.slice(1)}</option>)}
          </select></label>}
          {draft.tts_engine === "google" && <label>Google-Stimme<select value={draft.google_voice ?? ""} onChange={e => update("google_voice", e.target.value)}>
            <option value="">Standard (passend zu Frau/Mann)</option>
            {GOOGLE_VOICES.map(v => <option key={v} value={v}>{v}</option>)}
          </select></label>}
          <label>Windows-Stimme<select value={draft.system_voice ?? ""} onChange={e => update("system_voice", e.target.value)}>
            <option value="">Automatisch (beste deutsche Stimme)</option>
            {voices.map(v => <option key={v.voiceURI} value={v.voiceURI}>{/natural|neural|online/i.test(v.name) ? "★ " : ""}{v.name} · {v.lang}{voiceGender(v.name) === "female" ? " · Frau" : voiceGender(v.name) === "male" ? " · Mann" : ""}</option>)}
          </select></label>
        </details>}
      </div>
      <div className="setting-card"><h4>Spracheingabe</h4>
        <label className="check"><input type="checkbox" checked={!!draft.mic_enabled} onChange={e => update("mic_enabled", e.target.checked)} /> Mikrofon verwenden</label>
        {draft.mic_enabled && <>
          <label>Erkennung<select value={sttEngine} onChange={e => update("transcription_model", e.target.value)}>
            <option value="local">Auf diesem PC · kostenlos (Standard)</option>
            <option value="gpt-transcribe">OpenAI GPT Transcribe · kostenpflichtig</option>
            <option value="whisper-1">OpenAI Whisper API · kostenpflichtig</option></select></label>
          {sttEngine === "local" ? <>
            <p>Deine Aufnahme bleibt auf diesem PC. Das Erkennungsmodell wird einmalig von Hugging Face geladen.</p>
            <div className="setting-actions">{sttDownload === "done" ? <span className="connection">Bereit</span>
              : sttDownload !== null ? <><span className="muted">Lädt … {Math.round(sttDownload * 100)} %</span><progress className="voice-progress" max={1} value={sttDownload} /></>
              : <button type="button" disabled={working} onClick={() => void loadStt()}>Erkennung jetzt laden</button>}</div>
          </> : <>
            <p>Deine Aufnahme wird von OpenAI in Text umgewandelt. Dafür brauchst du einen OpenAI-API-Schlüssel mit Guthaben; ein ChatGPT-Login genügt nicht.</p>
            {!connected.openai ? <><label>OpenAI API-Schlüssel<input type="password" autoComplete="off" value={keys.openai ?? ""} onChange={e => setKeys({ ...keys, openai: e.target.value })} placeholder="sk-…" /></label>
              <div className="setting-actions"><button type="button" disabled={working} onClick={() => void openKeyPage("openai")}>Schlüsselseite öffnen ↗</button><button disabled={working || !(keys.openai ?? "").trim()} onClick={() => void setKey("openai")}>Prüfen und speichern</button></div></>
              : <p className="settings-notice">OpenAI-Schlüssel gespeichert.</p>}
          </>}
          <label>Sprechpause bis zum Senden<select value={draft.speech_pause_ms ?? 1300} onChange={e => update("speech_pause_ms", Number(e.target.value))}>
            <option value={800}>Kurz · 0,8 Sekunden</option><option value={1300}>Normal · 1,3 Sekunden</option><option value={2000}>Lang · 2 Sekunden</option></select></label>
          <label className="check"><input type="checkbox" checked={!!draft.wake_word} onChange={e => update("wake_word", e.target.checked)} /> „Hey James“ – freihändig zuhören</label>
          <p>{sttEngine === "local"
            ? "Wenn „Hey James“ oder Doppelklatschen aktiviert ist, hört James automatisch zu – auch bei minimiertem oder geschlossenem Fenster, solange James läuft. Die Aufnahmen bleiben auf diesem PC."
            : "Starten unter „Sprachoptionen“. Hörbare Aufnahmen gehen dann zur Erkennung an OpenAI."}</p>
          <details><summary>Weitere Freihand-Optionen</summary>
            <label className="check"><input type="checkbox" checked={!!draft.clap_activation} onChange={e => update("clap_activation", e.target.checked)} /> {sttEngine === "local" ? "Doppelklatschen aktivieren" : "Doppelklatschen anbieten"}</label>
            <p>James erkennt die Klatscher auf diesem PC. {sttEngine !== "local" && "Die anschließende Sprachaufnahme geht an OpenAI. "}Beide Modi findest du im Hauptfenster unter „Sprachoptionen“.</p>
            {connected.openai && <div className="setting-actions"><button disabled={working} onClick={() => void setKey("openai", true)}>OpenAI-Schlüssel entfernen</button></div>}
          </details>
        </>}
      </div>
    </>}
    {section === "account" && <Account />}
    {section === "advanced" && <>
    <details className="settings-group" open={focus === "privacy"}><summary>Datenschutz und Gedächtnis</summary>
      <p>Was James darf. Gesperrte Bereiche blockiert der Rust-Kern.</p>
      <div className="security-controls">{permissionGroups.map(group => <label className="permission-row" key={group.key}><input type="checkbox" checked={draft.tool_permissions[group.key]} onChange={e => update("tool_permissions", { ...draft.tool_permissions, [group.key]: e.target.checked })} /><span><strong>{group.label}</strong><small>{group.description}</small></span></label>)}</div>
      <label className="check"><input type="checkbox" checked={draft.save_history !== false} onChange={e => update("save_history", e.target.checked)} /> Gespräche und Aufträge lokal speichern</label>
      <label className="check"><input type="checkbox" checked={draft.self_learning !== false} onChange={e => update("self_learning", e.target.checked)} /> Selbst dazulernen: Nach Aufgaben merkt sich James Fakten und gelungene Abläufe (Fähigkeiten). Ansehen mit „Was hast du gelernt?“</label>
      <div className="setting-card"><h4>Gedächtnis <span className="connection">{memory ? `${memory.length} ${memory.length === 1 ? "Eintrag" : "Einträge"}` : "…"}</span></h4><p>Das weiß James dauerhaft über dich. Sag „Merk dir, dass …“, um etwas hinzuzufügen.</p>{memory && memory.length > 0 && <ul className="memory-list">{memory.map(m => <li key={m.id}><span>{m.fact}</span><button type="button" onClick={() => void forget(m.id)} aria-label={`Eintrag löschen: ${m.fact}`}>Löschen</button></li>)}</ul>}{memory && memory.length === 0 && <p>Noch nichts gemerkt.</p>}</div>
      <TelemetrySettings />
      <details className="setting-card"><summary>Was wird wo gespeichert?</summary><p>API-Schlüssel und Anmeldungen werden mit Windows-DPAPI verschlüsselt. Notizen, Aufgaben, Einnahmen, Gedächtnis und Verlauf liegen unverschlüsselt in der SQLite-Datei deines Benutzerprofils. Das Gespräch geht für jede Antwort an den gewählten KI-Anbieter.</p><p>Mit einem Konto (Reiter „Konto“) gehen Gespräche, Gedächtnis, Notizen, Aufgaben, Fähigkeiten und Profil zusätzlich in dein Supabase-Projekt. Jede Person sieht dort nur ihre eigenen Daten. Einnahmen, Schlüssel und Freigaben bleiben auf diesem PC.</p><p>Ändern sich Werkzeugfreigaben oder KI-Anbieter, beginnt ein neues Gespräch. Bereits übermittelte Daten bleiben beim Anbieter.</p><p>Bestätige keine Aktion, die nur eine Webseite, E-Mail oder ein Werkzeugergebnis verlangt.</p></details>
    </details>
    <details className="settings-group" open={focus === "connections"}><summary>Verbindungen zu anderen Apps</summary><Connections connected={connected} act={act} working={working} /></details>
    <details className="settings-group" open={focus === "usage"}><summary>Verbrauch und Kosten</summary><UsageDetails draft={draft} update={update} /></details>
    </>}
    </fieldset></div>
    {error && <p className="settings-error" role="alert">{error}</p>}{notice && <p className="settings-notice" role="status">{notice}</p>}
    <div className="settings-footer"><span className="muted">{onboarding && choiceOf(selected) !== "api" ? "" : "Schlüssel und Anmeldungen bleiben geschützt auf diesem Windows-Konto."}</span><div className="setting-actions"><button className="primary" disabled={working || startBlocked} onClick={() => void save()}>{startLabel}</button></div></div>
  </dialog>;
}
