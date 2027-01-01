import { lazy, memo, Suspense, useCallback, useEffect, useRef, useState, type MouseEvent } from "react";
import { canListen } from "./localStt";
import { conversationText, greeting, linkWarning, movePromptHistory, sentTexts } from "./chatLogic";
import { getBackend, isDesktop } from "./backend";
import { isSpeaking, outputLevel } from "./voiceOutput";
import { Confirmation } from "./Confirmation";
import { miniArgument } from "./miniLogic";
import { LiveVoice } from "./LiveVoice";
import { EnduranceLive } from "./Endurance";
import { WAKE_NAMES, wakeNameOf } from "./voiceLogic";
import { AssistantName } from "./AssistantName";
import { DEFAULT_ENDURANCE, enduranceArgument, type EnduranceLimits } from "./enduranceLogic";
import { VoiceControl } from "./VoiceControl";
import type { SettingsSection } from "./Settings";
import { History } from "./History";
import { Orb } from "./orb/Orb";
import { ReminderAlerts } from "./panels/Reminders";
import { readAnswer, runAppCommand, setAutoMode, stopReading, useStore, warmLocalModel } from "./store";
import { permissionsFrom } from "./security";
import type { ChatMessage } from "./types";
import { displayState } from "./voiceLogic";
import { Navigation, openMoneyEngine } from "./Navigation";
import { openLearnHub } from "./panels/learnActions";
import { FILE_CARDS_PROMPT } from "./learnLogic";
import { track } from "./telemetry";
import { TelemetryConsent } from "./TelemetryConsent";

import { ScanEye, AudioLines, Check, Copy, Cpu, Ellipsis, Zap, GraduationCap, ImagePlus, Keyboard, ListChecks, Mic, Minus, Paperclip, QrCode, SendHorizontal, SlidersHorizontal, Square, SquareSlash, Timer, TrendingUp, Volume2, VolumeX, WalletCards, X } from "lucide-react";
import { AttachmentTray, MessageAttachments, RouteNote, fileBase64, useAttachments } from "./Attachments";
import { ACCEPTED_ATTR, attachmentTotalProblem } from "./attachmentLogic";
import { commandQuery, findComposerCommand, matchingComposerCommands, qrArgument, type ComposerCommand } from "./composerCommands";
import { STANDARD_MODEL, jamesLabel, modelTitle } from "./modelsLogic";
import { Button } from "@/components/ui/button";

const Mini = lazy(() => import("./Mini"));
const LinkCode = lazy(() => import("./LinkCode"));
const PanelHost = lazy(() => import("./panels/PanelHost").then(module => ({ default: module.PanelHost })));
import { Cinema } from "./Cinema";
const AnswerText = lazy(() => import("./AnswerText"));
const Jobs = lazy(() => import("./Jobs").then(module => ({ default: module.Jobs })));
const Settings = lazy(() => import("./Settings").then(module => ({ default: module.Settings })));
const Models = lazy(() => import("./Models").then(module => ({ default: module.Models })));
const Memory = lazy(() => import("./Memory").then(module => ({ default: module.Memory })));

const STATE_LABEL: Record<string, string> = {
  idle: "Bereit",
  listening: "Mikrofon wird geöffnet",
  hearing: "Ich höre dich",
  waiting: "Wartet auf deinen Ruf",
  transcribing: "Verstehe …",
  thinking: "Denkt nach",
  speaking: "Spricht",
};

const STATUS_ICON: Record<string, string> = { running: "◌", done: "✓", error: "!", denied: "✕" };

/** What orb and status line show: the turn, the microphone or the voice. */
function useDisplayState(): string {
  const state = useStore((s) => s.state);
  const voice = useStore((s) => s.voice);
  const speaking = useStore((s) => s.speaking);
  const waiting = useStore((s) => s.waitingForName);
  return displayState(state, voice, speaking, waiting);
}

const VOICE_ACTION = {
  wait: "Bitte warten …", cancel: "Antwort stoppen", silence: "Vorlesen stoppen",
  setup: "Mikrofon einrichten", start: "Sprechen", finish: "Aufnahme abschließen",
  opening: "Mikrofon wird geöffnet …", transcribing: "Sprache wird erkannt …",
  endWake: "Zuhören beenden", endClap: "Klatschmodus beenden",
};

function voiceAction(store: ReturnType<typeof useStore.getState>): keyof typeof VOICE_ACTION {
  if (store.state === "thinking") return "cancel";
  if (store.speaking) return "silence";
  if (!store.ready || store.submitting) return "wait";
  // „Hey James“ hört im Hintergrund weiter; die Taste startet trotzdem sofort eine Aufnahme.
  if (store.captureMode === "clap") return "endClap";
  if (store.voice === "opening" || store.voice === "transcribing") return store.voice;
  if (store.captureMode === "once") return "finish";
  return canListen(store.settings, store.secrets) ? "start" : "setup";
}

function activateVoice(onSetup: () => void) {
  warmLocalModel();
  const store = useStore.getState();
  switch (voiceAction(store)) {
    case "cancel": void store.cancel(); break;
    case "silence": stopReading(); break;
    case "setup": onSetup(); break;
    case "start": case "finish": case "endWake": case "endClap": store.toggleMic(); break;
  }
}

// Den aktuellen Pegel erst beim Zeichnen lesen, auch wenn das Fenster länger verdeckt ist.
const microphoneLevel = () => useStore.getState().micLevel;
function LiveOrb({ size, onActivate, live, paused = false }: { size: number; onActivate: () => void; live: boolean; paused?: boolean }) {
  const state = useDisplayState();
  const action = useStore(voiceAction);
  const available = !live && !paused && !["wait", "opening", "transcribing"].includes(action);
  // Beim Vorlesen folgt die Kugel der Lautstärke der Stimme, sonst dem Mikrofon.
  const orbState = action === "opening" || action === "wait" ? "loading" : state;
  return <Orb state={live ? "live" : orbState} level={0} levelSource={!live && state === "speaking" ? outputLevel : microphoneLevel} size={size} paused={paused}
    label={live ? "James Live" : VOICE_ACTION[action]} onClick={available ? onActivate : undefined} />;
}

