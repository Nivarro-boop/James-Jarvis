import { X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { getBackend, type ConversationInfo } from "./backend";
import { useStore } from "./store";
import { useWorkspaceDialog } from "./workspaceDialog";
import "./history.css";

function shown(stamp: string): string {
  const match = /^(\d{4})-(\d{2})-(\d{2}) (\d{2}:\d{2})/.exec(stamp);
  return match ? `${match[3]}.${match[2]}.${match[1]}, ${match[4]}` : stamp;
}

export function History({ onClose }: { onClose: () => void }) {
  const dialog = useWorkspaceDialog();
  const search = useRef<HTMLInputElement>(null);
  const deleteTrigger = useRef<HTMLButtonElement | null>(null);
  const cancelDelete = useRef<HTMLButtonElement>(null);
  const [list, setList] = useState<ConversationInfo[] | null>(null);
  const [query, setQuery] = useState("");
  const [pending, setPending] = useState<ConversationInfo | null>(null);
  const [error, setError] = useState("");
  const [working, setWorking] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const openConversation = useStore((s) => s.openConversation);
  const saving = useStore((s) => s.settings.save_history !== false);
  const answering = useStore((s) => s.submitting || s.state === "thinking");

  useEffect(() => {
    let active = true;
    setList(null);
    setError("");
    void getBackend().then((backend) => backend.listConversations()).then(
      (rows) => { if (active) setList(rows); },
      (reason) => { if (active) setError(String(reason)); },
    );
    return () => { active = false; };
  }, [attempt, answering]);

  useEffect(() => {
    if (pending) cancelDelete.current?.focus();
    else if (deleteTrigger.current?.isConnected) deleteTrigger.current.focus();
    else search.current?.focus();
  }, [pending]);

  function dismiss() {
    if (working) return;
    if (pending) {
      setError("");
      setPending(null);
    } else onClose();
  }

  async function open(id: number) {
    setWorking(true);
    setError("");
    try {
      await openConversation(id);
      onClose();
    } catch (reason) {
      setError(String(reason));
    } finally {
      setWorking(false);
    }
  }

  async function remove() {
    if (!pending || working) return;
    setWorking(true);
    setError("");
    try {
      await (await getBackend()).deleteConversation(pending.id);
      setList((rows) => rows?.filter((row) => row.id !== pending.id) ?? null);
      setPending(null);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setWorking(false);
    }
  }

  const terms = query.normalize().trim().toLocaleLowerCase("de").split(/\s+/);
  const matches = list?.filter((row) => {
    const item = `${row.title} ${shown(row.updated)} ${row.updated}`.normalize().toLocaleLowerCase("de");
    return terms.every((term) => item.includes(term));
  }) ?? [];

  return (
    <dialog
      ref={dialog}
      className="settings history"
      aria-labelledby="history-title"
      aria-describedby={pending ? "history-delete-title" : undefined}
      onCancel={(e) => { e.preventDefault(); dismiss(); }}
      onPointerDown={(e) => {
        if (e.target !== e.currentTarget) return;
        const rect = e.currentTarget.getBoundingClientRect();
        if (e.clientX < rect.left || e.clientX > rect.right || e.clientY < rect.top || e.clientY > rect.bottom) dismiss();
      }}
    >
      <div className="settings-heading">
        <h2 id="history-title">{pending ? "Gespräch löschen?" : "Gespeicherte Gespräche"}</h2>
        <button type="button" className="icon-btn" disabled={working} onClick={dismiss} aria-label={pending ? "Abbrechen" : "Schließen"}><X aria-hidden="true" /></button>
      </div>

      {pending && <>
        <p id="history-delete-title">„{pending.title}“ wird mit allen Nachrichten dauerhaft gelöscht.</p>
        <div className="history-actions">
          <button ref={cancelDelete} type="button" disabled={working} onClick={dismiss}>Behalten</button>
          <button type="button" className="history-delete" disabled={working || answering} onClick={() => void remove()}>Endgültig löschen</button>
        </div>
      </>}

      <div className="history-browser" hidden={!!pending}>
        {!saving && <p className="settings-intro">Aktiviere das Speichern unter Einstellungen → Erweitert → Datenschutz und Gedächtnis.</p>}
        <input
          ref={search}
          type="search"
          aria-label="Gespräche nach Titel oder Datum durchsuchen"
          placeholder="Titel oder Datum suchen"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return;
            if (e.key === "Escape") {
              e.preventDefault();
              if (query) setQuery("");
              else dismiss();
            } else if (e.key === "Enter" && !e.repeat && query.trim() && matches.length === 1 && !working && !answering) {
              e.preventDefault();
              void open(matches[0].id);
            }
          }}
        />
        {answering && <p className="settings-intro">Sobald die laufende Antwort fertig ist, kannst du Gespräche öffnen und löschen.</p>}
        <p className="history-count" role="status">
          {list === null ? (error ? "" : "Verlauf wird geladen …")
            : list.length === 0 ? "Noch keine gespeicherten Gespräche."
            : matches.length === 0 ? "Kein passendes Gespräch gefunden."
            : query.trim() ? `${matches.length} von ${list.length} gefunden${matches.length === 1 && !answering && !working ? " · Mit Enter öffnen" : ""}`
            : `${list.length} ${list.length === 1 ? "Gespräch" : "Gespräche"}`}
        </p>
        {matches.length > 0 && <ul className="history-list" aria-label="Gespräche">
          {matches.map((row) => (
            <li key={row.id}>
              <button type="button" className="history-open" disabled={working || answering} onClick={() => void open(row.id)}>
                <span className="history-title">{row.title}</span>
                <small className="muted">{shown(row.updated)}</small>
              </button>
              <button
                type="button"
                className="history-remove"
                disabled={working || answering}
                aria-label={`Gespräch löschen: ${row.title}`}
                onClick={(e) => {
                  deleteTrigger.current = e.currentTarget;
                  setError("");
                  setPending(row);
                }}
              >Löschen</button>
            </li>
          ))}
        </ul>}
      </div>

      {error && <div className="history-error">
        <p className="settings-error" role="alert">{error}</p>
        {list === null && <button type="button" onClick={() => { setError(""); setAttempt((prev) => prev + 1); }}>Erneut laden</button>}
      </div>}
    </dialog>
  );
}
