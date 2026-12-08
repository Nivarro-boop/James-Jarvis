import { useEffect, useState } from "react";
import { MessagesSquare, Search, Sparkles, Trash2, UserRound, X } from "lucide-react";
import { getBackend, type MemoryOverview } from "./backend";
import { useWorkspaceDialog } from "./workspaceDialog";
import { episodeLines } from "./memoryLogic";
import "./history.css";

const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);

/**
 * Gedächtnis: was James dauerhaft über den Nutzer weiß, worüber zuletzt gesprochen wurde
 * und welche Abläufe er selbst gelernt hat. James merkt sich alles selbst; hier lässt es sich
 * durchsuchen, ansehen und vergessen.
 */
export function Memory({ onClose, onPrivacy }: { onClose: () => void; onPrivacy: () => void }) {
  const dialog = useWorkspaceDialog();
  const [data, setData] = useState<MemoryOverview | null>(null);
  const [error, setError] = useState("");
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);

  const load = async () => {
    try { setData(await (await getBackend()).memoryOverview()); }
    catch (e) { setError(messageOf(e)); }
  };
  useEffect(() => { void load(); }, []);

  const act = async (work: () => Promise<unknown>) => {
    setBusy(true); setError("");
    try { await work(); await load(); return true; }
    catch (e) { setError(messageOf(e)); return false; }
    finally { setBusy(false); }
  };
  // Suche über alles: Wörter dürfen in beliebiger Reihenfolge vorkommen, Groß/klein egal.
  const words = query.toLocaleLowerCase("de").split(/\s+/).filter(Boolean);
  const matches = (...texts: string[]) => {
    const haystack = texts.join(" ").toLocaleLowerCase("de");
    return words.every(word => haystack.includes(word));
  };
  const facts = (data?.facts ?? []).filter(f => matches(f.fact, f.created));
  const episodes = (data?.episodes ?? []).filter(e => matches(e.summary, e.updated));
  const skills = (data?.skills ?? []).filter(s => matches(s.name, s.use_when));
  const nothing = words.length > 0 && facts.length + episodes.length + skills.length === 0;

  return <dialog ref={dialog} className="settings history memory" aria-labelledby="memory-title"
    onCancel={event => { event.preventDefault(); if (query) setQuery(""); else onClose(); }}>
    <div className="settings-heading">
      <h2 id="memory-title">Gedächtnis</h2>
      <button type="button" className="icon-btn" onClick={onClose} aria-label="Schließen"><X /></button>
    </div>
    <div className="settings-scroll memory-scroll">
      {error && <p className="error" role="alert">{error}</p>}
      {data && !data.enabled && <div className="setting-card memory-off">
        <p>Das Gedächtnis ist ausgeschaltet. James merkt sich nichts und sieht die Einträge unten nicht.</p>
        <button type="button" className="primary" onClick={onPrivacy}>Gedächtnis einschalten</button>
      </div>}
      {!data && !error && <p role="status" className="muted">Gedächtnis wird geladen …</p>}

      {data && <>
        <label className="memory-search">
          <Search aria-hidden="true" />
          <input type="search" value={query} onChange={event => setQuery(event.target.value)}
            placeholder="Im Gedächtnis suchen …" aria-label="Im Gedächtnis suchen" autoFocus />
        </label>
        {nothing && <p className="memory-empty" role="status">Nichts gefunden für „{query.trim()}“.</p>}
        {!nothing && <>
        <section className="models-section" aria-labelledby="facts-title">
          <h3 id="facts-title"><UserRound aria-hidden="true" /> Über dich <small>{data.facts.length} von {data.max_facts}</small></h3>
          <p className="muted">Das merkt sich James selbst aus euren Gesprächen und nutzt es in jedem Gespräch.</p>
          {facts.length === 0 ? <p className="memory-empty">{words.length ? "Kein Treffer." : "Noch nichts gemerkt."}</p>
            : <ul className="memory-facts">{[...facts].reverse().map(f => <li key={f.id}>
              <span className="memory-fact">{f.fact}<small>{f.created}</small></span>
              <button type="button" className="icon-btn" disabled={busy} onClick={() => void act(async () => (await getBackend()).deleteMemory(f.id))} aria-label={`„${f.fact}“ vergessen`} title="Vergessen"><Trash2 /></button>
            </li>)}</ul>}
        </section>

        <section className="models-section" aria-labelledby="episodes-title">
          <h3 id="episodes-title"><MessagesSquare aria-hidden="true" /> Frühere Gespräche <small>{episodes.length}</small>
            {episodes.length > 0 && <button type="button" className="link-btn memory-clear" disabled={busy}
              onClick={() => void act(async () => (await getBackend()).clearEpisodes())}>Alle vergessen</button>}</h3>
          <p className="muted">
            {data.episodes_enabled
              ? "Nach jeder Antwort fasst James das Gespräch kurz zusammen. Im nächsten Gespräch weiß er so noch, worüber ihr zuletzt geredet habt."
              : "Aus: Dafür müssen Gedächtnis und „Gespräche lokal speichern“ eingeschaltet sein."}
          </p>
          {episodes.length === 0 ? <p className="memory-empty">{words.length ? "Kein Treffer." : "Noch keine früheren Gespräche gemerkt."}</p>
            : <ul className="memory-episodes">{episodes.map(e => <li key={e.id}>
              <div className="memory-episode-head">
                <time>{e.updated}</time>
                <button type="button" className="icon-btn" disabled={busy} onClick={() => void act(async () => (await getBackend()).deleteEpisode(e.id))} aria-label={`Gespräch vom ${e.updated} vergessen`} title="Vergessen"><Trash2 /></button>
              </div>
              <ul className="memory-lines">{episodeLines(e.summary).map((line, index) => <li key={index}>
                <span className="memory-q">{line.question}</span>
                {line.answer && <span className="memory-a">{line.answer}</span>}
              </li>)}</ul>
            </li>)}</ul>}
        </section>

        <section className="models-section" aria-labelledby="skills-title">
          <h3 id="skills-title"><Sparkles aria-hidden="true" /> Gelernte Abläufe <small>{skills.length}</small></h3>
          <p className="muted">Fähigkeiten, die James nach Aufgaben mit mehreren Schritten selbst gelernt hat.</p>
          {skills.length === 0 ? <p className="memory-empty">{words.length ? "Kein Treffer." : "Noch nichts gelernt."}</p>
            : <ul className="memory-facts">{skills.map(s => <li key={s.id}>
              <span className="memory-fact"><strong>{s.name}</strong>{s.use_when}<small>{s.uses === 1 ? "einmal genutzt" : `${s.uses}× genutzt`}</small></span>
              <button type="button" className="icon-btn" disabled={busy} onClick={() => void act(async () => (await getBackend()).deleteSkill(s.id))} aria-label={`„${s.name}“ vergessen`} title="Vergessen"><Trash2 /></button>
            </li>)}</ul>}
        </section>
        </>}
        <p className="muted memory-privacy">Gespeichert in deinem Benutzerprofil auf diesem PC. Einträge über dich gehen mit jeder Anfrage an den gewählten KI-Anbieter.</p>
      </>}
    </div>
  </dialog>;
}
