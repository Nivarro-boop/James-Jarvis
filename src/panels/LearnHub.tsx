import { useState } from "react";
import { BookOpen, FileUp, Flame, GraduationCap, Layers, Lightbulb, ListChecks, Plus, Target, Timer } from "lucide-react";
import { getBackend } from "../backend";
import { useStore } from "../store";
import { accuracy, streakText, weakText, type StudyStats } from "../learnLogic";
import { levels, parseCards, studyPrompt, type Level } from "../studyOptions";
import { track } from "../telemetry";
import { openFlashcards, openPractice, updateStudyStats } from "./learnActions";

const message = (error: unknown) => error instanceof Error ? error.message : String(error);
const cardCount = (n: number) => n === 1 ? "1 Karte" : `${n} Karten`;

function CardEditor({ stats, onSaved }: { stats: StudyStats; onSaved: (deck: string) => void }) {
  const [deck, setDeck] = useState("");
  const [front, setFront] = useState("");
  const [back, setBack] = useState("");
  const [paste, setPaste] = useState(false);
  const [lines, setLines] = useState("");
  const [note, setNote] = useState("");
  const [failed, setFailed] = useState(false);
  const [saving, setSaving] = useState(false);
  const { cards, error } = paste ? parseCards(lines) : {
    cards: front.trim() && back.trim() ? [{ front, back }] : [], error: "",
  };
  const ready = deck.trim() && cards.length && !saving;
  const save = async () => {
    if (!ready) return;
    setSaving(true);
    setFailed(false);
    try {
      const result = await (await getBackend()).flashcardsCreate(deck, cards);
      updateStudyStats(result.stats);
      setDeck(result.deck);
      onSaved(result.deck);
      setNote(`${cardCount(result.added)} gespeichert.${result.known ? ` ${result.known} bereits vorhanden.` : ""}`);
      if (result.added && !result.known) {
        if (paste) setLines("");
        else { setFront(""); setBack(""); }
      }
    } catch (e) { setFailed(true); setNote(message(e)); }
    finally { setSaving(false); }
  };
  return <details className="learn-block learn-fold">
    <summary><Plus aria-hidden="true" />Eigene Karten erstellen</summary>
    <form className="learn-editor" onSubmit={e => { e.preventDefault(); void save(); }} onChange={() => setNote("")}>
      <label>Stapelname<input list="learn-decks" maxLength={60} value={deck} placeholder="Neu oder vorhanden" required disabled={saving} onChange={e => setDeck(e.target.value)} /></label>
      <datalist id="learn-decks">{stats.decks.map(d => <option key={d.deck} value={d.deck} />)}</datalist>
      <label className="learn-check"><input type="checkbox" checked={paste} disabled={saving} onChange={e => setPaste(e.target.checked)} />Mehrere Karten einfügen</label>
      {paste ? <>
        <label>Kartenliste<textarea rows={4} maxLength={27000} placeholder={"hola;hallo\ngracias;danke"} value={lines} disabled={saving} onChange={e => setLines(e.target.value)} /></label>
        <p className="muted">Bis zu 20 Zeilen. Frage und Antwort mit Semikolon oder Tab trennen. Du kannst zwei Spalten aus einer Tabelle einfügen.</p>
        {error && <p role="alert">{error}</p>}
      </> : <>
        <label>Frage<input maxLength={300} value={front} required disabled={saving} onChange={e => setFront(e.target.value)} /></label>
        <label>Antwort<textarea rows={2} maxLength={1000} value={back} required disabled={saving} onChange={e => setBack(e.target.value)} /></label>
      </>}
      <button className="primary" type="submit" disabled={!ready}>{saving ? "Speichert …" : paste ? (cards.length ? `${cardCount(cards.length)} speichern` : "Karten speichern") : "Karte speichern"}</button>
      {note && <p role={failed ? "alert" : "status"}>{note}</p>}
    </form>
  </details>;
}

function TimerOptions() {
  const existing = useStore(s => s.panels.find(p => p.kind === "study_timer"));
  const [rounds, setRounds] = useState(2);
  return <details className="learn-block learn-fold">
    <summary><Timer aria-hidden="true" />Lern-Timer</summary>
    {existing ? <button type="button" onClick={() => useStore.getState().focusPanel(existing.id)}>Zum Timer</button> :
      <form className="study-fields" onSubmit={e => {
        e.preventDefault();
        const fields = new FormData(e.currentTarget);
        useStore.getState().openPanel("study_timer", "Lern-Timer", {
          minutes: Number(fields.get("minutes")), rounds, break_minutes: Number(fields.get("pause")),
        });
      }}>
        <label>Fokus (min)<input name="minutes" type="number" min={1} max={180} defaultValue={25} required /></label>
        <label>Pause (min)<input name="pause" type="number" min={0} max={60} defaultValue={5} disabled={rounds === 1} required /></label>
        <label>Runden<select value={rounds} onChange={e => setRounds(Number(e.target.value))}>{[1,2,3,4,5,6,7,8].map(n => <option key={n}>{n}</option>)}</select></label>
        <button type="submit" className="primary">Timer starten</button>
      </form>}
  </details>;
}