/** Merkt sich im Fenster, dass James schon benutzt wurde (blendet Vorschläge aus). */
const USED_KEY = "james-used";
function hasUsedJames(): boolean {
  try { return localStorage.getItem(USED_KEY) === "1"; }
  catch { return false; }
}

const suggestions = [
  { label: "Wie wird das Wetter?", permission: "web" },
  { label: "Erinnere mich in 10 Minuten an den Tee", permission: "notes" },
  { label: "Was kannst du alles?", permission: "" },
];

function Welcome({ onActivate, live, paused, firstTime }: {
  onActivate: () => void; live: boolean; paused: boolean; firstTime: boolean;
}) {
  const settings = useStore(s => s.settings);
  const blocked = useStore(s => !s.ready || s.submitting || s.state === "thinking" || s.captureMode !== "off");
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = setInterval(() => setNow(new Date()), 60_000);
    return () => clearInterval(timer);
  }, []);
  const available = suggestions.filter(item => !item.permission || settings.tool_permissions?.[item.permission] !== false);
  const send = (prompt: string) => void useStore.getState().send(prompt).catch(() => {});
  return <div className="welcome">
    <div className="welcome-orb"><LiveOrb size={248} live={live} paused={paused} onActivate={onActivate} /></div>
    <h1 id="welcome-title">{live ? "James Live" : greeting(now.getHours(), settings.user_name)}</h1>
    {!live && firstTime && <p className="hero-hint">Tipp auf die Kugel und sprich – oder schreib unten.</p>}
    {!live && firstTime && <div className="suggestions" aria-label="Vorschläge">
      {available.map(({ label }) => <button type="button" key={label} disabled={blocked} onClick={() => send(label)}>{label}</button>)}
    </div>}
  </div>;
}

const COPY_FAILED = "Kopieren ist in diesem Fenster nicht möglich.";

// Links never navigate the app window; they open in the system browser.
// A click on the button of a code block copies that block.
function openLink(e: MouseEvent<HTMLElement>) {
  const copy = (e.target as HTMLElement).closest<HTMLButtonElement>(".code-copy");
  if (copy) {
    const code = copy.parentElement?.querySelector("code")?.textContent ?? "";
    if (!navigator.clipboard) { useStore.setState({ error: COPY_FAILED }); return; }
    void navigator.clipboard.writeText(code).then(() => {
      copy.textContent = "Kopiert ✓";
      setTimeout(() => { copy.textContent = "Kopieren"; }, 1500);
    }).catch(() => useStore.setState({ error: COPY_FAILED }));
    return;
  }
  const link = (e.target as HTMLElement).closest("a");
  if (!link) return;
  e.preventDefault();
  const href = link.getAttribute("href");
  if (!href) return;
  const warning = linkWarning(href);
  if (warning && !window.confirm(warning)) return;
  void getBackend().then((b) => b.openUrl(href)).catch((error) => useStore.setState({ error: String(error) }));
}

const Answer = memo(function Answer({ message, last, live }: { message: ChatMessage; last: boolean; live: boolean }) {
  const busy = useStore((s) => !s.ready || s.submitting || s.state === "thinking");
  const recording = useStore(s => s.captureMode !== "off");
  // Stellt die letzte eigene Frage noch einmal.
  const again = () => {
    const store = useStore.getState();
    const question = sentTexts(store.messages)[0];
    if (question) void store.send(question).catch(() => {});
  };
  const [copied, setCopied] = useState(false);
  const copy = () => {
    const clipboard = navigator.clipboard;
    if (!clipboard) { useStore.setState({ error: COPY_FAILED }); return; }
    void clipboard.writeText(message.text).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    }).catch(() => useStore.setState({ error: COPY_FAILED }));
  };
  return (
    <div className="answer">
      <span className="speaker-name"><AudioLines aria-hidden="true" /><AssistantName /></span>
      {message.text && <Suspense fallback={<div className="jarvis" style={{ whiteSpace: "pre-wrap" }}>{message.text}</div>}>
        <AnswerText text={message.text} onInteract={openLink} />
        <Cinema message={message} last={last} />
      </Suspense>}
      {message.text && (
        <div className="answer-tools">
          <button type="button" className="copy-btn" onClick={copy} aria-label="Antwort kopieren">{copied ? <Check /> : <Copy />}{copied ? "Kopiert" : "Kopieren"}</button>
          <button type="button" className="copy-btn" disabled={busy || live || recording} onClick={() => { stopReading(); readAnswer(message.text, 140); }}><Volume2 />Vorlesen</button>
          {last && !busy && !live && !recording && <button type="button" className="copy-btn" onClick={again} title="Letzte Frage noch einmal stellen">Nochmal fragen</button>}
        </div>
      )}
    </div>
  );
});

function Caption({ live }: { live: boolean }) {
  const messages = useStore((s) => s.messages);
  // Waiting for the first words of an answer.
  const waiting = useStore((s) => s.state === "thinking" && s.messages[s.messages.length - 1]?.role !== "assistant");
  const box = useRef<HTMLDivElement>(null);
  // Follows the newest line while an answer grows, unless the user scrolled up to read.
  const pinned = useRef(true);
  const [away, setAway] = useState(false);
  const lastId = messages[messages.length - 1]?.id;
  const ownQuestion = messages[messages.length - 1]?.role === "user";
  const toEnd = () => {
    const el = box.current;
    if (!el) return;
    pinned.current = true;
    setAway(false);
    el.scrollTop = el.scrollHeight;
  };
  const onScroll = () => {
    const el = box.current;
    if (!el) return;
    pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
    setAway(!pinned.current);
  };
  // An own question always brings the view back to the end.
  useEffect(() => { if (ownQuestion) toEnd(); }, [lastId, ownQuestion]);
  useEffect(() => { if (pinned.current) toEnd(); }, [messages, waiting]);
  return (
    <div className="caption" ref={box} role="log" aria-label="Gespräch" onScroll={onScroll}>
      {messages.map((m, i) => m.role === "user"
        ? m.attachments?.length
          ? <div key={m.id} className="you">{m.text}<MessageAttachments items={m.attachments} /></div>
          : <p key={m.id} className="you">{m.text}</p>
        : <Answer key={m.id} message={m} live={live} last={i === messages.length - 1} />)}
      {waiting && <div className="typing" aria-hidden="true"><i /><i /><i /></div>}
      {away && <button type="button" className="to-end" onClick={toEnd} aria-label="Zum Ende des Gesprächs">↓ Neueste</button>}
    </div>
  );
}

