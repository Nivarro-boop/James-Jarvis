import { memo, useEffect, useMemo, useRef, useState, type FormEvent, type MouseEvent } from "react";
import { getBackend } from "./backend";
import { Confirmation } from "./Confirmation";
import { renderMarkdown } from "./markdown";
import { VoiceControl } from "./VoiceControl";
import { Settings } from "./Settings";
import { Orb } from "./orb/Orb";
import { PanelHost } from "./panels/PanelHost";
import { useStore } from "./store";
import type { ChatMessage } from "./types";
import { displayState } from "./voiceLogic";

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

// Own component: the microphone level changes several times per second and
// must not re-render the rest of the window.
function LiveOrb({ size }: { size: number }) {
  const level = useStore((s) => s.micLevel);
  return <Orb state={useDisplayState()} level={level} size={size} />;
}

const SUGGESTIONS = ["Wie wird das Wetter?", "Wie spät ist es?", "Zeig meine Aufgaben", "Was kannst du alles?"];

// Empty state: one click sends a first question.
function Suggestions() {
  const blocked = useStore((s) => !s.ready || s.submitting || s.state === "thinking");
  const send = useStore((s) => s.send);
  return (
    <div className="suggestions">
      <p className="muted">Frag etwas oder probier einen Vorschlag.</p>
      <div className="chips">
        {SUGGESTIONS.map((text) => (
          <button key={text} type="button" className="chip" disabled={blocked} onClick={() => void send(text).catch(() => {})}>{text}</button>
        ))}
      </div>
    </div>
  );
}

// Links never navigate the app window; they open in the system browser.
function openLink(e: MouseEvent<HTMLElement>) {
  const link = (e.target as HTMLElement).closest("a");
  if (!link) return;
  e.preventDefault();
  const href = link.getAttribute("href");
  if (!href) return;
  void getBackend().then((b) => b.openUrl(href)).catch((error) => useStore.setState({ error: String(error) }));
}

const Answer = memo(function Answer({ message }: { message: ChatMessage }) {
  const html = useMemo(() => renderMarkdown(message.text), [message.text]);
  const [copied, setCopied] = useState(false);
  const copy = () => {
    const clipboard = navigator.clipboard;
    if (!clipboard) { useStore.setState({ error: "Kopieren ist in diesem Fenster nicht möglich." }); return; }
    void clipboard.writeText(message.text).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    }).catch(() => useStore.setState({ error: "Kopieren ist in diesem Fenster nicht möglich." }));
  };
  return (
    <div className="answer">
      <div className="jarvis" onClick={openLink} onAuxClick={openLink} dangerouslySetInnerHTML={{ __html: html }} />
      {message.text && <button type="button" className="copy-btn" onClick={copy} aria-label="Antwort kopieren">{copied ? "Kopiert ✓" : "Kopieren"}</button>}
    </div>
  );
});

function Caption() {
  const messages = useStore((s) => s.messages);
  // Waiting for the first words of an answer.
  const waiting = useStore((s) => s.state === "thinking" && s.messages[s.messages.length - 1]?.role !== "assistant");
  const box = useRef<HTMLDivElement>(null);
  // Keep the newest line in view while an answer grows.
  useEffect(() => { box.current?.scrollTo({ top: box.current.scrollHeight }); }, [messages, waiting]);
  return (
    <div className="caption" ref={box} role="log" aria-label="Gespräch">
      {messages.length === 0 && <Suggestions />}
      {messages.map((m) => m.role === "user"
        ? <p key={m.id} className="you">{m.text}</p>
        : <Answer key={m.id} message={m} />)}
      {waiting && <div className="typing" aria-hidden="true"><i /><i /><i /></div>}
    </div>
  );
}

