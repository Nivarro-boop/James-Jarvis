// Lernkarten abfragen: umdrehen (Leertaste oder Klick), bewerten (1–4). „Nochmal“ schiebt die Karte ans Ende der Runde.

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Flame, GraduationCap, Layers, RotateCcw, Target } from "lucide-react";
import { getBackend } from "../backend";
import { useStore } from "../store";
import { GRADES, accuracy, normalizeSession, requeue, streakText, weakText, type Flashcard, type Grade, type StudyStats } from "../learnLogic";
import { openFlashcards, openPractice, updateStudyStats } from "./learnActions";
import { track } from "../telemetry";

export function FlashcardsPanel({ initial }: { initial: unknown }) {
  const [{ deck, mode, cards, stats: initialStats }] = useState(() => normalizeSession(initial));
  const limit = (initial as { limit?: number } | null)?.limit ?? 30;
  const practice = mode === "practice";
  const choices = practice ? GRADES.filter(g => g.grade === "again" || g.grade === "good") : GRADES;
  const [queue, setQueue] = useState<Flashcard[]>(cards);
  const [stats, setStats] = useState<StudyStats>(initialStats);
  const [flipped, setFlipped] = useState(false);
  const [busy, setBusy] = useState(false);
  const [reviewed, setReviewed] = useState(0);
  const [feedback, setFeedback] = useState<{ grade: Grade; text: string } | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const current = queue[0];

  // Tastatur gleich bereit, wenn das Panel aufgeht, ohne den Fokus aus dem Eingabefeld zu stehlen.
  useEffect(() => {
    if (!document.activeElement?.matches("textarea, input, select")) root.current?.focus({ preventScroll: true });
  }, []);

  const fail = (error: unknown) => useStore.setState({ error: error instanceof Error ? error.message : String(error) });

  const grade = async (value: Grade) => {
    if (!current || !flipped || busy) return;
    setBusy(true);
    try {
      const result = practice ? null : await (await getBackend()).flashcardsGrade(current.id, value);
      if (result) {
        setStats(result.stats);
        updateStudyStats(result.stats);
      }
      setQueue(q => requeue(result ? [result.card, ...q.slice(1)] : q, value));
      setReviewed(n => n + 1);
      if (reviewed === 0 && !practice) track("learn:cards_graded");
      setFeedback({ grade: value, text: value === "again" ? "Kommt gleich nochmal" : result ? `Wieder ${result.card.next ?? "später"}` : "Gewusst" });
      setFlipped(false);
      if (!document.activeElement?.matches("textarea, input, select")) root.current?.focus();
    } catch (error) { fail(error); } finally { setBusy(false); }
  };

  const open = (name: string, weak = false) => openFlashcards(name, weak, limit);

  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (busy || e.repeat || e.ctrlKey || e.altKey || e.metaKey || !current) return;
    if (e.key === " " || e.key === "Enter") {
      if ((e.target as HTMLElement).closest("button") && e.target !== root.current) return;
      e.preventDefault();
      e.stopPropagation();
      setFlipped(f => !f);
      return;
    }
    const choice = choices.find(g => g.key === e.key);
    if (choice && flipped) {
      e.preventDefault();
      e.stopPropagation();
      void grade(choice.grade);
    }
  };

  const total = cards.length;
  const completed = total - queue.length;
  const remaining = deck ? stats.decks.find(d => d.deck === deck) : stats;
  const rate = accuracy(stats);
  return <div className="learn" ref={root} tabIndex={0} onKeyDown={onKey} aria-label="Lernkarten abfragen">
    {practice ? <p className="panel-note">Freie Runde · Dein Lernplan bleibt unverändert.</p> : <div className="learn-stats">
      <span className={stats.streak > 0 ? "learn-chip hot" : "learn-chip"} title="Lernserie"><Flame />{streakText(stats.streak)}</span>
      <span className="learn-chip" title="Heute wiederholt"><Layers />{stats.reviewed_today} heute</span>
      {rate !== null && <span className="learn-chip" title="Heute richtig"><Target />{rate} %</span>}
      {stats.weak > 0 && !busy && mode !== "weak" && <button type="button" className="learn-chip weak" title="Karten und Fragen, die du zuletzt falsch hattest" onClick={() => void open("", true)}>
        <Target />{weakText(stats.weak)} üben</button>}
    </div>}
    {current ? <>
      <div className="learn-progress" role="progressbar" aria-valuemin={0} aria-valuemax={total} aria-label="Abgeschlossene Karten" aria-valuenow={completed}>
        <i style={{ width: `${total ? (completed / total) * 100 : 0}%` }} />
      </div>
      <p className="panel-note">{mode === "weak" ? "Schwächen" : deck || current.deck}{mode === "weak" && current.deck ? ` · ${current.deck}` : ""} · noch {queue.length} {queue.length === 1 ? "Karte" : "Karten"}{current.fresh ? " · neu" : ""}</p>
      <button type="button" disabled={busy} key={current.id + ":" + reviewed} className={flipped ? "flashcard flipped" : "flashcard"} onClick={() => setFlipped(f => !f)}
        aria-label={flipped ? `Antwort: ${current.back}` : `Frage: ${current.front}. Zum Umdrehen klicken.`}>
        <span className="flashcard-inner">
          <span className="flashcard-face front"><small>Frage</small><strong>{current.front}</strong><em>Leertaste oder Klick zum Umdrehen</em></span>
          <span className="flashcard-face back"><small>Antwort</small><strong>{current.back}</strong><em>{current.front}</em></span>
        </span>
      </button>
      {flipped ? <div className={practice ? "grade-row practice-row" : "grade-row"}>
        {choices.map(g => <button type="button" key={g.grade} className={`grade grade-${g.grade}`} disabled={busy} title={g.hint} onClick={() => void grade(g.grade)}>
          <span>{practice && g.grade === "good" ? "Gewusst" : g.label}</span><kbd>{g.key}</kbd>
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
        <h3>{completed ? `${completed} ${completed === 1 ? "Karte" : "Karten"} wiederholt` : mode === "weak" ? "Keine Schwächen offen" : "Alles erledigt"}</h3>
        {reviewed > completed && <p className="muted">{reviewed - completed === 1 ? "1 zusätzlicher Versuch" : String(reviewed - completed) + " zusätzliche Versuche"}</p>}
        {practice ? <button type="button" className="primary" onClick={() => void openPractice(deck, limit, false).catch(fail)}><RotateCcw />Neue freie Runde</button> : <>
          <p className="muted">{mode === "weak" ? (stats.weak ? `Noch ${weakText(stats.weak)} zum Üben.` : "Keine Schwächen mehr offen.")
            : stats.due ? `Insgesamt noch ${stats.due} fällig.` : "Heute ist nichts mehr fällig."}</p>
          <div className="learn-practice">
            {mode === "weak" && !!remaining?.weak && <button type="button" onClick={() => void open(deck, true)}><Target />Weiter Schwächen üben</button>}
            {mode === "due" && !!remaining?.due && <button type="button" className="primary" onClick={() => void open(deck)}><RotateCcw />Nächste Runde</button>}
            {(deck || mode === "weak") && stats.due > 0 && <button type="button" onClick={() => void open("")}>Alle fälligen lernen</button>}
          </div>
          {stats.decks.length > 0 && <ul className="deck-list">
            {stats.decks.map(d => <li key={d.deck}>
              <span><strong>{d.deck}</strong><small className="muted">{d.total} {d.total === 1 ? "Karte" : "Karten"}{d.fresh ? ` · ${d.fresh} neu` : ""}{d.weak ? ` · ${weakText(d.weak)}` : ""}</small></span>
              {d.due > 0 ? <button type="button" className="chip" onClick={() => void open(d.deck)}>{d.due} lernen</button>
                : <button type="button" className="chip" onClick={() => void openPractice(d.deck, limit, false).catch(fail)}>Frei üben</button>}
            </li>)}
          </ul>}
        </>}
      </>}
    </div>}
  </div>;
}
