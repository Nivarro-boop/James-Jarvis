import { useEffect, useEffectEvent, useRef, useState, type CSSProperties } from "react";
import {
  ArrowRight, Check, ChevronRight, CircleStop, Crosshair, Eye, Layers, ListOrdered,
  LoaderCircle, LockKeyhole, MapPin, Mic, Monitor, MousePointer2, Pin, PinOff, RefreshCw, RotateCcw,
  ScanText, Square, Volume2, X, Zap,
} from "lucide-react";
import { getBackend } from "./backend";
import { stopReading, useStore } from "./store";
import { useWorkspaceDialog } from "./workspaceDialog";
import { actionLabel, marker, pinFromClick, type MiniMode, type MiniView } from "./miniLogic";
import { useMiniSession } from "./useMiniSession";
import { useMiniVoice } from "./useMiniVoice";
import "./mini.css";

const modes = [
  { id: "guide", label: "Zeigen", icon: Eye, hint: "Mini markiert die Stelle. Du führst den Schritt selbst aus.", run: "Hinweis zeigen" },
  { id: "probe", label: "Probelauf", icon: Layers, hint: "Sieh den Ablauf und das erste Ziel, ohne etwas zu ändern.", run: "Ablauf prüfen" },
  { id: "drive", label: "Bedienen", icon: MousePointer2, hint: "Prüfe jede Eingabe, bevor Mini sie im Fenster ausführt.", run: "Eingabe vorbereiten" },
] as const;
const phases = { preview: "Auftrag", choose: "Ziel auswählen", guide: "Dein Hinweis", probe: "Probelauf", approval: "Eingabe prüfen", done: "Ergebnis" };

function Logo() {
  return <svg className="mini-logo" viewBox="0 0 42 42" aria-hidden="true">
    <path d="M3 16 39 4 25 39 18 23Z" fill="#6ef3cf"/>
    <path d="M18 23 39 4 14 20 3 16Z" fill="#dcfff6"/>
    <path d="M14 20 39 4 18 23 13 32Z" fill="#209e8d"/>
    <path d="M13 32 18 23 20.5 28Z" fill="#c2f9ed"/>
  </svg>;
}

function ActionCard({ view }: { view: MiniView }) {
  const { action, message, phase } = view;
  if (!action) return <p className="mini-text" dir="auto">{message}</p>;
  const label = action.type === "move" && phase !== "approval" ? "Markierte Stelle" : actionLabel(action);
  return <div className="mini-suggestion">
    <strong>{label}</strong>
    {"x" in action && <code>{action.x} × {action.y} px</code>}
    {action.type === "type" ? <pre dir="auto">{action.text}</pre>
      : action.type === "keypress" ? <kbd>{action.key.toUpperCase()}</kbd>
      : message !== label && <p dir="auto">{message}</p>}
  </div>;
}

