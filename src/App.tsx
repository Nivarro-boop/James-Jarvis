import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent } from "react";
import { conversationText, greeting, linkWarning, sentTexts } from "./chatLogic";
import { getBackend } from "./backend";
import { isSpeaking, stopVoice } from "./voiceOutput";
import { Confirmation } from "./Confirmation";
import { renderMarkdown } from "./markdown";
import { VoiceControl } from "./VoiceControl";
import { Settings } from "./Settings";
import { History } from "./History";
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
  const voiceMode = useStore((s) => s.voiceMode);
  const state = useDisplayState();
  // Im Sprachmodus ist der Orb die Bedienung: stoppen, wenn Jarvis denkt oder spricht, sonst sprechen.
  const press = () => {
    const store = useStore.getState();
    if (store.state === "thinking") void store.cancel();
    else if (isSpeaking()) stopVoice();
    else store.toggleMic();
  };
  return <Orb state={state} level={level} size={size} onClick={voiceMode ? press : undefined} />;
}

const VOICE_HINT: Record<string, string> = {
  idle: "Tippe auf den Orb und sprich",
  listening: "Mikrofon wird geöffnet …",
  hearing: "Ich höre dich – tippe zum Senden",
  transcribing: "Verstehe …",
  thinking: "Denkt nach – tippe zum Stoppen",
  speaking: "Spricht – tippe zum Unterbrechen",
};

function VoiceHint() {
  const state = useDisplayState();
  const mic = useStore((s) => !!s.settings.mic_enabled);
  return <p className="voice-hint" aria-live="polite">{mic ? (VOICE_HINT[state] ?? "") : "Mikrofon in den Einstellungen → Sprache aktivieren"}</p>;
}

const SUGGESTIONS = ["Wie wird das Wetter?", "Was weißt du über mich?", "Zeig meine Aufgaben", "Was kannst du alles?"];

// Empty state: one click sends a first question.
function Suggestions() {
  const blocked = useStore((s) => !s.ready || s.submitting || s.state === "thinking");
  const send = useStore((s) => s.send);
  const name = useStore((s) => s.settings.user_name as string | undefined);
  const briefing = useStore(s => s.secrets.google && s.settings.tool_permissions?.google_read !== false && s.settings.provider !== "mock");
  return (
    <div className="suggestions">
      <h1 className="hello">{greeting(new Date().getHours(), name)}</h1>
      <p className="muted">Frag etwas oder probier einen Vorschlag.</p>
      <div className="chips">
        {briefing && <button type="button" className="chip" disabled={blocked} onClick={() => void send("Gib mir mein Morgenbriefing mit dem heutigen Wetter, meinen heutigen Kalenderterminen und den ungelesenen E-Mails seit gestern. Fasse nur tatsächlich abgerufene Daten zusammen.").catch(() => {})}>Morgenbriefing</button>}
        {SUGGESTIONS.map((text) => (
          <button key={text} type="button" className="chip" disabled={blocked} onClick={() => void send(text).catch(() => {})}>{text}</button>
        ))}
      </div>
    </div>
  );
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

const Answer = memo(function Answer({ message, last }: { message: ChatMessage; last: boolean }) {
  const busy = useStore((s) => !s.ready || s.submitting || s.state === "thinking");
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
    if (!clipboard) { useStore.setState({ error: "Kopieren ist in diesem Fenster nicht möglich." }); return; }
    void clipboard.writeText(message.text).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    }).catch(() => useStore.setState({ error: "Kopieren ist in diesem Fenster nicht möglich." }));
  };
  return (
    <div className="answer">
      <div className="jarvis" onClick={openLink} onAuxClick={openLink} dangerouslySetInnerHTML={{ __html: html }} />
      {message.text && (
        <div className="answer-tools">
          <button type="button" className="copy-btn" onClick={copy} aria-label="Antwort kopieren">{copied ? "Kopiert ✓" : "Kopieren"}</button>
          {last && !busy && <button type="button" className="copy-btn" onClick={again} title="Letzte Frage noch einmal stellen">Nochmal fragen</button>}
        </div>
      )}
    </div>
  );
});

