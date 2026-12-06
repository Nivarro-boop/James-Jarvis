import { lazy, memo, Suspense, useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { canListen } from "./localStt";
import { conversationText, greeting, linkWarning, sentTexts } from "./chatLogic";
import { getBackend, isDesktop } from "./backend";
import { isSpeaking, outputLevel } from "./voiceOutput";
import { Confirmation } from "./Confirmation";
import { renderMarkdown } from "./markdown";
import { LiveVoice } from "./LiveVoice";
import { VoiceControl } from "./VoiceControl";
import { Settings, type SettingsSection } from "./Settings";
import { History } from "./History";
import { Orb } from "./orb/Orb";
import { ReminderAlerts } from "./panels/Reminders";
import { readAnswer, stopReading, useStore, warmLocalModel } from "./store";
import type { ChatMessage } from "./types";
import { displayState } from "./voiceLogic";
import { Navigation, openMoneyEngine } from "./Navigation";

import { AudioLines, Check, Copy, Ellipsis, ImagePlus, Mic, Minus, Paperclip, SendHorizontal, Square, Volume2, VolumeX, X } from "lucide-react";
import { AttachmentTray, MessageAttachments, RouteNote, fileBase64, useAttachments } from "./Attachments";
import { ACCEPTED_ATTR, attachmentTotalProblem } from "./attachmentLogic";

const PanelHost = lazy(() => import("./panels/PanelHost").then(module => ({ default: module.PanelHost })));

const STATE_LABEL: Record<string, string> = {
  idle: "Bereit",
  listening: "Mikrofon wird geöffnet",
  hearing: "Ich höre dich",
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
  return displayState(state, voice, speaking);
}

const VOICE_ACTION = {
  wait: "Bitte warten …", cancel: "Antwort stoppen", silence: "Vorlesen stoppen",
  setup: "Mikrofon einrichten", start: "Sprechen", finish: "Aufnahme abschließen",
  opening: "Mikrofon wird geöffnet …", transcribing: "Sprache wird erkannt …",
  endWake: "„Hey James“ beenden", endClap: "Klatschmodus beenden",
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

// Only the canvas subscribes to the live meter.
function LiveOrb({ size, onActivate, live, paused = false }: { size: number; onActivate: () => void; live: boolean; paused?: boolean }) {
  const level = useStore(s => s.micLevel);
  const state = useDisplayState();
  const action = useStore(voiceAction);
  const available = !live && !paused && !["wait", "opening", "transcribing"].includes(action);
  // Beim Vorlesen folgt die Kugel der Lautstärke der Stimme, sonst dem Mikrofon.
  return <Orb state={live ? "live" : state} level={level} levelSource={!live && state === "speaking" ? outputLevel : undefined} size={size} paused={paused}
    label={live ? "James Live" : VOICE_ACTION[action]} onClick={available ? onActivate : undefined} />;
}

const suggestions = [
  { label: "Wie wird das Wetter?", permission: "web" },
  { label: "Erinnere mich in 10 Minuten an den Tee", permission: "notes" },
  { label: "Was kannst du alles?", permission: "" },
];

function Welcome({ onActivate, live, paused }: { onActivate: () => void; live: boolean; paused: boolean }) {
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
    <div className="welcome-orb"><LiveOrb size={300} live={live} paused={paused} onActivate={onActivate} /></div>
    <h1 id="welcome-title">{live ? "James Live" : greeting(now.getHours(), settings.user_name)}</h1>
    {!live && <p className="hero-hint">Tipp auf die Kugel und sprich – oder schreib unten.</p>}
    {!live && <div className="suggestions" aria-label="Vorschläge">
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
  // The button is added after sanitising; the model cannot produce it itself.
  const html = useMemo(() => renderMarkdown(message.text).replaceAll("<pre>", '<pre><button type="button" class="code-copy">Kopieren</button>'), [message.text]);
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
      <span className="speaker-name"><AudioLines aria-hidden="true" />James</span>
      <div className="jarvis" onClick={openLink} onAuxClick={openLink} dangerouslySetInnerHTML={{ __html: html }} />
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
function VoiceDock({ live, onLive, suspended, onSetup }: { live: boolean; onLive: (active: boolean) => void; suspended: boolean; onSetup: () => void }) {
  const [text, setText] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const history = useRef<string[]>([]);
  const position = useRef(-1);
  const [menu, setMenu] = useState(false);
  const menuButton = useRef<HTMLButtonElement>(null);
  const optionsOpen = menu || live;
  const action = useStore(voiceAction);
  const busy = useStore(s => !s.ready || s.submitting || s.state === "thinking");
  const mode = useStore(s => s.captureMode);
  const download = useStore(s => s.voiceDownload);
  const canGoLive = useStore(s => !!s.settings.mic_enabled && !!s.secrets.openai);
  const confirming = useStore(s => s.confirms.length > 0);
  const version = useStore(s => s.conversationVersion);
  const attach = useAttachments();
  const picker = useRef<HTMLInputElement>(null);
  const [dragging, setDragging] = useState(false);
  // Neues Gespräch: angehängte Dateien gehören zum alten.
  useEffect(() => attach.clear(), [version]);
  const stop = ["cancel", "silence", "finish", "endWake", "endClap"].includes(action);
  const waiting = ["wait", "opening", "transcribing"].includes(action);
  const recording = action === "finish";
  // Strg+K springt ins Textfeld.
  useEffect(() => {
    const focus = () => field.current?.focus();
    window.addEventListener("james:type", focus);
    return () => window.removeEventListener("james:type", focus);
  }, []);
  // Höhe folgt dem Text, höchstens sechs Zeilen.
  useEffect(() => {
    const el = field.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 150)}px`;
  }, [text]);
  const submit = async () => {
    const value = text.trim();
    const files = attach.ready;
    if ((!value && files.length === 0) || busy || suspended || confirming) return;
    if (attach.reading) { attach.setNotice("Bitte warten, bis alle Dateien ausgelesen sind."); return; }
    const tooBig = attachmentTotalProblem(files);
    if (tooBig) { attach.setNotice(tooBig); return; }
    try {
      await useStore.getState().send(value, files);
      if (value) history.current = [value, ...history.current.filter(entry => entry !== value)].slice(0, 30);
      position.current = -1;
      setText("");
      attach.clear();
    } catch { /* Fehlermeldung zeigt der Store */ }
  };
  const placeholder = recording ? "Ich höre zu …" : action === "transcribing" ? "Sprache wird erkannt …" : action === "cancel" ? "James denkt nach …" : "Frag James etwas …";
  const canAttach = !live && !suspended && !confirming;
  const hasFiles = (event: { dataTransfer: DataTransfer | null }) => !!event.dataTransfer?.types.includes("Files");
  return <footer className={`voice-dock${dragging ? " dragging" : ""}`} aria-label="Eingabe"
    onDragOver={event => { if (!canAttach || !hasFiles(event)) return; event.preventDefault(); event.dataTransfer.dropEffect = "copy"; setDragging(true); }}
    onDragLeave={event => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDragging(false); }}
    onDrop={event => {
      if (!hasFiles(event)) return;
      event.preventDefault();
      setDragging(false);
      if (canAttach) attach.add(Array.from(event.dataTransfer.files));
    }}
    onKeyDown={event => {
    if (event.key === "Escape" && menu && !live && !busy && mode === "off" && !isSpeaking()) {
      setMenu(false);
      menuButton.current?.focus();
    }
  }}>
    {download !== null && <p className="composer-note" role="status">Stimme Martin wird geladen … {Math.round(download * 100)} %
      <progress max={1} value={download} /></p>}
    <AttachmentTray files={attach.files} onRemove={attach.remove} />
    {attach.notice && <p className="composer-note attach-notice" role="alert">{attach.notice}</p>}
    {!live && <RouteNote text={text} ready={attach.ready} />}
    <form className="composer-bar" onSubmit={event => { event.preventDefault(); void submit(); }}>
      {live ? <span className="live-indicator"><AudioLines />James Live</span>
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
        }} />
        <button type="button" className="attach-button" disabled={!canAttach} onClick={() => picker.current?.click()}
          aria-label="Dateien anhängen" title="Dateien anhängen: PDF, Word, Excel, Text, Bilder (auch per Ziehen oder Einfügen)">
          <Paperclip />
        </button>
      </>}
      {!live && <textarea ref={field} rows={1} maxLength={8000} value={text} placeholder={placeholder} aria-label="Nachricht an James"
        onChange={event => setText(event.target.value)} onFocus={warmLocalModel}
        onPaste={event => {
          const pasted = Array.from(event.clipboardData.files);
          if (pasted.length === 0 || !canAttach) return;
          event.preventDefault();
          attach.add(pasted);
        }}
        onKeyDown={event => {
          if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) { event.preventDefault(); void submit(); }
          else if (event.key === "Escape" && text) { event.preventDefault(); event.stopPropagation(); setText(""); }
          else if ((event.key === "ArrowUp" || event.key === "ArrowDown") && !text.includes("\n")) {
            const next = position.current + (event.key === "ArrowUp" ? 1 : -1);
            if (next < -1 || next >= history.current.length) return;
            event.preventDefault();
            position.current = next;
            setText(next === -1 ? "" : history.current[next]);
          }
        }} />}
      {!live && (text.trim() || attach.ready.length > 0) && <button type="submit" className="send-button" disabled={busy || suspended || confirming} aria-label="Senden" title="Senden (Enter)"><SendHorizontal /></button>}
      <button ref={menuButton} type="button" className="more-button" aria-controls="voice-options" aria-expanded={optionsOpen}
        aria-label="Mehr Optionen" title="Mehr: Hey James, Bildtext, Spracheinstellungen" disabled={live} onClick={() => setMenu(open => !open)}>
        <Ellipsis />
      </button>
    </form>
    <div id="voice-options">
      <VoiceControl suspended={suspended || live} menuOpen={optionsOpen && !live} />
      <div className="voice-options" hidden={!optionsOpen}>
        {canGoLive && <LiveVoice available={canGoLive} suspended={suspended || busy || confirming || mode !== "off"} onActive={onLive} />}
        {!live && <button type="button" className="chip" onClick={onSetup}>Spracheinstellungen</button>}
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
  const [showSettings, setShowSettings] = useState<false | SettingsSection>(false);
  const [showHistory, setShowHistory] = useState(false);
  const [live, setLive] = useState(false);
  const focused = useStore(s => s.panels.find(p => p.id === s.focusedPanel));
  const suspended = !!showSettings || showHistory || !settings.setup_done;
  // Im Verlauf hört James weiter zu, damit „schließen“ per Stimme geht.
  const listeningSuspended = !!showSettings || !settings.setup_done;
  const openVoiceSettings = () => setShowSettings("voice");
  const activate = () => activateVoice(openVoiceSettings);
  const appRequest = useStore(s => s.appRequest);

  useEffect(() => { void init(); }, [init]);

  // Sprachbefehle für das Fenster: „Einstellungen“, „Verlauf“, „Money Engine“, „schließen“.
  useEffect(() => {
    if (!appRequest || !ready || !settings.setup_done) return;
    switch (appRequest.command) {
      case "settings": setShowHistory(false); setShowSettings("general"); break;
      case "history": setShowSettings(false); setShowHistory(true); break;
      case "money": setShowHistory(false); openMoneyEngine(); break;
      case "close":
        setShowSettings(false);
        setShowHistory(false);
        useStore.setState({ panels: [], focusedPanel: null });
        break;
    }
  }, [appRequest]);

  // Tastenkürzel: Esc stoppt die Antwort, Strg+N neues Gespräch, Strg+, Einstellungen,
  // Strg+H Gespräche, Leertaste Aufnahme (außerhalb von Eingabefeldern).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (document.querySelector('[role="dialog"], dialog[open]')) return;
      if (live && !e.ctrlKey) return;
      const store = useStore.getState();
      if (e.key === "Escape" && store.state === "thinking") { e.preventDefault(); void store.cancel(); }
      else if (e.key === "Escape" && isSpeaking()) { e.preventDefault(); stopReading(); }
      else if (e.ctrlKey && e.key.toLowerCase() === "n" && !live && store.ready && !store.submitting && store.state !== "thinking") { e.preventDefault(); void store.clearHistory(); }
      else if (e.ctrlKey && e.key === ",") { e.preventDefault(); setShowSettings("general"); }
      else if (e.ctrlKey && e.key.toLowerCase() === "h") { e.preventDefault(); setShowHistory(true); }
      else if (e.ctrlKey && e.key.toLowerCase() === "k" && !live) { e.preventDefault(); window.dispatchEvent(new Event("james:type")); }
      else if (e.key === " " && !e.ctrlKey && !e.altKey && !e.metaKey && !(e.target as HTMLElement).closest('button, input, textarea, select, a, summary, [role=button], [contenteditable=true], [tabindex="0"]')) {
        e.preventDefault();
        if (!e.repeat) activateVoice(openVoiceSettings);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [live]);

  const hasMessages = useStore((s) => s.messages.length > 0);
  const speaking = useStore((s) => s.speaking);
  const [copiedAll, setCopiedAll] = useState(false);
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
    <div className="app">
      <Navigation live={live} historyOpen={showHistory} onHistory={() => setShowHistory(true)} onSettings={setShowSettings} />
      <div className="workspace">
        <header className="titlebar" data-tauri-drag-region>
          <span className={`status status-${live ? "hearing" : ready ? status : "loading"}`} role="status" data-tauri-drag-region>
            {live ? "James Live" : ready ? STATE_LABEL[status] ?? status : "Startet …"}</span>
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
              <div className="chat-heading"><LiveOrb size={72} onActivate={activate} live={live} paused={suspended} /><h1>Gespräch</h1></div>
              <Caption live={live} key={conversationVersion} />
            </> : <Welcome onActivate={activate} live={live} paused={suspended} />}
            <Feed key={conversationVersion} />
          </div>
          {hasPanels && <Suspense fallback={<p role="status">Ansicht wird geladen …</p>}><PanelHost /></Suspense>}
        </main>
        <VoiceDock live={live} onLive={setLive} suspended={listeningSuspended} onSetup={openVoiceSettings} />
      </div>
      {confirm && <Confirmation key={confirm.id} request={confirm} />}
      <ErrorToast onSettings={() => setShowSettings("general")} />
      <ReminderAlerts />
      {ready && (showSettings || !settings.setup_done) && <Settings initialSection={showSettings || "general"} settings={settings} onClose={() => setShowSettings(false)} onSaved={next => { updateSettings(next); setShowSettings(false); }} />}
      {ready && showHistory && <History onClose={() => setShowHistory(false)} />}
    </div>
  );
}
