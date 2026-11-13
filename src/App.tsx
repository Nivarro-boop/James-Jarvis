import { useEffect, useState, type FormEvent } from "react";
import { getBackend } from "./backend";
import { Orb } from "./orb/Orb";
import { PanelHost } from "./panels/PanelHost";
import { useStore } from "./store";

const STATE_LABEL: Record<string, string> = {
  idle: "Bereit",
  listening: "Hört zu",
  hearing: "Ich höre dich",
  transcribing: "Verstehe …",
  thinking: "Denkt nach",
  speaking: "Spricht",
};

const STATUS_ICON: Record<string, string> = { running: "◌", done: "✓", error: "!", denied: "✕" };

export function App() {
  const s = useStore();
  const [text, setText] = useState("");

  useEffect(() => {
    void s.init();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const t = text.trim();
    if (!t) return;
    setText("");
    void s.send(t);
  };

  const win = (action: "minimize" | "hide" | "close") => {
    void getBackend().then((b) => b[action]());
  };

  const hasPanels = s.panels.length > 0;

  return (
    <div className="app">
      <header className="titlebar" data-tauri-drag-region>
        <span className="brand" data-tauri-drag-region>JARVIS</span>
        <span className="status" data-tauri-drag-region>{STATE_LABEL[s.state] ?? s.state}</span>
        <div className="win-btns">
          <button className="icon-btn" onClick={() => win("minimize")} aria-label="Minimieren">–</button>
          <button className="icon-btn" onClick={() => win("close")} aria-label="Schließen">×</button>
        </div>
      </header>

      <main className={hasPanels ? "stage with-panels" : "stage"}>
        <div className="core">
          <Orb state={s.state} level={s.micLevel} size={hasPanels ? 200 : 280} />
          <div className="caption">
            {s.userText && <p className="you">{s.userText}</p>}
            {s.assistantText && <p className="jarvis">{s.assistantText}</p>}
            {!s.userText && !s.assistantText && <p className="muted">Sag „Jarvis“ oder schreib unten.</p>}
          </div>
          {s.activities.length > 0 && (
            <ul className="feed" aria-label="Aktivität">
              {s.activities.slice(0, 6).map((a) => (
                <li key={a.id} className={`feed-${a.status}`}>
                  <span className="feed-icon">{STATUS_ICON[a.status] ?? "·"}</span>
                  <span className="feed-label">{a.label}</span>
                  {a.detail && <span className="feed-detail">{a.detail}</span>}
                </li>
              ))}
            </ul>
          )}
        </div>
        <PanelHost />
      </main>

      {s.confirms.map((c) => (
        <div key={c.id} className="confirm" role="alertdialog" aria-label="Bestätigung">
          <div>
            <strong>{c.title}</strong>
            <p className="muted">Soll ich das ausführen? ({c.detail})</p>
          </div>
          <div className="confirm-btns">
            <button onClick={() => void s.answerConfirm(c.id, false)}>Nein</button>
            <button className="primary" onClick={() => void s.answerConfirm(c.id, true)}>Ja</button>
          </div>
        </div>
      ))}

      {s.error && (
        <div className="toast" role="alert" onClick={s.dismissError}>
          {s.error}
        </div>
      )}

      <form className="inputbar" onSubmit={submit}>
        <input
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="Frag Jarvis …"
          aria-label="Nachricht"
          autoFocus
        />
        <button className="primary" type="submit" disabled={!text.trim()}>
          Senden
        </button>
      </form>
    </div>
  );
}