function Feed() {
  const activities = useStore((s) => s.activities);
  if (activities.length === 0) return null;
  return (
    <ul className="feed" aria-label="Aktivität">
      {activities.slice(0, 6).map((a) => (
        <li key={a.id} className={`feed-${a.status}`} title={a.detail ?? a.label}>
          <span className="feed-icon">{STATUS_ICON[a.status] ?? "·"}</span>
          <span className="feed-label">{a.label}</span>
          {a.detail && <span className="feed-detail">{a.detail}</span>}
        </li>
      ))}
    </ul>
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

function Composer() {
  const [text, setText] = useState("");
  const ready = useStore((s) => s.ready);
  const submitting = useStore((s) => s.submitting);
  const thinking = useStore((s) => s.state === "thinking");
  const send = useStore((s) => s.send);
  const cancel = useStore((s) => s.cancel);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const t = text.trim();
    if (!t || !ready || submitting || thinking) return;
    setText("");
    try { await send(t); } catch { setText((current) => current || t); }
  };

  return (
    <div className="composer">
      <VoiceControl />
      <form className="inputbar" onSubmit={(e) => void submit(e)}>
        <input
          maxLength={8000}
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="Frag Jarvis …"
          aria-label="Nachricht"
          autoFocus
        />
        {thinking
          ? <button className="primary stop" type="button" title="Antwort stoppen (Esc)" onClick={() => void cancel()}>Stopp</button>
          : <button className="primary" type="submit" disabled={!ready || submitting || !text.trim()}>Senden</button>}
      </form>
    </div>
  );
}

export function App() {
  const ready = useStore((s) => s.ready);
  const busy = useStore((s) => s.submitting || s.state === "thinking");
  const settings = useStore((s) => s.settings);
  const confirm = useStore((s) => s.confirms[0]);
  const hasPanels = useStore((s) => s.panels.length > 0);
  const init = useStore((s) => s.init);
  const clearHistory = useStore((s) => s.clearHistory);
  const updateSettings = useStore((s) => s.updateSettings);
  const status = useDisplayState();
  const [showSettings, setShowSettings] = useState(false);

  useEffect(() => { void init(); }, [init]);

  // Tastenkürzel: Esc stoppt die Antwort, Strg+N neues Gespräch, Strg+, Einstellungen.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (document.querySelector('[role="dialog"], dialog[open]')) return;
      const store = useStore.getState();
      if (e.key === "Escape" && store.state === "thinking") { e.preventDefault(); void store.cancel(); }
      else if (e.ctrlKey && e.key.toLowerCase() === "n" && store.ready && !store.submitting && store.state !== "thinking") { e.preventDefault(); void store.clearHistory(); }
      else if (e.ctrlKey && e.key === ",") { e.preventDefault(); setShowSettings(true); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const win = (action: "minimize" | "hide" | "close") => {
    void getBackend().then((b) => b[action]());
  };

  return (
    <div className="app">
      <header className="titlebar" data-tauri-drag-region>
        <span className="brand" data-tauri-drag-region>JARVIS</span>
        <span className={`status status-${status}`} data-tauri-drag-region role="status">{STATE_LABEL[status] ?? status}</span>
        <div className="win-btns">
          <button className="icon-btn" onClick={() => void clearHistory()} disabled={!ready || busy} aria-label="Neues Gespräch" title="Neues Gespräch (Strg+N)">＋</button>
          <button className="icon-btn" onClick={() => setShowSettings(true)} aria-label="Einstellungen" title="Einstellungen (Strg+,)">⚙</button>
          <button className="icon-btn" onClick={() => win("minimize")} aria-label="Minimieren" title="Minimieren">–</button>
          <button className="icon-btn" onClick={() => win("close")} aria-label="In den Infobereich schließen" title="In den Infobereich schließen">×</button>
        </div>
      </header>

      <main className={hasPanels ? "stage with-panels" : "stage"}>
        <div className="core">
          <LiveOrb size={hasPanels ? 200 : 280} />
          <Caption />
          <Feed />
        </div>
        <PanelHost />
      </main>

      {confirm && <Confirmation key={confirm.id} request={confirm} />}
      <ErrorToast />

      {ready && (showSettings || !settings.setup_done) && <Settings settings={settings} onClose={() => setShowSettings(false)} onSaved={(next) => { updateSettings(next); setShowSettings(false); }} />}

      <Composer />
    </div>
  );
}
