import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent } from "react";
import { canListen } from "./localStt";
import { conversationText, greeting, linkWarning, sentTexts } from "./chatLogic";
import { getBackend, isDesktop } from "./backend";
import { isSpeaking, stopVoice } from "./voiceOutput";
import { Confirmation } from "./Confirmation";
import { renderMarkdown } from "./markdown";
import { LiveVoice } from "./LiveVoice";
import { VoiceControl } from "./VoiceControl";
import { Settings, type SettingsSection } from "./Settings";
import { History } from "./History";
import { Orb } from "./orb/Orb";
import { PanelHost } from "./panels/PanelHost";
import { readAnswer, useStore } from "./store";
import type { ChatMessage } from "./types";
import { displayState } from "./voiceLogic";
import { Navigation } from "./Navigation";

import { ArrowUp, AudioLines, Brain, CalendarDays, Check, CircleHelp, CloudSun, Copy, Ellipsis, ImagePlus, ListChecks, Mic, Minus, Square, Volume2, VolumeX, X } from "lucide-react";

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

/** Orb, Leertaste und Mikrofonknopf: Antwort stoppen, Vorlesen stoppen oder Aufnahme starten. */
function activateVoice(onSetup: () => void) {
  const store = useStore.getState();
  if (!store.ready) return;
  if (store.state === "thinking") void store.cancel();
  else if (isSpeaking()) stopVoice();
  else if (!canListen(store.settings, store.secrets)) onSetup();
  else store.toggleMic();
}

// Only the canvas subscribes to the live meter.
function LiveOrb({ size, onActivate, live, paused = false }: { size: number; onActivate: () => void; live: boolean; paused?: boolean }) {
  const level = useStore(s => s.micLevel);
  const state = useDisplayState();
  return <Orb state={live ? "live" : state} level={level} size={size} paused={paused}
    label={live ? "James Live" : "Sprechen oder Antwort stoppen"} onClick={live ? undefined : onActivate} />;
}

const shortcuts = [
  { label: "Wetter", detail: "Vorhersage abrufen", prompt: "Wie wird das Wetter?", permission: "web", Icon: CloudSun },
  { label: "Aufgaben", detail: "Offene Aufgaben ansehen", prompt: "Zeig meine Aufgaben", permission: "notes", Icon: ListChecks },
  { label: "Gedächtnis", detail: "Gespeicherte Fakten ansehen", prompt: "Was weißt du über mich?", permission: "memory", Icon: Brain },
  { label: "Was kannst du?", detail: "Fähigkeiten von James", prompt: "Was kannst du alles?", permission: "", Icon: CircleHelp },
];

