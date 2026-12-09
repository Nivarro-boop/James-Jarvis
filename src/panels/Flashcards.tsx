// Lernkarten abfragen: umdrehen (Leertaste oder Klick), bewerten (1–4). „Nochmal“ schiebt die Karte ans Ende der Runde.

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Flame, GraduationCap, Layers, RotateCcw, Target } from "lucide-react";
import { getBackend } from "../backend";
import { useStore } from "../store";
import { GRADES, accuracy, normalizeSession, requeue, streakText, weakText, type Flashcard, type Grade, type StudyStats } from "../learnLogic";
import { track } from "../telemetry";

export function FlashcardsPanel({ initial }: { initial: unknown }) {
  const start = normalizeSession(initial);
  const [deck, setDeck] = useState(start.deck);
  const [mode, setMode] = useState(start.mode);
  const [queue, setQueue] = useState<Flashcard[]>(start.cards);
  const [stats, setStats] = useState<StudyStats>(start.stats);
  const [flipped, setFlipped] = useState(false);
  const [busy, setBusy] = useState(false);
  const [reviewed, setReviewed] = useState(0);
  const [feedback, setFeedback] = useState<{ grade: Grade; text: string } | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const current = queue[0];

  // Tastatur gleich bereit, wenn das Panel aufgeht, ohne den Fokus aus dem Eingabefeld zu stehlen.
  useEffect(() => {
    if (!(document.activeElement instanceof HTMLTextAreaElement || document.activeElement instanceof HTMLInputElement)) root.current?.focus({ preventScroll: true });
  }, []);

  const fail = (error: unknown) => useStore.setState({ error: error instanceof Error ? error.message : String(error) });

  const grade = async (value: Grade) => {
    if (!current || !flipped || busy) return;
    setBusy(true);
    try {
      const result = await (await getBackend()).flashcardsGrade(current.id, value);
      setStats(result.stats);
      setQueue(q => requeue(q, value));
      setReviewed(n => n + 1);
      if (reviewed === 0) track("learn:cards_graded");
      setFeedback({ grade: value, text: value === "again" ? "Kommt gleich nochmal" : `Wieder ${result.card.next ?? "später"}` });
      setFlipped(false);
    } catch (error) { fail(error); } finally { setBusy(false); }
  };

  const open = async (name: string, weak = false) => {
    try {
      const session = normalizeSession(await (await getBackend()).flashcardsSession(name, weak));
      if (weak) track("learn:weak_practice");
      setDeck(session.deck);
      setMode(session.mode);
      setQueue(session.cards);
      setStats(session.stats);
      setReviewed(0);
      setFeedback(null);
      setFlipped(false);
      root.current?.focus({ preventScroll: true });
    } catch (error) { fail(error); }
  };

  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.ctrlKey || e.altKey || e.metaKey || !current) return;
    if (e.key === " " || e.key === "Enter") {
      if ((e.target as HTMLElement).closest("button") && e.target !== root.current) return;
      e.preventDefault();
      e.stopPropagation();
      setFlipped(f => !f);
      return;
    }
    const choice = GRADES.find(g => g.key === e.key);
    if (choice && flipped) {
      e.preventDefault();
      e.stopPropagation();
      void grade(choice.grade);
    }
  };

  const total = reviewed + queue.length;
  const rate = accuracy(stats);
  return <div className="learn" ref={root} tabIndex={0} onKeyDown={onKey} aria-label="Lernkarten abfragen">
    <div className="learn-stats">
      <span className={stats.streak > 0 ? "learn-chip hot" : "learn-chip"} title="Lernserie"><Flame />{streakText(stats.streak)}</span>
      <span className="learn-chip" title="Heute wiederholt"><Layers />{stats.reviewed_today} heute</span>
      {rate !== null && <span className="learn-chip" title="Heute richtig"><Target />{rate} %</span>}
      {stats.weak > 0 && mode !== "weak" && <button type="button" className="learn-chip weak" title="Karten und Fragen, die du zuletzt falsch hattest" onClick={() => void open("", true)}>
        <Target />{weakText(stats.weak)} üben</button>}
    </div>
    {current ? <>
      <div className="learn-progress" role="progressbar" aria-valuemin={0} aria-valuemax={total} aria-valuenow={reviewed}>
        <i style={{ width: `${total ? (reviewed / total) * 100 : 0}%` }} />
      </div>
      <p className="panel-note">{mode === "weak" ? "Schwächen" : deck || current.deck}{mode === "weak" && current.deck ? ` · ${current.deck}` : ""} · noch {queue.length} {queue.length === 1 ? "Karte" : "Karten"}{current.fresh ? " · neu" : ""}</p>
      <button type="button" key={current.id + ":" + reviewed} className={flipped ? "flashcard flipped" : "flashcard"} onClick={() => setFlipped(f => !f)}
        aria-label={flipped ? `Antwort: ${current.back}` : `Frage: ${current.front}. Zum Umdrehen klicken.`}>
        <span className="flashcard-inner">
          <span className="flashcard-face front"><small>Frage</small><strong>{current.front}</strong><em>Leertaste oder Klick zum Umdrehen</em></span>
          <span className="flashcard-face back"><small>Antwort</small><strong>{current.back}</strong><em>{current.front}</em></span>
        </span>
      </button>
      {flipped ? <div className="grade-row">
        {GRADES.map(g => <button type="button" key={g.grade} className={`grade grade-${g.grade}`} disabled={busy} title={g.hint} onClick={() => void grade(g.grade)}>
          <span>{g.label}</span><kbd>{g.key}</kbd>
        </button>)}
      </div> : <p className="learn-hint">Erst selbst überlegen, dann umdrehen.</p>}
      {feedback && <p key={reviewed} className={`learn-feedback grade-${feedback.grade}`} aria-live="polite">{feedback.text}</p>}
    </> : <div className="learn-done">
      {stats.total === 0 ? <>
        <GraduationCap className="learn-hero" />
        <h3>Noch keine Lernkarten</h3>
        <p className="muted">Sag zum Beispiel: „Mach mir zehn Lernkarten zum Spanisch-Grundwortschatz.“</p>
      </> : <>
        <div className="learn-burst" aria-hidden="true">{reviewed > 0 ? "🎉" : "✨"}</div>
        <h3>{reviewed > 0 ? `${reviewed} ${reviewed === 1 ? "Karte" : "Karten"} wiederholt` : mode === "weak" ? "Keine Schwächen offen" : "Alles erledigt"}</h3>
        <p className="muted">{mode === "weak" ? (stats.weak > 0 ? `Noch ${weakText(stats.weak)} – richtig beantwortet verschwinden sie nach und nach.` : "Alles, was du zuletzt falsch hattest, sitzt jetzt.")
          : stats.due > 0 ? `In anderen Stapeln sind noch ${stats.due} fällig.` : "Heute ist nichts mehr fällig. Morgen geht es weiter."}</p>
      </>}
      {stats.decks.length > 0 && <ul className="deck-list">
        {stats.decks.map(d => <li key={d.deck}>
          <span><strong>{d.deck}</strong><small className="muted">{d.total} Karten{d.fresh ? ` · ${d.fresh} neu` : ""}{d.weak ? ` · ${weakText(d.weak)}` : ""}</small></span>
          {d.due > 0 ? <button type="button" className="chip" onClick={() => void open(d.deck)}>{d.due} lernen</button>
            : <span className="deck-ok" title="Nichts fällig">✓</span>}
        </li>)}
      </ul>}
      <div className="learn-practice">
        {stats.due > 0 && (mode === "weak" || stats.decks.filter(d => d.due > 0).length > 1) && <button type="button" className="primary" onClick={() => void open("")}><RotateCcw />Alle fälligen lernen</button>}
        {stats.weak > 0 && <button type="button" onClick={() => void open("", true)}><Target />{weakText(stats.weak)} üben</button>}
      </div>
    </div>}
  </div>;
}