function Caption() {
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
      {messages.length === 0 && <Suggestions />}
      {messages.map((m, i) => m.role === "user"
        ? <p key={m.id} className="you">{m.text}</p>
        : <Answer key={m.id} message={m} last={i === messages.length - 1} />)}
      {waiting && <div className="typing" aria-hidden="true"><i /><i /><i /></div>}
      {away && <button type="button" className="to-end" onClick={toEnd} aria-label="Zum Ende des Gesprächs">↓ Neueste</button>}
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
  const [reading, setReading] = useState(false);
  const [ocrNotice, setOcrNotice] = useState("");
  const imageFile = useRef<HTMLInputElement>(null);
  const readScreenshot = async (file?: File) => {
    if (!file) return;
    setReading(true);
    setOcrNotice("");
    try {
      if (file.size > 8 * 1024 * 1024) throw new Error("Bitte ein Bild bis 8 MiB auswählen.");
      const encoded = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).split(",")[1]);
        reader.onerror = () => reject(new Error("Bild konnte nicht gelesen werden."));
        reader.readAsDataURL(file);
      });
      const words = (await (await getBackend()).screenshotText(encoded)).trim();
      if (!words) throw new Error("Im Bild wurde kein Text erkannt.");
      const draft = [field.current?.value.trimEnd(), words].filter(Boolean).join("\n");
      if (draft.length > 8000) throw new Error("Der Text passt nicht ins Eingabefeld. Bitte einen kleineren Bildausschnitt auswählen.");
      setText(draft);
      setOcrNotice("Text lokal erkannt. Prüfe ihn vor dem Senden.");
      field.current?.focus();
    } catch (e) { setOcrNotice(e instanceof Error ? e.message : String(e)); }
    finally { setReading(false); }
  };
  const ready = useStore((s) => s.ready);
  const submitting = useStore((s) => s.submitting);
  const thinking = useStore((s) => s.state === "thinking");
  const send = useStore((s) => s.send);
  const cancel = useStore((s) => s.cancel);
  const field = useRef<HTMLTextAreaElement>(null);
  // Position in den früheren Fragen beim Blättern mit den Pfeiltasten; -1 = eigener Text.
  const recall = useRef(-1);

  // Das Feld wächst mit dem Text, bis zu fünf Zeilen.
  useLayoutEffect(() => {
    const el = field.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight + 2, 136)}px`;
  }, [text]);

  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    const t = text.trim();
    if (!t || !ready || submitting || thinking) return;
    setText("");
    recall.current = -1;
    try { await send(t); } catch { setText((current) => current || t); }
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

  return (
    <div className="composer">
      <VoiceControl />
      <input hidden ref={imageFile} type="file" accept="image/png,image/jpeg" onChange={e => {
        const file = e.target.files?.[0]; e.target.value = ""; void readScreenshot(file);
      }} />
      <button type="button" disabled={reading || !ready || submitting || thinking} onClick={() => imageFile.current?.click()}>{reading ? "Text wird erkannt …" : "Bildtext einfügen"}</button>
      {ocrNotice && <p role="status">{ocrNotice}</p>}
      <form className="inputbar" onSubmit={(e) => void submit(e)}>
        <textarea
          ref={field}
          rows={1}
          maxLength={8000}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={onKeyDown}
          placeholder="Frag Jarvis …"
          aria-label="Nachricht"
          title="Enter sendet · Umschalt+Enter neue Zeile · ↑ frühere Frage"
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
  const [showHistory, setShowHistory] = useState(false);

  useEffect(() => { void init(); }, [init]);

  // Tastenkürzel: Esc stoppt die Antwort, Strg+N neues Gespräch, Strg+, Einstellungen, Strg+K Eingabefeld, Strg+H Gespräche, Strg+M Sprachmodus.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (document.querySelector('[role="dialog"], dialog[open]')) return;
      const store = useStore.getState();
      if (e.key === "Escape" && store.state === "thinking") { e.preventDefault(); void store.cancel(); }
      else if (e.key === "Escape" && isSpeaking()) { e.preventDefault(); stopVoice(); }
      else if (e.ctrlKey && e.key.toLowerCase() === "n" && store.ready && !store.submitting && store.state !== "thinking") { e.preventDefault(); void store.clearHistory(); }
      else if (e.ctrlKey && e.key === ",") { e.preventDefault(); setShowSettings(true); }
      else if (e.ctrlKey && e.key.toLowerCase() === "h") { e.preventDefault(); setShowHistory(true); }
      else if (e.ctrlKey && e.key.toLowerCase() === "m") { e.preventDefault(); store.setVoiceMode(!store.voiceMode); }
      else if (e.key === " " && store.voiceMode && !(e.target as HTMLElement).closest("button, input, textarea, select, a")) { e.preventDefault(); store.toggleMic(); }
      else if (e.ctrlKey && e.key.toLowerCase() === "k") { e.preventDefault(); document.querySelector<HTMLTextAreaElement>(".inputbar textarea")?.focus(); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const hasMessages = useStore((s) => s.messages.length > 0);
  const speaking = useStore((s) => s.speaking);
  const voiceMode = useStore((s) => s.voiceMode);
  const setVoiceMode = useStore((s) => s.setVoiceMode);
  const [copiedAll, setCopiedAll] = useState(false);
  const copyAll = () => {
    const clipboard = navigator.clipboard;
    if (!clipboard) { useStore.setState({ error: "Kopieren ist in diesem Fenster nicht möglich." }); return; }
    void clipboard.writeText(conversationText(useStore.getState().messages)).then(() => {
      setCopiedAll(true);
      setTimeout(() => setCopiedAll(false), 1500);
    }).catch(() => useStore.setState({ error: "Kopieren ist in diesem Fenster nicht möglich." }));
  };

  const win = (action: "minimize" | "hide" | "close") => {
    void getBackend().then((b) => b[action]());
  };

  return (
    <div className="app">
      <header className="titlebar" data-tauri-drag-region>
        <span className="brand" data-tauri-drag-region>JARVIS</span>
        <span className={`status status-${status}`} data-tauri-drag-region role="status">{STATE_LABEL[status] ?? status}</span>
        <div className="win-btns">
          {speaking && <button className="icon-btn active" onClick={() => stopVoice()} aria-label="Vorlesen stoppen" title="Vorlesen stoppen (Esc)">🔇</button>}
          {hasMessages && <button className="icon-btn" onClick={copyAll} aria-label="Gespräch kopieren" title="Gespräch kopieren">{copiedAll ? "✓" : "⧉"}</button>}
          <button className={voiceMode ? "icon-btn active" : "icon-btn"} onClick={() => setVoiceMode(!voiceMode)} aria-pressed={voiceMode} aria-label="Sprachmodus" title="Sprachmodus: nur sprechen und zuhören (Strg+M)">🎙</button>
          <button className="icon-btn" onClick={() => setShowHistory(true)} disabled={!ready} aria-label="Gespräche" title="Gespeicherte Gespräche (Strg+H)">🕘</button>
          <button className="icon-btn" onClick={() => void clearHistory()} disabled={!ready || busy} aria-label="Neues Gespräch" title="Neues Gespräch (Strg+N)">＋</button>
          <button className="icon-btn" onClick={() => setShowSettings(true)} aria-label="Einstellungen" title="Einstellungen (Strg+,)">⚙</button>
          <button className="icon-btn" onClick={() => win("minimize")} aria-label="Minimieren" title="Minimieren">–</button>
          <button className="icon-btn" onClick={() => win("close")} aria-label="In den Infobereich schließen" title="In den Infobereich schließen">×</button>
        </div>
      </header>

      <main className={(hasPanels ? "stage with-panels" : "stage") + (voiceMode ? " voice-mode" : "")}>
        <div className="core">
          <LiveOrb size={voiceMode && !hasPanels ? 320 : hasPanels ? 200 : 280} />
          {voiceMode && <VoiceHint />}
          <Caption />
          <Feed />
        </div>
        <PanelHost />
      </main>

      {confirm && <Confirmation key={confirm.id} request={confirm} />}
      <ErrorToast />

      {ready && (showSettings || !settings.setup_done) && <Settings settings={settings} onClose={() => setShowSettings(false)} onSaved={(next) => { updateSettings(next); setShowSettings(false); }} />}

      {ready && showHistory && <History onClose={() => setShowHistory(false)} />}

      {voiceMode ? <div className="composer voice-only"><VoiceControl /></div> : <Composer />}
    </div>
  );
}