function Welcome({ onActivate, live, paused }: { onActivate: () => void; live: boolean; paused: boolean }) {
  const settings = useStore(s => s.settings);
  const blocked = useStore(s => !s.ready || s.submitting || s.state === "thinking" || s.captureMode !== "off");
  const briefing = useStore(s => s.secrets.google && s.settings.tool_permissions?.google_read !== false && s.settings.provider !== "mock");
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = setInterval(() => setNow(new Date()), 60_000);
    return () => clearInterval(timer);
  }, []);
  const available = shortcuts.filter(item => !item.permission || settings.tool_permissions?.[item.permission] !== false);
  const send = (prompt: string) => void useStore.getState().send(prompt).catch(() => {});
  return <div className="welcome">
    <section className="welcome-hero" aria-labelledby="welcome-title">
      <div className="hero-copy">
        <p className="hero-date">{now.toLocaleDateString("de-AT", { weekday: "long", day: "numeric", month: "long" })}</p>
        <h1 id="welcome-title">{live ? "James Live" : greeting(now.getHours(), settings.user_name)}</h1>
        {!live && <p className="hero-hint">Schreib unten eine Frage oder tipp auf die Kugel, um zu sprechen.</p>}
      </div>
      <div className="hero-art"><LiveOrb size={320} live={live} paused={paused} onActivate={onActivate} /></div>
    </section>
    {!live && <div className="shortcut-list" aria-label="Vorschläge">
      {available.map(({ Icon, label, detail, prompt }) => <button type="button" className="shortcut" key={label} disabled={blocked} onClick={() => send(prompt)}>
        <Icon /><span><strong>{label}</strong><small>{label === "Wetter" && settings.city ? settings.city : detail}</small></span>
      </button>)}
      {briefing && <button type="button" className="shortcut" disabled={blocked} onClick={() => send("Gib mir mein Morgenbriefing mit dem heutigen Wetter, meinen heutigen Kalenderterminen und den ungelesenen E-Mails seit gestern. Fasse nur tatsächlich abgerufene Daten zusammen.")}>
        <CalendarDays /><span><strong>Morgenbriefing</strong><small>Kalender und Posteingang</small></span>
      </button>}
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
          <button type="button" className="copy-btn" disabled={busy || live || recording} onClick={() => { stopVoice(); readAnswer(message.text, 140); }}><Volume2 />Vorlesen</button>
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
        ? <p key={m.id} className="you">{m.text}</p>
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

function ErrorToast() {
  const error = useStore((s) => s.error);
  const ready = useStore((s) => s.ready);
  const init = useStore((s) => s.init);
  const dismiss = useStore((s) => s.dismissError);
  if (!error) return null;
  return (
    <div className="toast" role="alert">
      <span>{error}</span>
      {!ready && <button onClick={() => void init()}>Erneut versuchen</button>}
      <button className="icon-btn" onClick={dismiss} aria-label="Fehlermeldung schließen" title="Schließen">×</button>
    </div>
  );
}

/** Reads an image file as Base64 without the data-URL prefix. */
function imageBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
    reader.onerror = () => reject(new Error("Bild konnte nicht gelesen werden."));
    reader.readAsDataURL(file);
  });
}