export default function Mini({ initial, onClose, onSettings }: {
  initial: string;
  onClose: () => void;
  onSettings: (page: "voice" | "privacy") => void;
}) {
  const dialog = useWorkspaceDialog();
  const pc = useStore(s => s.settings.tool_permissions?.pc !== false);
  const mic = useStore(s => !s.settings.setup_done || !!s.settings.mic_enabled);
  const [prompt, edit] = useState(initial);
  const [mode, setMode] = useState<MiniMode>("guide");
  const [assist, setAssist] = useState(true);
  const [instant, setInstant] = useState(false);
  const [pinned, setPinned] = useState(false);
  const [resizing, setResizing] = useState(false);
  const [layoutError, setLayoutError] = useState("");
  const docked = useRef(false);
  const [hot, setHot] = useState<number | null>(null);
  const picker = useRef<HTMLSelectElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const session = useMiniSession(pc);
  const { windows, view, pin, target, busy, error, live, send, setLive, setPin, open, stop } = session;
  const voice = useMiniVoice((text, held) => {
    edit(value => [value.trim(), text].filter(Boolean).join("\n"));
    if (held && instant && mode === "guide" && !prompt.trim() && view?.phase === "preview") {
      void send({ kind: "plan", prompt: text, mode: "guide", pin, assist: assist && !!view.model }, true);
    }
  });
  const practice = target === "practice";
  const questionExample = "Wo kann ich die Route als Favorit speichern?";
  const preview = view?.phase === "preview";
  const frozen = !!busy || !!voice.stage;
  const point = view && marker(view, pin);
  const active = modes.find(m => m.id === mode)!;
  const message = voice.stage === "starting" ? "Mikrofon wird geöffnet …" : voice.stage === "recording" ? "Ich höre zu …" :
    voice.stage === "decoding" ? "Erkenne Sprache lokal …" : busy;
  const canStart = preview && !frozen && !!prompt.trim() && (mode !== "drive" || view.frame.target.control);

  useEffect(() => {
    stopReading();
    const hidden = () => { if (document.hidden) onClose(); };
    document.addEventListener("visibilitychange", hidden);
    return () => {
      document.removeEventListener("visibilitychange", hidden);
      if (docked.current) void getBackend().then(b => b.miniDock(false)).catch(() => {});
    };
  }, [onClose]);

  useEffect(() => {
    if (!preview || frozen) return;
    const frame = requestAnimationFrame(() => {
      if (dialog.current?.open && document.activeElement === document.body) picker.current?.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [dialog, preview, frozen]);

  async function togglePin() {
    if (resizing) return;
    setResizing(true);
    setLayoutError("");
    docked.current = true;
    try {
      await (await getBackend()).miniDock(!pinned);
      docked.current = !pinned;
      setPinned(!pinned);
    } catch (e) { setLayoutError(String(e)); }
    finally { setResizing(false); }
  }
  function select(id: string) {
    voice.clearFeedback();
    setHot(null);
    if (id !== target) { setMode("guide"); setInstant(false); }
    void open(id);
  }
  function example(text: string) {
    edit(text);
    field.current?.focus();
  }
  function start() {
    if (!canStart) return;
    voice.clearFeedback();
    setHot(null);
    void send({ kind: "plan", prompt, mode, pin, assist: assist && !!view.model });
  }
  function listen(held = false) {
    if (!mic) return onSettings("voice");
    if (voice.stage) return voice.finish();
    if (!preview || busy) return;
    setLive(false);
    void voice.start(held);
  }

  // Wenn ein Steuerelement während einer Aufnahme deaktiviert wird, kann der
  // Fokus beim Dokument liegen. Kürzel gelten nur im offenen Mini-Dialog.
  const hotkey = useEffectEvent((event: KeyboardEvent) => {
    const modal = dialog.current;
    if (!modal?.open || event.defaultPrevented || event.isComposing || event.repeat) return;
    if (document.activeElement !== document.body && !modal.contains(document.activeElement)) return;
    if (event.ctrlKey && event.key.toLowerCase() === "l") {
      event.preventDefault();
      picker.current?.focus();
    } else if (event.ctrlKey && event.key === "." && point && !preview && !practice && !frozen) {
      event.preventDefault();
      voice.quiet();
      void send({ kind: "point" });
    } else if (event.ctrlKey && event.key === "Enter") {
      event.preventDefault();
      start();
    } else if (event.key === "F8" && preview && mic && !frozen) {
      event.preventDefault();
      listen(true);
    }
  });

  useEffect(() => {
    const key = (event: KeyboardEvent) => hotkey(event);
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);

  return <dialog ref={dialog} className={pinned ? "jmini mini-pinned" : "jmini"} aria-labelledby="mini-title" onCancel={e => { e.preventDefault(); onClose(); }}>
    <header data-tauri-drag-region>
      <Logo/><h2 id="mini-title" data-tauri-drag-region>James <span data-tauri-drag-region>Mini</span></h2>
      <span className="mini-local"><i/> Offline</span>
      <span className="mini-private"><LockKeyhole/> Bleibt auf diesem PC</span>
      <button className="mini-icon mini-pin" aria-label={pinned ? "Große Ansicht" : "Mini anheften"}
        title={pinned ? "Zur vorherigen Fenstergröße" : "Klein und immer im Vordergrund"} aria-pressed={pinned}
        disabled={frozen || resizing} onClick={() => void togglePin()}>{pinned ? <PinOff/> : <Pin/>}</button>
      <button className="mini-icon" aria-label="Mini schließen" title="Schließen (Esc)" onClick={onClose}><X/></button>
    </header>
    <div className="mini-grid">
      <section className="mini-visual" aria-label="Fenstervorschau">
        <div className="mini-row mini-picker">
          <div className="mini-select"><Monitor/>
            <select ref={picker} title="Fenster auswählen (Strg+L)" aria-label="Fenster auswählen" value={target} onChange={e => select(e.target.value)} disabled={frozen}>
              <option value="practice">Atlas · Übungsfenster</option>
              {windows.map(w => <option key={w.id} value={w.id}>{w.title} · {w.program}</option>)}
              {target && !practice && !windows.some(w => w.id === target) && <option value={target}>Fenster nicht mehr in der Liste</option>}
            </select>
          </div>
          <button className="mini-icon" aria-label="Fensterliste aktualisieren" disabled={frozen} title="Fensterliste und Vorschau aktualisieren"
            onClick={() => { void session.list(); if (preview && !practice) void send({ kind: "refresh" }); }}><RefreshCw/></button>
          {!practice && preview && <button className="mini-live" disabled={frozen || !!pin} aria-pressed={live}
            title="Vorschau regelmäßig aktualisieren" onClick={() => setLive(!live)}><i/>Live</button>}
        </div>
        <div className="mini-stage">
          {view ? <div className="mini-picture" style={{ "--ratio": view.frame.width / view.frame.height } as CSSProperties}>
            <img src={view.frame.image} draggable={false} alt={practice ? "Atlas mit Suche und Merken" : "Lokales Bild des ausgewählten Fensters"}
              data-markable={preview && !frozen} onClick={e => {
                if (!preview || frozen) return;
                setLive(false);
                setPin(pinFromClick(view.frame, e.currentTarget.getBoundingClientRect(), e.clientX, e.clientY));
              }}/>
            {point && <i className={"width" in point ? "mini-dot mini-bounds" : "mini-dot"} style={point} aria-hidden="true"/>}
            {view.phase === "choose" && view.spots.map((s, i) => <button key={i} style={marker(view, s) ?? {}}
              className={'mini-spot' + (i === hot ? ' hot' : '')} onMouseEnter={() => setHot(i)} onMouseLeave={() => setHot(null)}
              disabled={frozen} aria-label={`Ziel ${i+1} · ${s.label}`} onClick={() => void send({ kind: "pick", index: i })}>{i+1}</button>)}
          </div> : <div className="mini-empty">{busy ? <LoaderCircle className="mini-spin"/> : <Monitor/>}
            {busy || "Wähle ein Fenster oder lade die Vorschau neu."}</div>}
        </div>
        <div className="mini-row mini-caption">
          {pin ? <><Crosshair/><span>Markierung {pin.x} × {pin.y}</span>
            <button disabled={frozen} onClick={() => setPin(null)}>Entfernen</button></>
            : <><span>{practice ? "Übung · Änderungen sind nur hier sichtbar" : preview ? "Klick ins Bild setzt eine Markierung" : view?.frame.target.title}</span>
              {view && <code>{view.frame.width} × {view.frame.height}</code>}</>}
        </div>
        {!pc && <button onClick={() => onSettings("privacy")}>PC-Zugriff für echte Fenster einrichten</button>}
      </section>
      <section className="mini-panel" aria-label="Mini steuern">
        {view && preview && <>
          <div className="mini-modes" role="group" aria-label="Modus">
            {modes.map(({ id, label, icon: Icon }) => <button key={id} disabled={frozen || (id === "drive" && !view.frame.target.control)}
              aria-pressed={mode === id} onClick={() => setMode(id)}><Icon/>{label}</button>)}
          </div>
          <p className="mini-hint">{active.hint}{!view.frame.target.control && " Für dieses Fenster ist Bedienen gesperrt."}</p>
          <div className="mini-row"><label htmlFor="mini-goal">Was soll ich tun?</label>
            <button className="mini-dictate" aria-pressed={voice.stage === "recording"} onClick={() => listen()}
              disabled={!!busy || voice.stage === "decoding"} title={mic ? "Offline diktieren · F8 halten" : "Mikrofon in den Einstellungen aktivieren"}>
              {voice.stage === "recording" ? <><Square/>Fertig</> : <><Mic/>{mic ? "Diktieren" : "Mikrofon aktivieren"}{mic && <kbd>F8</kbd>}</>}
            </button>
          </div>
          <textarea id="mini-goal" ref={field} value={prompt} maxLength={2000}
            spellCheck={false} autoComplete="off" readOnly={frozen} onChange={e => edit(e.target.value)}
            placeholder={pin ? (mode === "drive" ? "Klicke hier" : "Zeige hier") : practice
              ? mode === "guide" ? questionExample : "Klicke auf Suche, dann tippe Alpen"
              : "Zeige mir die Suche"}/>
          <div className="mini-chips">
            {pin && <button disabled={frozen} onClick={() => example(mode === "drive" ? "Klicke hier" : "Zeige hier")}><Crosshair/>Hier</button>}
            <button disabled={frozen} onClick={() => example("Übersicht")}><ListOrdered/>Übersicht</button>
            <button disabled={frozen} onClick={() => example("Lies den Text")}><ScanText/>Text lesen</button>
            {practice && mode === "guide" && !pin
              ? <button disabled={frozen} title={questionExample} onClick={() => example(questionExample)}><MapPin/>Favoriten</button>
              : <button disabled={frozen} onClick={() => example(practice ? "Klicke auf Suche, dann tippe Alpen" : "Scrolle nach unten")}><Zap/>{practice ? "Suchfolge" : "Scrollen"}</button>}
          </div>
          {mic && mode === "guide" && !prompt.trim() && <label className="mini-instant">
            <input type="checkbox" checked={instant} disabled={frozen} onChange={e => setInstant(e.target.checked)}/>
            Beim Loslassen von F8 direkt zeigen
          </label>}
          <div className="mini-note">{view.model ? <label title={view.model}>
            <input type="checkbox" checked={assist} disabled={frozen} onChange={e => setAssist(e.target.checked)}/>Lokale KI für freie Fragen</label> :
            "Bis zu 12 Schritte. Trenne sie mit „dann“ oder einer neuen Zeile."}</div>
        </>}
        {view && !preview && <>
          <div className="mini-row mini-progress"><h3>{phases[view.phase]}</h3>
            <code>{Math.min(view.index + 1, view.plan.length)} / {view.plan.length}</code>
          </div>
          {view.plan.length > 1 && <ol className="mini-plan">{view.plan.map((name, i) =>
            <li key={i} aria-current={i === view.index ? "step" : undefined}><span>{i+1}</span>{name}</li>)}</ol>}
          <ActionCard view={view}/>
          {view.phase === "choose" && <div className="mini-choices">{view.spots.map((s,i) =>
            <button key={i} disabled={frozen} className={i === hot ? "hot" : ""} onClick={() => void send({ kind: "pick", index: i })}
              onFocus={() => setHot(i)} onBlur={() => setHot(null)} onMouseEnter={() => setHot(i)} onMouseLeave={() => setHot(null)}>
              <b>{i+1}</b><span>{s.label}</span><ChevronRight/></button>)}</div>}
          {view.phase === "probe" && <p className="mini-note">Nur Vorschau. Weitere Ziele werden erst beim jeweiligen Schritt gesucht.</p>}
          {view.phase === "guide" && <p className="mini-note">{practice ? "Für Änderungen in der Übung wähle „Bedienen“." : "Führe den Schritt selbst aus. Mini wartet hier."}</p>}
          {view.phase === "approval" && <p className="mini-note">{view.navigation ? "Du kannst diese Navigation gemeinsam freigeben. Esc oder eigene Eingaben stoppen die Folge." : practice ? "Nur im Übungsfenster." : "Nur dieser Schritt wird freigegeben. Lass Maus und Tastatur kurz los."}</p>}
          {view.executed > 0 && <p className="mini-note">{view.executed} {view.executed === 1 ? "Eingabe" : "Eingaben"} · {practice ? "Übung" : view.frame.target.program}</p>}
          <div className="mini-tools">
            {view.requests > 0 && <span className="mini-note" title={view.model ?? undefined}>
              Lokale KI · {view.requests} {view.requests === 1 ? "Aufruf" : "Aufrufe"}
            </span>}
            {view.navigation && <button disabled={frozen} onClick={e => {
              if (e.detail > 1) return;
              voice.quiet();
              void send({ kind: "navigate" });
            }}><Zap/>Alle {view.plan.length} Navigationsschritte ausführen</button>}
            {point && !practice && <button title="Im Fenster zeigen (Strg+.)" disabled={frozen} onClick={() => { voice.quiet(); void send({ kind: "point" }); }}><Crosshair/>Im Fenster zeigen</button>}
            {view.message && <button disabled={frozen} onClick={() => voice.read(view.message)}><Volume2/>{voice.reading ? "Anhalten" : "Vorlesen"}</button>}
          </div>
        </>}
        {(error || voice.error || layoutError) && <p role="alert">{error || voice.error || layoutError}</p>}
        <div className="mini-bottom">
          {message && <div role="status">{voice.stage === "recording" ? <i/> : <LoaderCircle className="mini-spin"/>}{message}</div>}
          {frozen ? <button onClick={() => { if (voice.stage) voice.cancel(); else stop(); }}><CircleStop/>Abbrechen</button>
            : preview ? <button className="mini-go" title="Starten (Strg+Enter)" disabled={!canStart} onClick={start}>{active.run}<ArrowRight/></button>
            : !view ? <button className="mini-go" onClick={() => select(target)}><RefreshCw/>Vorschau laden</button>
            : <div className="mini-actions">
                <button onClick={() => { if (view.phase === "done") edit(""); select(target); }}><RotateCcw/>
                  {view.phase === "approval" ? "Ablehnen" : view.phase === "done" ? "Neuer Auftrag" : "Ändern"}</button>
                {view.phase === "guide" && <button className="mini-go" onClick={() => { voice.quiet(); void send({ kind: "next" }); }}>Weiter<ArrowRight/></button>}
                {view.phase === "approval" && <button className="mini-go" onClick={e => {
                  if (e.detail > 1) return;
                  voice.quiet();
                  void send({ kind: "approve" });
                }}><Check/>Einmal ausführen</button>}
              </div>}
        </div>
      </section>
    </div>
  </dialog>;
}