function Feed() {
  const activities = useStore((s) => s.activities);
  if (activities.length === 0) return null;
  const latest = activities[0];
  return (
    <details className="activity-log">
      <summary>
        <span>Aktivität ({activities.length})</span>
        <span className={`feed-${latest.status} activity-latest`}><span className="feed-icon" aria-hidden="true">{STATUS_ICON[latest.status]}</span> {latest.label}</span>
      </summary>
      <ul className="feed" aria-label="Aktivitäten, neueste zuerst">
        {activities.map((a) => (
          <li key={a.id} className={`feed-${a.status}`} title={a.detail ?? a.label}>
            <span className="feed-icon">{STATUS_ICON[a.status] ?? "·"}</span>
            <span className="feed-label">{a.label}</span>
            {a.detail && <span className="feed-detail">{a.detail}</span>}
          </li>
        ))}
      </ul>
    </details>
  );
}

function ErrorToast({ onSettings }: { onSettings: () => void }) {
  const error = useStore((s) => s.error);
  const ready = useStore((s) => s.ready);
  const init = useStore((s) => s.init);
  const dismiss = useStore((s) => s.dismissError);
  if (!error) return null;
  return (
    <div className="toast" role="alert">
      <span>{error}</span>
      {!ready && <button onClick={() => void init()}>Erneut versuchen</button>}
      {ready && /Einstellungen → Allgemein/.test(error) && <button onClick={() => { dismiss(); onSettings(); }}>Einstellungen öffnen</button>}
      <button className="icon-btn" onClick={dismiss} aria-label="Fehlermeldung schließen" title="Schließen">×</button>
    </div>
  );
}

function ImageText({ disabled }: { disabled: boolean }) {
  const input = useRef<HTMLInputElement>(null);
  const choose = useRef<HTMLButtonElement>(null);
  const preview = useRef<HTMLHeadingElement>(null);
  const [words, setWords] = useState("");
  const [reading, setReading] = useState(false);
  const [notice, setNotice] = useState("");

  useEffect(() => { if (words) preview.current?.focus(); }, [words]);

  const read = async (file: File) => {
    setReading(true);
    setNotice("");
    try {
      if (file.size > 8 * 1024 * 1024) throw new Error("Bitte ein Bild bis 8 MiB auswählen.");
      const text = (await (await getBackend()).screenshotText(await fileBase64(file))).trim();
      if (!text) throw new Error("Im Bild wurde kein Text erkannt.");
      if (text.length > 8000) throw new Error("Der Bildtext ist zu lang. Bitte einen kleineren Bildausschnitt wählen.");
      setWords(text);
    } catch (error) { setNotice(error instanceof Error ? error.message : String(error)); }
    finally { setReading(false); }
  };
  const discard = () => {
    setNotice("");
    setWords("");
    requestAnimationFrame(() => choose.current?.focus());
  };
  const send = async () => {
    try { await useStore.getState().send(words); discard(); }
    catch (error) { setNotice(String(error)); }
  };

  return <div className="image-text">
    <input hidden ref={input} type="file" accept="image/png,image/jpeg" onChange={e => {
      const file = e.target.files?.[0];
      e.target.value = "";
      if (file) void read(file);
    }} />
    <button type="button" className="chip" ref={choose} disabled={disabled || reading || !!words} onClick={() => input.current?.click()}>
      <ImagePlus />Bildtext erkennen
    </button>
    {reading && <small role="status">Bildtext wird lokal erkannt …</small>}
    {notice && <small role="alert">{notice}</small>}
    {words && <section className="image-preview" aria-labelledby="image-preview-heading">
      <h2 id="image-preview-heading" tabIndex={-1} ref={preview}>Erkannter Bildtext</h2>
      <p tabIndex={0}>{words}</p>
      <div className="image-actions">
        <button type="button" className="primary" disabled={disabled} onClick={() => void send()}>Bildtext an James senden</button>
        <button type="button" onClick={discard}>Verwerfen</button>
      </div>
    </section>}
  </div>;
}

/** Eine Leiste für alles: Mikro links, Textfeld in der Mitte, Senden und „Mehr“ rechts. */
const CLOUD_LABEL: Record<string, string> = { chatgpt: "ChatGPT", openai: "OpenAI", anthropic: "Claude", gemini: "Gemini" };

/** Zeigt, womit James gerade denkt; ein Klick öffnet die Modelle. */
function ModelChip({ disabled, onOpen }: { disabled: boolean; onOpen: () => void }) {
  const provider = useStore(s => s.settings.provider);
  const model = useStore(s => s.settings.models?.[s.settings.provider] ?? "");
  if (!provider) return null;
  const local = provider === "local" || provider === "ollama" || provider === "lmstudio";
  const name = provider === "mock" ? "Demo ohne KI" : provider === "local" ? jamesLabel(model || STANDARD_MODEL)
    : local ? modelTitle(model) || "Lokales Modell" : CLOUD_LABEL[provider] ?? provider;
  return <button type="button" className={`model-chip${local ? " local" : ""}`} disabled={disabled} onClick={onOpen}
    title={local ? `${model} läuft auf diesem PC. Klicken, um das Modell zu wechseln.` : "Modell wechseln"} aria-label={`Modell: ${name}. Modelle öffnen`}>
    <Cpu aria-hidden="true" /><span>{name}</span>{local && <em>lokal</em>}
  </button>;
}

/** Selbstständig-Modus auf einen Blick: an = James fragt nur noch bei folgenreichen Aktionen. */
function AutoChip({ disabled }: { disabled: boolean }) {
  const on = useStore(s => permissionsFrom(s.settings.tool_permissions).auto);
  const [saving, setSaving] = useState(false);
  const toggle = async () => {
    setSaving(true);
    try { await setAutoMode(!on); } finally { setSaving(false); }
  };
  return <button type="button" className={`auto-chip${on ? " on" : ""}`} aria-pressed={on} disabled={disabled || saving} onClick={() => void toggle()}
    title={on
      ? "Selbstständig: James handelt ohne Rückfrage. Löschen, Überschreiben, Senden, Termine, Herunterfahren, PowerShell und verbundene Apps fragen weiter. Klicken zum Ausschalten."
      : "James fragt vor jeder Aktion. Klicken, damit er Harmloses selbstständig erledigt."}>
    <Zap aria-hidden="true" /><span>{on ? "Selbstständig" : "Fragt nach"}</span>
  </button>;
}