export function LearnHub({ initial }: { initial: unknown }) {
  const { stats, note } = (initial ?? {}) as { stats?: StudyStats | null; note?: string };
  const [topic, setTopic] = useState("");
  const [level, setLevel] = useState<Level>("basics");
  const [count, setCount] = useState(5);
  const [selection, select] = useState("");
  const [limit, setLimit] = useState(10);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const busy = useStore(s => !s.ready || s.submitting || s.state === "thinking" || s.confirms.length > 0);
  const demo = useStore(s => s.settings.provider === "mock");
  const ready = topic.trim().length >= 2 && !busy;
  const send = (quiz: boolean) => {
    if (!ready) return;
    track(quiz ? "learn:quiz_start" : "learn:explain_start");
    void useStore.getState().send(studyPrompt(topic, level, count, quiz)).catch(() => {});
  };
  const selected = stats?.decks.find(d => d.deck === selection);
  const deck = selected?.deck ?? "";
  const available = selected ?? stats;
  const rate = stats && accuracy(stats);
  const launch = async (mode: "due" | "weak" | "practice" | "quiz") => {
    setLoading(true);
    setError("");
    try {
      if (mode === "practice" || mode === "quiz") await openPractice(deck, limit, mode === "quiz");
      else await openFlashcards(deck, mode === "weak", limit);
    } catch (e) { setError(message(e)); }
    finally { setLoading(false); }
  };
  return <div className="learn-hub">
    {stats && available && stats.total > 0 && <section className="learn-block">
      <h3><GraduationCap aria-hidden="true" />Üben</h3>
      <div className="learn-stats">
        <span className={stats.streak > 0 ? "learn-chip hot" : "learn-chip"}><Flame />{streakText(stats.streak)}</span>
        <span className="learn-chip"><Target />{stats.reviewed_today} heute{rate != null ? ` · ${rate} % richtig` : ""}</span>
      </div>
      <div className="study-fields">
        <label>Stapel<select value={deck} onChange={e => { select(e.target.value); setError(""); }}>
          <option value="">Alle Stapel ({stats.total})</option>
          {stats.decks.map(d => <option key={d.deck} value={d.deck}>{d.deck} ({d.total})</option>)}
        </select></label>
        <label>Pro Runde<select value={limit} onChange={e => setLimit(Number(e.target.value))}>
          {[5, 10, 15, 30].map(n => <option key={n} value={n}>Bis zu {n}</option>)}
        </select></label>
      </div>
      <div className="learn-practice">
        <button type="button" className={available.due ? "primary" : ""} disabled={loading || !available.due} onClick={() => void launch("due")}>
          <Layers aria-hidden="true" />{available.due ? `${available.due} fällig` : "Alles erledigt"}</button>
        <button type="button" disabled={loading || !available.weak} onClick={() => void launch("weak")}><Target aria-hidden="true" />{weakText(available.weak ?? 0)}</button>
      </div>
      <p className="muted">Ohne Änderung am Lernplan</p>
      <div className="learn-practice">
        <button type="button" disabled={loading} onClick={() => void launch("practice")}><BookOpen aria-hidden="true" />Frei üben</button>
        <button type="button" disabled={loading || available.total < 2} onClick={() => void launch("quiz")}><ListChecks aria-hidden="true" />Kartenquiz</button>
      </div>
      {available.total < 2 && <p className="muted">Für ein Kartenquiz brauchst du zwei verschiedene Antworten im selben Stapel.</p>}
      {error && <p role="alert">{error}</p>}
    </section>}
    <section className="learn-block">
      <h3><Lightbulb aria-hidden="true" />Thema verstehen</h3>
      <p className="muted">{demo ? "Die Demo zeigt feste Beispiele für Erklärung und Quiz." : "James erklärt mit Beispielen. Fehler aus Verständnisfragen und Quiz werden als Schwächen gespeichert."}</p>
      <form className="learn-editor" onSubmit={e => { e.preventDefault(); send(false); }}>
        <input value={topic} onChange={e => setTopic(e.target.value)} maxLength={100} placeholder="z. B. Bruchrechnen, Photosynthese" aria-label="Thema" />
        <div className="study-fields">
          <label>Niveau<select value={level} onChange={e => setLevel(e.target.value as Level)}>
            {Object.entries(levels).map(([v, text]) => <option key={v} value={v}>{text}</option>)}
          </select></label>
          <label>Quizfragen<select value={count} onChange={e => setCount(Number(e.target.value))}>
            {[3,5,10,15].map(n => <option key={n}>{n}</option>)}
          </select></label>
        </div>
        <div className="learn-practice">
          <button type="submit" className="primary" disabled={!ready}>Erklären</button>
          <button type="button" disabled={!ready} onClick={() => send(true)}><ListChecks aria-hidden="true" />Quiz</button>
        </div>
      </form>
    </section>
    {stats ? <>
      <CardEditor stats={stats} onSaved={name => { select(name); setError(""); }} />
      <section className="learn-block">
        <h3><FileUp aria-hidden="true" />Lernkarten aus Dateien</h3>
        <p className="muted">{demo ? "In der Demo kannst du Dateien einlesen. Zum Erstellen der Karten brauchst du eine aktive KI." : "Wähle PDF, Word, Folien oder Notizen. James bereitet die Karten zur Freigabe vor."}</p>
        <button type="button" disabled={busy} onClick={() => { track("learn:file_cards_start"); window.dispatchEvent(new Event("james:learn-files")); }}>
          <FileUp aria-hidden="true" />Dateien wählen</button>
      </section>
    </> : <p className="muted">{note || "Lernkarten sind gerade nicht verfügbar."}</p>}
    <TimerOptions />
  </div>;
}