/** Eingabe: Text schreiben, Bildtext einfügen, sprechen. Freihändige Modi liegen im Menü. */
function Composer({ live, onLive, suspended, onSetup }: { live: boolean; onLive: (active: boolean) => void; suspended: boolean; onSetup: () => void }) {
  const [text, setText] = useState("");
  const [notice, setNotice] = useState("");
  const [reading, setReading] = useState(false);
  const [menu, setMenu] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const imageFile = useRef<HTMLInputElement>(null);
  // Position in den früheren Fragen beim Blättern mit den Pfeiltasten; -1 = eigener Text.
  const recall = useRef(-1);
  const ready = useStore(s => s.ready);
  const submitting = useStore(s => s.submitting);
  const thinking = useStore(s => s.state === "thinking");
  const mode = useStore(s => s.captureMode);
  const phase = useStore(s => s.voice);
  const download = useStore(s => s.voiceDownload);
  const canRecord = useStore(s => canListen(s.settings, s.secrets));
  const confirming = useStore(s => s.confirms.length > 0);

  // Das Feld wächst mit dem Text, bis zu sechs Zeilen.
  useLayoutEffect(() => {
    const el = field.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight + 2, 160)}px`;
  }, [text]);
  useEffect(() => { if (live) setMenu(true); }, [live]);

  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    const value = text.trim();
    if (!value || !ready || submitting || thinking) return;
    setText("");
    setNotice("");
    recall.current = -1;
    try { await useStore.getState().send(value); } catch (error) { setText(current => current || value); setNotice(String(error)); }
  };

  const onKeyDown = (e: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); void submit(); return; }
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    // Pfeil hoch/runter blättert durch frühere Fragen, solange kein eigener Text im Feld steht.
    const earlier = sentTexts(useStore.getState().messages);
    const browsing = recall.current >= 0 && earlier[recall.current] === text;
    if (text && !browsing) return;
    const next = (browsing ? recall.current : -1) + (e.key === "ArrowUp" ? 1 : -1);
    if (next >= earlier.length || next < -1) return;
    e.preventDefault();
    recall.current = next;
    setText(next < 0 ? "" : earlier[next]);
  };

  const readImage = async (file?: File) => {
    if (!file) return;
    setReading(true);
    setNotice("");
    try {
      if (file.size > 8 * 1024 * 1024) throw new Error("Bitte ein Bild bis 8 MiB auswählen.");
      const words = (await (await getBackend()).screenshotText(await imageBase64(file))).trim();
      if (!words) throw new Error("Im Bild wurde kein Text erkannt.");
      const draft = [field.current?.value.trimEnd(), words].filter(Boolean).join("\n");
      if (draft.length > 8000) throw new Error("Der Text passt nicht ins Eingabefeld. Bitte einen kleineren Bildausschnitt wählen.");
      setText(draft);
      setNotice("Text lokal erkannt. Prüfe ihn vor dem Senden.");
      field.current?.focus();
    } catch (error) { setNotice(error instanceof Error ? error.message : String(error)); }
    finally { setReading(false); }
  };

  const recordingNow = mode === "once";
  const micLabel = !canRecord ? "Mikrofon einrichten" : recordingNow ? "Aufnahme beenden" : "Sprechen (Leertaste)";
  const busy = !ready || submitting || thinking;
  return <footer className="composer">
    {download !== null && <p className="composer-note" role="status">Lokale Stimme wird geladen … {Math.round(download * 100)} %
      <progress max={1} value={download} /></p>}
    {notice && <p className="composer-note" role="status">{notice}</p>}
    <VoiceControl suspended={suspended || live} menuOpen={menu && !live} />
    <div className="handsfree" hidden={!menu}>
      {canRecord ? <LiveVoice available={ready && canRecord} suspended={suspended || busy || confirming || mode !== "off"} onActive={onLive} />
        : <button type="button" className="chip" onClick={onSetup}><Mic /> Mikrofon einrichten</button>}
    </div>
    <form className="inputbar" onSubmit={e => void submit(e)}>
      <input hidden ref={imageFile} type="file" accept="image/png,image/jpeg" onChange={e => {
        const file = e.target.files?.[0]; e.target.value = ""; void readImage(file);
      }} />
      {isDesktop && <button type="button" className="icon-btn" disabled={reading || busy || live} onClick={() => imageFile.current?.click()}
        aria-label="Text aus einem Bild einfügen" title="Text aus einem Bild einfügen (lokal)"><ImagePlus /></button>}
      <textarea ref={field} rows={1} maxLength={8000} value={text} disabled={live}
        onChange={e => setText(e.target.value)} onKeyDown={onKeyDown}
        placeholder={live ? "James Live läuft – sprich einfach" : reading ? "Bildtext wird erkannt …" : "Frag James …"}
        aria-label="Nachricht" title="Enter sendet · Umschalt+Enter neue Zeile · ↑ frühere Frage" />
      <button type="button" className={`icon-btn${menu ? " on" : ""}`} aria-expanded={menu} aria-label="Freihändig sprechen"
        title="Freihändig: Hey James, Doppelklatschen, Live" disabled={live} onClick={() => setMenu(open => !open)}><Ellipsis /></button>
      <button type="button" className={`mic-btn${recordingNow ? " recording" : ""}${phase === "transcribing" ? " busy" : ""}`}
        disabled={!ready || live || (mode !== "off" && mode !== "once") || phase === "opening" || phase === "transcribing"}
        aria-label={micLabel} title={micLabel} onClick={() => activateVoice(onSetup)}>{recordingNow ? <Square /> : <Mic />}</button>
      {thinking
        ? <button className="primary send-btn" type="button" title="Antwort stoppen (Esc)" aria-label="Antwort stoppen" onClick={() => void useStore.getState().cancel()}><Square /></button>
        : <button className="primary send-btn" type="submit" aria-label="Senden" title="Senden (Enter)" disabled={busy || !text.trim() || live}><ArrowUp /></button>}
    </form>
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
  const openVoiceSettings = () => setShowSettings("voice");
  const activate = () => activateVoice(openVoiceSettings);

  useEffect(() => { void init(); }, [init]);

  // Tastenkürzel: Esc stoppt die Antwort, Strg+N neues Gespräch, Strg+, Einstellungen,
  // Strg+H Gespräche, Leertaste Aufnahme (außerhalb von Eingabefeldern).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (document.querySelector('[role="dialog"], dialog[open]')) return;
      if (live && !e.ctrlKey) return;
      const store = useStore.getState();
      if (e.key === "Escape" && store.state === "thinking") { e.preventDefault(); void store.cancel(); }
      else if (e.key === "Escape" && isSpeaking()) { e.preventDefault(); stopVoice(); }
      else if (e.ctrlKey && e.key.toLowerCase() === "n" && !live && store.ready && !store.submitting && store.state !== "thinking") { e.preventDefault(); void store.clearHistory(); }
      else if (e.ctrlKey && e.key === ",") { e.preventDefault(); setShowSettings("general"); }
      else if (e.ctrlKey && e.key.toLowerCase() === "h") { e.preventDefault(); setShowHistory(true); }
      else if (e.ctrlKey && e.key.toLowerCase() === "k") { e.preventDefault(); document.querySelector<HTMLTextAreaElement>(".inputbar textarea")?.focus(); }
      else if (e.key === " " && !(e.target as HTMLElement).closest("button, input, textarea, select, a, summary, [role=button]")) {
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
            {speaking && <button className="icon-btn" onClick={() => stopVoice()} aria-label="Vorlesen stoppen" title="Vorlesen stoppen (Esc)"><VolumeX /></button>}
            {hasMessages && <button className="icon-btn" onClick={copyAll} aria-label="Gespräch kopieren" title="Gespräch kopieren">{copiedAll ? <Check /> : <Copy />}</button>}
            {isDesktop && <div className="window-controls">
              <button className="icon-btn" onClick={() => win("minimize")} aria-label="Minimieren" title="Minimieren"><Minus /></button>
              <button className="icon-btn" onClick={() => void import("@tauri-apps/api/window").then(w => w.getCurrentWindow().toggleMaximize()).catch(e => useStore.setState({ error: String(e) }))}
                aria-label="Fenstergröße wechseln" title="Maximieren oder wiederherstellen"><Square /></button>
              <button className="icon-btn" onClick={() => win("close")} aria-label="In den Infobereich schließen" title="In den Infobereich schließen"><X /></button>
            </div>}
          </div>
        </header>
        <main className={`stage${hasPanels ? " with-panels" : ""}${focused ? " focused" : ""}${hasMessages ? " reading" : ""}`}>
          <div className="core" hidden={!!focused}>
            {hasMessages ? <>
              <div className="chat-heading"><LiveOrb size={44} onActivate={activate} live={live} paused={suspended} /><h1>Gespräch</h1></div>
              <Caption live={live} key={conversationVersion} />
            </> : <Welcome onActivate={activate} live={live} paused={suspended} />}
            <Feed key={conversationVersion} />
          </div>
          <PanelHost />
        </main>
        <Composer live={live} onLive={setLive} suspended={suspended} onSetup={openVoiceSettings} />
      </div>
      {confirm && <Confirmation key={confirm.id} request={confirm} />}
      <ErrorToast />
      {ready && (showSettings || !settings.setup_done) && <Settings initialSection={showSettings || "general"} settings={settings} onClose={() => setShowSettings(false)} onSaved={next => { updateSettings(next); setShowSettings(false); }} />}
      {ready && showHistory && <History onClose={() => setShowHistory(false)} />}
    </div>
  );
}