function VoiceDock({ live, onLive, suspended, onSetup, onJobs, onMini, onQr }: {
  live: boolean; onLive: (active: boolean) => void; suspended: boolean;
  onSetup: () => void; onJobs: () => void; onMini: (task: string) => void; onQr: (link: string) => void;
}) {
  const [text, setText] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const [budget, setBudget] = useState<EnduranceLimits | null>(null);
  const assistant = useStore(s => WAKE_NAMES[wakeNameOf(s.settings.wake_name)]);
  const progress = useStore(s => s.endurance);
  const enduranceText = enduranceArgument(text);
  const limits = budget ?? (enduranceText ? DEFAULT_ENDURANCE : null);
  const commandList = useRef<HTMLUListElement>(null);
  const historyCursor = useRef({ position: -1, draft: "" });
  const draftRevision = useRef(0);
  const composing = useRef(false);
  const [menu, setMenu] = useState(false);
  const [commandMenu, setCommandMenu] = useState<"auto" | "open" | "dismissed">("auto");
  const [selectedCommand, setSelectedCommand] = useState(-1);
  const menuButton = useRef<HTMLButtonElement>(null);
  // „Tippen“ beendet James Live; sobald das Textfeld wieder da ist, bekommt es den Fokus.
  const typeAfterLive = useRef(false);
  // Kein Textfeld im Ruhezustand: James ist ein Sprachassistent. „Tippen“ blendet es bei Bedarf ein.
  const [typing, setTyping] = useState(false);
  const micOn = useStore(s => !!s.settings.mic_enabled);
  const startTyping = () => { setTyping(true); requestAnimationFrame(() => field.current?.focus()); };
  useEffect(() => {
    if (live || !typeAfterLive.current) return;
    typeAfterLive.current = false;
    startTyping();
  }, [live]);
  const optionsOpen = menu || live;
  const action = useStore(voiceAction);
  const ready = useStore(s => s.ready && !!s.settings.setup_done);
  const busy = useStore(s => !s.ready || s.submitting || s.state === "thinking");
  const mode = useStore(s => s.captureMode);
  const download = useStore(s => s.voiceDownload);
  const capturing = useStore(s => s.captureMode === "once" || (s.captureMode === "clap" && s.voice !== "idle"));
  const dualWake = useStore(s => !!s.settings.clap_activation && !!s.settings.clap_with_wake && s.settings.transcription_model === "local");
  const canGoLive = useStore(s => !!s.settings.mic_enabled && !!s.secrets.openai);
  const confirming = useStore(s => s.confirms.length > 0);
  const version = useStore(s => s.conversationVersion);
  const attach = useAttachments();
  const picker = useRef<HTMLInputElement>(null);
  // „Lernkarten aus Dateien“ im Lernbereich: nach der Dateiauswahl steht der Auftrag schon im Textfeld.
  const learnFiles = useRef(false);
  // Entwurf und Anhänge gehören zum geöffneten Gespräch.
  useEffect(() => {
    draftRevision.current += 1;
    historyCursor.current = { position: -1, draft: "" };
    setText("");
    setBudget(null);
    setCommandMenu("auto");
    setSelectedCommand(-1);
    attach.clear();
  }, [version, attach.clear]);
  const stop = ["cancel", "silence", "finish", "endWake", "endClap"].includes(action);
  const waiting = ["wait", "opening", "transcribing"].includes(action);
  const recording = action === "finish";
  // Strg+K springt ins Textfeld; Dateien aus dem Hauptfenster landen im Anhangsfeld.
  useEffect(() => {
    const focus = () => startTyping();
    const attachFiles = (event: Event) => {
      const files = (event as CustomEvent<File[]>).detail;
      if (Array.isArray(files) && files.length > 0) attach.add(files);
    };
    const pickForCards = () => { learnFiles.current = true; picker.current?.click(); };
    window.addEventListener("james:type", focus);
    window.addEventListener("james:attach-files", attachFiles);
    window.addEventListener("james:learn-files", pickForCards);
    return () => {
      window.removeEventListener("james:type", focus);
      window.removeEventListener("james:attach-files", attachFiles);
      window.removeEventListener("james:learn-files", pickForCards);
    };
  }, [attach.add]);
  // Höhe folgt dem Text, höchstens sechs Zeilen.
  useEffect(() => {
    const el = field.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 150)}px`;
  }, [text]);
  useEffect(() => {
    if (selectedCommand >= 0) commandList.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
  }, [selectedCommand]);
  const miniTask = miniArgument(enduranceText ?? text);
  const qrLink = qrArgument(enduranceText ?? text);
  const query = commandQuery(text);
  const commands = ready && !live && !suspended && !confirming &&
    (commandMenu === "open" || (commandMenu === "auto" && query !== null))
    ? matchingComposerCommands(query ?? "", isDesktop) : [];
  const exactCommand = findComposerCommand(text);
  const updateText = (next: string) => {
    draftRevision.current += 1;
    setText(next);
  };
  const executeCommand = (command: ComposerCommand) => {
    if (!ready || suspended || confirming || (busy && command.action !== "stop")) return;
    if (command.desktopOnly && !isDesktop) {
      attach.setNotice("Diese Funktion ist in der Windows-App verfügbar.");
      return;
    }
    attach.setNotice("");
    if (query !== null) updateText("");
    setMenu(false);
    setSelectedCommand(-1);
    setCommandMenu(command.action === "help" ? "open" : "auto");
    if (command.action === "endurance") {
      setBudget(DEFAULT_ENDURANCE);
      startTyping();
      return;
    }
    if (command.action === "help") field.current?.focus(); else setTyping(false);
    if (command.action !== "help") runAppCommand(command.action);
  };
  /** `preset`: fester Auftrag statt des Textfelds, etwa „Lernkarten aus den Anhängen“. */
  const submit = async (preset?: string) => {
    if (composing.current) return;
    if (preset === undefined && miniTask !== null) {
      if (!ready || suspended || confirming || busy || live) return;
      if (!isDesktop) {
        attach.setNotice("James Mini ist in der Windows-App verfügbar.");
        return;
      }
      updateText("");
      setCommandMenu("auto");
      setSelectedCommand(-1);
      setMenu(false);
      onMini(miniTask);
      return;
    }
    if (preset === undefined && qrLink !== null) {
      if (!ready || suspended || confirming || busy || live) return;
      updateText("");
      setCommandMenu("auto");
      setSelectedCommand(-1);
      setMenu(false);
      onQr(qrLink);
      return;
    }
    if (preset === undefined) {
      const command = commands[selectedCommand] ?? exactCommand;
      if (command) { executeCommand(command); return; }
      if (query === "") { setCommandMenu("open"); return; }
    }
    if (preset === undefined && enduranceText === "") {
      updateText("");
      setBudget(DEFAULT_ENDURANCE);
      startTyping();
      return;
    }
    const value = (preset ?? enduranceText ?? text).trim();
    const files = attach.ready;
    if ((!value && files.length === 0) || busy || suspended || confirming) return;
    if (attach.reading) { attach.setNotice("Bitte warten, bis alle Dateien ausgelesen sind."); return; }
    if (attach.failed) { attach.setNotice("Bitte fehlerhafte Anhänge vor dem Senden entfernen."); return; }
    const tooBig = attachmentTotalProblem(files);
    if (tooBig) { attach.setNotice(tooBig); return; }
    const submittedDraft = draftRevision.current;
    const submittedIds = new Set(attach.files.map(file => file.id));
    if (files.length > 0) track(value === FILE_CARDS_PROMPT ? "learn:file_cards" : "feature:attachments");
    try {
      await useStore.getState().send(value, files, limits ?? undefined);
      setBudget(null);
      if (draftRevision.current === submittedDraft) {
        historyCursor.current = { position: -1, draft: "" };
        updateText("");
        setTyping(false);
        setCommandMenu("auto");
        setSelectedCommand(-1);
      }
      attach.consumeSent(submittedIds);
    } catch { /* Fehlermeldung zeigt der Store */ }
  };
  const placeholder = limits ? `Ausdauer: Was soll ${assistant} erledigen?` : recording ? "Ich höre zu …" : action === "transcribing" ? "Sprache wird erkannt …" : action === "cancel" ? "James denkt nach …" : "Frag James etwas …";
  const canAttach = !live && !suspended && !confirming;
  const showField = !live && (limits !== null || typing || !micOn || text.length > 0 || attach.files.length > 0 || commands.length > 0);
  const voiceHint = recording ? "Ich höre zu …" : action === "transcribing" ? "Sprache wird erkannt …" : busy ? "James denkt nach …"
    : mode === "clap" ? "Zweimal kurz klatschen" : mode === "wake" && dualWake ? `Sag „Hey ${assistant}“ oder klatsche zweimal`
    : mode !== "off" ? `Sag „Hey ${assistant}“ und dann deine Frage` : "Tippe aufs Mikrofon und sprich";
  return <footer className="voice-dock" aria-label="Eingabe" onKeyDown={event => {
    if (!composing.current && !event.nativeEvent.isComposing && event.key === "Escape" && menu && !live && !busy && mode === "off" && !isSpeaking()) {
      event.preventDefault();
      event.stopPropagation();
      setMenu(false);
      menuButton.current?.focus();
    }
  }}>
    {download !== null && <p className="composer-note" role="status">Stimme {download.label} wird geladen … {Math.round(download.part * 100)} %
      <progress max={1} value={download.part} /></p>}
    {progress && <EnduranceLive progress={progress} onJobs={onJobs} />}
    <AttachmentTray files={attach.files} onRemove={attach.remove} />
    {attach.ready.length > 0 && !text.trim() && !live && <div className="attach-quick">
      <button type="button" className="chip" disabled={busy || suspended || confirming || attach.reading} onClick={() => void submit(FILE_CARDS_PROMPT)}
        title="James macht aus den Anhängen Lernkarten; du siehst sie vor dem Speichern"><GraduationCap aria-hidden="true" /> Lernkarten daraus</button>
    </div>}
    {attach.notice && <p className="composer-note attach-notice" role="alert">{attach.notice}</p>}
    {!live && qrLink === null && !exactCommand && query !== "" && <RouteNote text={enduranceText ?? text} ready={attach.ready} />}
    {commands.length > 0 && <ul ref={commandList} id="composer-commands" className="composer-commands" aria-label="App-Befehle">
      {commands.map((command, index) => <li key={command.name}>
        <button type="button" disabled={busy && command.action !== "stop"} aria-current={index === selectedCommand || undefined}
          onClick={() => executeCommand(command)}>
          <strong>/{command.name}</strong><span>{command.description}</span>
        </button>
      </li>)}
    </ul>}
    <form className="composer-bar" onSubmit={event => { event.preventDefault(); void submit(); }}>
      {live ? <>
        <span className="live-indicator"><AudioLines />James Live</span>
        <button type="button" className="live-type" title="James Live beenden und schreiben" onClick={() => {
          typeAfterLive.current = true;
          window.dispatchEvent(new Event("james:live-end"));
        }}><Keyboard />Tippen</button>
        <button type="button" className="live-end" aria-label="James Live beenden" title="James Live beenden (Esc)"
          onClick={() => window.dispatchEvent(new Event("james:live-end"))}><X /></button>
      </>
        : <button type="button" className={`mic-button${recording ? " recording" : ""}${stop ? " stop" : ""}`} id="speak-button"
          disabled={waiting || suspended || confirming} onClick={() => activateVoice(onSetup)}
          aria-label={VOICE_ACTION[action]} title={`${VOICE_ACTION[action]} (Leertaste)`}>
          {stop ? <Square /> : <Mic />}
        </button>}
      {!live && <>
        <input hidden ref={picker} type="file" multiple accept={ACCEPTED_ATTR} onChange={event => {
          const chosen = Array.from(event.target.files ?? []);
          event.target.value = "";
          attach.add(chosen);
          if (learnFiles.current && chosen.length > 0) {
            if (!text.includes(FILE_CARDS_PROMPT)) updateText([FILE_CARDS_PROMPT, text.trim()].filter(Boolean).join("\n\n"));
            startTyping();
          }
          learnFiles.current = false;
        }} />
        <button type="button" className="attach-button" disabled={!canAttach} onClick={() => { learnFiles.current = false; picker.current?.click(); }}
          aria-label="Dateien anhängen" title="Dateien anhängen: PDF, Word, Excel, Text, Bilder (auch per Ziehen oder Einfügen)">
          <Paperclip />
        </button>
      </>}
      {!live && !showField && <>
        <button type="button" className="voice-hint" disabled={waiting || suspended || confirming} onClick={() => activateVoice(onSetup)}
          aria-label={VOICE_ACTION[action]}><span aria-live="polite">{voiceHint}</span></button>
        <button type="button" className="type-button" disabled={suspended || confirming} onClick={startTyping}
          aria-label="Stattdessen tippen" title="Stattdessen tippen (Strg+K)"><Keyboard /></button>
      </>}
      {showField && <textarea ref={field} rows={1} maxLength={8000} value={text} placeholder={placeholder} aria-label="Nachricht an James"
        aria-controls={commands.length > 0 ? "composer-commands" : undefined}
        onChange={event => {
          historyCursor.current = { position: -1, draft: "" };
          updateText(event.target.value);
          setCommandMenu("auto");
          setSelectedCommand(-1);
        }}
        onCompositionStart={() => { composing.current = true; }}
        onCompositionEnd={() => { composing.current = false; }}
        onFocus={warmLocalModel}
        onBlur={() => { if (!text.trim() && attach.files.length === 0 && micOn) setTyping(false); }}
        onPaste={event => {
          const pasted = Array.from(event.clipboardData.files);
          if (pasted.length === 0 || !canAttach) return;
          event.preventDefault();
          attach.add(pasted);
        }}
        onKeyDown={event => {
          if (composing.current || event.nativeEvent.isComposing) { event.stopPropagation(); return; }
          const plainArrow = (event.key === "ArrowUp" || event.key === "ArrowDown") &&
            !event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey;
          if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); void submit(); }
          else if (event.key === "Escape" && commands.length > 0) {
            event.preventDefault(); event.stopPropagation(); setCommandMenu("dismissed"); setSelectedCommand(-1);
          }
          else if (event.key === "Escape" && !text && micOn) { event.preventDefault(); event.stopPropagation(); setTyping(false); }
          else if (plainArrow && commands.length > 0) {
            event.preventDefault();
            const direction = event.key === "ArrowDown" ? 1 : -1;
            const available = commands.map((command, index) => (!busy || command.action === "stop") ? index : -1).filter(index => index >= 0);
            const current = available.indexOf(selectedCommand);
            const start = current < 0 && direction < 0 ? 0 : current;
            if (available.length) setSelectedCommand(available[(start + direction + available.length) % available.length]);
          }
          else if (plainArrow && (historyCursor.current.position >= 0 || !text.includes("\n"))) {
            const next = movePromptHistory(sentTexts(useStore.getState().messages).filter(Boolean).slice(0, 30), historyCursor.current, text, event.key === "ArrowUp" ? 1 : -1);
            if (!next) return;
            event.preventDefault();
            historyCursor.current = next;
            updateText(next.text);
            setCommandMenu("auto");
            setSelectedCommand(-1);
          }
        }} />}
      {!live && (text.trim() || attach.ready.length > 0) && <Button type="submit" className="send-button"
        disabled={suspended || confirming || (busy && (commands[selectedCommand] ?? exactCommand)?.action !== "stop")}
        aria-label="Senden" title="Senden (Enter)"><SendHorizontal /></Button>}
      <Button ref={menuButton} className="more-button" aria-controls="voice-options" aria-expanded={optionsOpen}
        aria-label="Mehr Optionen" title="Weitere Funktionen" disabled={live} onClick={() => setMenu(open => !open)}>
        <Ellipsis />
      </Button>
    </form>
    <div id="voice-options">
      <VoiceControl suspended={suspended || live} menuOpen={optionsOpen && !live} />
      <div className="voice-options" hidden={!optionsOpen}>
        {canGoLive && <LiveVoice available={canGoLive} suspended={suspended || busy || confirming || capturing} onActive={onLive} />}
        {/* Verlauf, Modelle, Gedächtnis, Lernen, Konto und Einstellungen stehen in der Leiste links; hier nur, was dort fehlt. */}
        {!live && <button type="button" className="chip" disabled={busy || suspended || confirming}
          aria-pressed={!!limits} title={limits ? "Ausdauer ausschalten" : "Gründlich arbeiten, bis das Ergebnis fertig ist"}
          onClick={() => { setMenu(false); if (limits && enduranceText !== null) updateText(enduranceText); setBudget(limits ? null : DEFAULT_ENDURANCE); startTyping(); }}><Timer aria-hidden="true" />Ausdauer</button>}
        {isDesktop && !live && <button type="button" className="chip" disabled={busy || suspended || confirming || capturing} onClick={() => { setMenu(false); onMini(""); }}><ScanEye />James Mini</button>}
        {!live && <button type="button" className="chip" disabled={suspended || confirming} onClick={() => { setMenu(false); onQr(""); }}><QrCode aria-hidden="true" />QR-Code</button>}
        {!live && isDesktop && <button type="button" className="chip" onClick={() => { setMenu(false); onJobs(); }}><ListChecks aria-hidden="true" />Aufträge</button>}
        {!live && <button type="button" className="chip" onClick={() => { setMenu(false); setCommandMenu("open"); setSelectedCommand(-1); startTyping(); }}><SquareSlash aria-hidden="true" />Befehle</button>}
        {!live && <button type="button" className="chip" onClick={() => { setMenu(false); runAppCommand("wallet"); }}><WalletCards aria-hidden="true" />Apple Wallet</button>}
        {!live && <button type="button" className="chip" onClick={() => { setMenu(false); track("open:money_engine"); openMoneyEngine(); }}><TrendingUp aria-hidden="true" />Money Engine</button>}
        {!live && <button type="button" className="chip" onClick={() => { setMenu(false); onSetup(); }}><SlidersHorizontal aria-hidden="true" />Stimme und Mikrofon</button>}
        {isDesktop && <ImageText key={version} disabled={busy || live || suspended || confirming || mode !== "off"} />}
      </div>
    </div>
  </footer>;
}

export function App() {
  const ready = useStore((s) => s.ready);
  const settings = useStore((s) => s.settings);
  const confirm = useStore((s) => s.confirms[0]);
  const hasPanels = useStore((s) => s.panels.length > 0);
  const conversationVersion = useStore((s) => s.conversationVersion);
  const init = useStore((s) => s.init);
  const updateSettings = useStore((s) => s.updateSettings);
  const status = useDisplayState();
  const [overlay, setOverlay] = useState<SettingsSection | "history" | "jobs" | "models" | "memory" | { qr: string } | { mini: string } | null>(null);
  const [live, setLive] = useState(false);
  const focused = useStore(s => s.panels.find(p => p.id === s.focusedPanel));
  const closeTool = useCallback(() => setOverlay(null), []);
  const qrOpen = !!overlay && typeof overlay === "object" && "qr" in overlay;
  const miniOpen = !!overlay && typeof overlay === "object" && "mini" in overlay;
  const showSettings = !qrOpen && !miniOpen && overlay !== "history" && overlay !== "jobs" && overlay !== "models" && overlay !== "memory" ? overlay : null;
  const suspended = !!overlay || !settings.setup_done;
  // Im Verlauf hört James weiter zu, damit „schließen“ per Stimme geht.
  const listeningSuspended = miniOpen || qrOpen || !!showSettings || !settings.setup_done;
  const openVoiceSettings = () => setOverlay("voice");
  const activate = () => activateVoice(openVoiceSettings);
  const appRequest = useStore(s => s.appRequest);

  useEffect(() => { void init(); }, [init]);
  // Anonyme Statistik (nur mit Zustimmung): welche Ansicht geöffnet wurde, ohne Inhalte.
  useEffect(() => { if (typeof overlay === "string") track(`open:${overlay}`); }, [overlay]);

  // Ansichten aus Sprach- und Texteingabe laufen über dieselbe Navigation.
  useEffect(() => {
    if (!appRequest || !ready || !settings.setup_done) return;
    switch (appRequest.command) {
      case "settings": setOverlay("general"); break;
      case "mini": if (isDesktop) setOverlay({ mini: "" }); break;
      case "qr": setOverlay({ qr: "" }); break;
      case "history": setOverlay("history"); break;
      case "jobs": if (isDesktop) setOverlay("jobs"); break;
      case "usage": setOverlay("usage"); break;
      case "models": setOverlay("models"); break;
      case "memory": setOverlay("memory"); break;
      case "account": setOverlay("account"); break;
      case "connections": setOverlay("connections"); break;
      case "wallet":
        setOverlay(null);
        useStore.getState().openPanel("wallet", "Apple Wallet", {});
        break;
      case "money": setOverlay(null); openMoneyEngine(); break;
      case "learn": setOverlay(null); void openLearnHub(); break;
      case "close":
        setOverlay(null);
        useStore.setState({ panels: [], focusedPanel: null });
        break;
    }
  }, [appRequest]);

  // Tastenkürzel: Esc stoppt die Antwort, Strg+N neues Gespräch, Strg+, Einstellungen,
  // Strg+H Gespräche, Leertaste Aufnahme (außerhalb von Eingabefeldern).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || overlay || document.querySelector('[role="dialog"], dialog[open]')) return;
      if (live && !e.ctrlKey) return;
      const store = useStore.getState();
      if (e.key === "Escape" && store.state === "thinking") { e.preventDefault(); void store.cancel(); }
      else if (e.key === "Escape" && isSpeaking()) { e.preventDefault(); stopReading(); }
      else if (e.ctrlKey && e.key.toLowerCase() === "n" && !live && store.ready) { e.preventDefault(); void store.clearHistory(); }
      else if (e.ctrlKey && e.key === ",") { e.preventDefault(); setOverlay("general"); }
      else if (e.ctrlKey && e.key.toLowerCase() === "h") { e.preventDefault(); setOverlay("history"); }
      else if (isDesktop && !live && e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "m" &&
        store.ready && !store.submitting && store.state !== "thinking" && !store.confirms.length && store.captureMode !== "once" && store.voice === "idle") {
        e.preventDefault();
        setOverlay({ mini: "" });
      }
      else if (e.ctrlKey && e.key.toLowerCase() === "k" && !live) { e.preventDefault(); window.dispatchEvent(new Event("james:type")); }
      else if (e.key === " " && !e.ctrlKey && !e.altKey && !e.metaKey && e.target instanceof Element &&
        !e.target.closest('button, input, textarea, select, a, summary, [role=button], [contenteditable=true], [tabindex="0"]')) {
        e.preventDefault();
        if (!e.repeat) activateVoice(openVoiceSettings);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [live, overlay]);

  const hasMessages = useStore((s) => s.messages.length > 0);
  const [usedJames, setUsedJames] = useState(hasUsedJames);
  useEffect(() => {
    if (!hasMessages) return;
    setUsedJames(true);
    try { localStorage.setItem(USED_KEY, "1"); } catch { /* Vorschläge bleiben für dieses Fenster ausgeblendet. */ }
  }, [hasMessages]);
  const speaking = useStore((s) => s.speaking);
  const [copiedAll, setCopiedAll] = useState(false);
  const [workspaceDragging, setWorkspaceDragging] = useState(false);
  const canDropWorkspace = ready && !live && !suspended && !confirm;
  useEffect(() => { if (!canDropWorkspace) setWorkspaceDragging(false); }, [canDropWorkspace]);
  useEffect(() => {
    const prevent = (e: DragEvent) => { if (e.dataTransfer?.types.includes("Files")) e.preventDefault(); };
    const reset = () => setWorkspaceDragging(false);
    const drop = (e: DragEvent) => { prevent(e); reset(); };
    window.addEventListener("dragover", prevent);
    window.addEventListener("drop", drop);
    window.addEventListener("dragend", reset);
    window.addEventListener("blur", reset);
    return () => {
      window.removeEventListener("dragover", prevent);
      window.removeEventListener("drop", drop);
      window.removeEventListener("dragend", reset);
      window.removeEventListener("blur", reset);
    };
  }, []);
  const copyAll = () => {
    const clipboard = navigator.clipboard;
    if (!clipboard) { useStore.setState({ error: COPY_FAILED }); return; }
    void clipboard.writeText(conversationText(useStore.getState().messages)).then(() => {
      setCopiedAll(true);
      setTimeout(() => setCopiedAll(false), 1500);
    }).catch(() => useStore.setState({ error: COPY_FAILED }));
  };

  const win = (action: "minimize" | "hide" | "close") => {
    void getBackend().then((b) => b[action]());
  };

  return (
    <div className="app" data-tauri-drag-region>
      <Navigation live={live} current={typeof overlay === "string" ? overlay : null} onHistory={() => setOverlay("history")} onSettings={setOverlay} onModels={() => setOverlay("models")} onMemory={() => setOverlay("memory")}
        onLearn={() => { setOverlay(null); void openLearnHub(); }} />
      <div
        className={`workspace${workspaceDragging ? " workspace-dragging" : ""}`}
        onDragOver={e => {
          if (!canDropWorkspace || !e.dataTransfer?.types.includes("Files")) return;
          e.preventDefault();
          e.dataTransfer.dropEffect = "copy";
          setWorkspaceDragging(true);
        }}
        onDragLeave={e => {
          if (!(e.relatedTarget instanceof Node) || !e.currentTarget.contains(e.relatedTarget)) setWorkspaceDragging(false);
        }}
        onDrop={e => {
          if (!e.dataTransfer?.types.includes("Files")) return;
          e.preventDefault();
          setWorkspaceDragging(false);
          if (!canDropWorkspace) return;
          const files = Array.from(e.dataTransfer.files);
          if (files.length > 0) window.dispatchEvent(new CustomEvent("james:attach-files", { detail: files }));
        }}
      >
        {workspaceDragging && canDropWorkspace && <div className="drop-banner" aria-hidden="true">Dateien hier ablegen … (PDF, DOCX, XLSX, TXT, CSV, PNG, JPEG)</div>}
        <header className="titlebar" data-tauri-drag-region>
          <div className="titlebar-start" data-tauri-drag-region>
            <span className={`status status-${live ? "hearing" : ready ? status : "loading"}`} role="status" data-tauri-drag-region>
              {live ? "James Live" : ready ? STATE_LABEL[status] ?? status : "Startet …"}</span>
            {ready && <ModelChip disabled={live} onOpen={() => setOverlay("models")} />}
            {ready && <AutoChip disabled={live} />}
          </div>
          <div className="win-btns">
            {speaking && <button className="icon-btn" onClick={stopReading} aria-label="Vorlesen stoppen" title="Vorlesen stoppen (Esc)"><VolumeX /></button>}
            {hasMessages && <button className="icon-btn" onClick={copyAll} aria-label="Gespräch kopieren" title="Gespräch kopieren">{copiedAll ? <Check /> : <Copy />}</button>}
            {isDesktop && <div className="window-controls">
              <button className="icon-btn" onClick={() => win("minimize")} aria-label="Minimieren" title="Minimieren"><Minus /></button>
              <button className="icon-btn" onClick={() => void getBackend().then(b => b.toggleMaximize()).catch(e => useStore.setState({ error: String(e) }))}
                aria-label="Fenstergröße wechseln" title="Maximieren oder wiederherstellen"><Square /></button>
              <button className="icon-btn" onClick={() => win("close")} aria-label="In den Infobereich schließen" title="In den Infobereich schließen"><X /></button>
            </div>}
          </div>
        </header>
        <main className={`stage${hasPanels ? " with-panels" : ""}${focused ? " focused" : ""}${hasMessages ? " reading" : ""}`}>
          <div className="core" hidden={!!focused}>
            {hasMessages ? <>
              <div className="chat-heading"><LiveOrb size={52} onActivate={activate} live={live} paused={suspended} /><h1>Gespräch</h1></div>
              <Caption live={live} key={conversationVersion} />
            </> : <Welcome onActivate={activate} live={live} paused={suspended} firstTime={!usedJames} />}
            <Feed key={conversationVersion} />
          </div>
          {hasPanels && <Suspense fallback={<p role="status">Ansicht wird geladen …</p>}><PanelHost /></Suspense>}
        </main>
        <TelemetryConsent hidden={!!overlay || live || !!confirm} />
        <VoiceDock live={live} onLive={setLive} suspended={listeningSuspended} onSetup={openVoiceSettings}
          onMini={mini => setOverlay({ mini })} onQr={qr => setOverlay({ qr })} onJobs={() => setOverlay("jobs")} />
      </div>
      {ready && miniOpen && <Suspense fallback={<p role="status">James Mini wird geladen …</p>}>
        <Mini initial={overlay.mini} onClose={closeTool} onSettings={setOverlay} />
      </Suspense>}
      {ready && qrOpen && <Suspense fallback={<p role="status">QR-Code wird geladen …</p>}><LinkCode initial={overlay.qr} onClose={closeTool} /></Suspense>}
      {ready && overlay === "jobs" && <Suspense fallback={<p role="status">Aufträge werden geladen …</p>}><Jobs onClose={() => setOverlay(null)} /></Suspense>}
      {ready && overlay === "models" && <Suspense fallback={<p role="status">Modelle werden geladen …</p>}><Models onClose={() => setOverlay(null)} /></Suspense>}
      {ready && overlay === "memory" && <Suspense fallback={<p role="status">Gedächtnis wird geladen …</p>}><Memory onClose={() => setOverlay(null)} onPrivacy={() => setOverlay("privacy")} /></Suspense>}
      <ErrorToast onSettings={() => setOverlay("general")} />
      <ReminderAlerts />
      {ready && !miniOpen && (showSettings || !settings.setup_done) && <Suspense fallback={<p role="status">Einstellungen werden geladen …</p>}>
        <Settings onMini={() => setOverlay({ mini: "" })} initialSection={showSettings || "general"} settings={settings} onClose={() => setOverlay(null)} onModels={() => setOverlay("models")}
          onSaved={next => { updateSettings(next); setOverlay(null); }} />
      </Suspense>}
      {ready && overlay === "history" && <History onClose={() => setOverlay(null)} />}
      {confirm && <Confirmation key={confirm.id} request={confirm} />}
    </div>
  );
}
