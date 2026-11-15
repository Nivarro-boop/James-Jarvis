// Verlaufsliste: gespeicherte Gespräche öffnen oder löschen.

import { useEffect, useRef, useState } from "react";
import { getBackend, type ConversationInfo } from "./backend";
import { useStore } from "./store";

/** "2026-11-15 09:12" → "15.11.2026, 09:12" */
function shown(stamp: string): string {
  const match = /^(\d{4})-(\d{2})-(\d{2}) (\d{2}:\d{2})/.exec(stamp);
  return match ? `${match[3]}.${match[2]}.${match[1]}, ${match[4]}` : stamp;
}

export function History({ onClose }: { onClose: () => void }) {
  const dialog = useRef<HTMLElement>(null);
  const [list, setList] = useState<ConversationInfo[] | null>(null);
  const [error, setError] = useState("");
  const [working, setWorking] = useState(false);
  const openConversation = useStore((s) => s.openConversation);
  const saving = useStore((s) => s.settings.save_history !== false);

  const load = async () => {
    try { setList(await (await getBackend()).listConversations()); }
    catch (e) { setError(String(e)); setList([]); }
  };
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    dialog.current?.focus();
    void load();
    return () => previous?.focus();
  }, []);

  const open = async (id: number) => {
    setWorking(true); setError("");
    try { await openConversation(id); onClose(); }
    catch (e) { setError(String(e)); }
    finally { setWorking(false); }
  };
  const remove = async (id: number) => {
    setWorking(true); setError("");
    try { await (await getBackend()).deleteConversation(id); await load(); }
    catch (e) { setError(String(e)); }
    finally { setWorking(false); }
  };

  return (
    <div className="settings-backdrop" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <section
        ref={dialog}
        tabIndex={-1}
        className="settings history"
        role="dialog"
        aria-modal="true"
        aria-labelledby="history-title"
        onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onClose(); } }}
      >
        <div className="settings-heading">
          <div><span className="eyebrow">JARVIS · VERLAUF</span><h2 id="history-title">Gespräche</h2></div>
          <button onClick={onClose} aria-label="Schließen">×</button>
        </div>
        {!saving && <p className="settings-intro">Das Speichern ist ausgeschaltet (Einstellungen → Sicherheit). Neue Gespräche erscheinen hier nicht.</p>}
        <div className="settings-content">
          {list === null && <p className="muted">Lädt …</p>}
          {list?.length === 0 && !error && <p className="muted">Noch keine gespeicherten Gespräche.</p>}
          {list && list.length > 0 && (
            <ul className="history-list">
              {list.map((c) => (
                <li key={c.id}>
                  <button type="button" className="history-open" disabled={working} onClick={() => void open(c.id)}>
                    <span className="history-title">{c.title}</span>
                    <small className="muted">{shown(c.updated)}</small>
                  </button>
                  <button type="button" className="icon-btn" disabled={working} onClick={() => void remove(c.id)} aria-label={`Gespräch löschen: ${c.title}`} title="Löschen">🗑</button>
                </li>
              ))}
            </ul>
          )}
        </div>
        {error && <p className="settings-error" role="alert">{error}</p>}
      </section>
    </div>
  );
}
