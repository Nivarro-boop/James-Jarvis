// Gemeinsame Lern-Aktionen der Panels: Fehler als Schwächen merken, Schwächen üben, Lernbereich öffnen.

import { useEffect, useRef, useState } from "react";
import { getBackend } from "../backend";
import { useStore } from "../store";
import { track } from "../telemetry";
import { deckQuiz } from "../studyOptions";
import { mistakeDeck, quizMistakes, type QuizQuestion, type StudyStats } from "../learnLogic";

const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);

/** Aktualisiert den offenen Lernbereich, ohne die Stapelauswahl oder Entwürfe zurückzusetzen. */
export function updateStudyStats(stats: StudyStats) {
  useStore.setState(s => ({
    panels: s.panels.map(p => p.kind === "learn" ? { ...p, data: { stats } } : p),
  }));
}

export async function openPractice(deck: string, limit: number, quiz: boolean) {
  const version = useStore.getState().conversationVersion;
  const session = await (await getBackend()).flashcardsSession(deck, false, true);
  if (version !== useStore.getState().conversationVersion) return;
  updateStudyStats(session.stats);
  if (quiz) {
    const questions = deckQuiz(session.cards, limit);
    if (!questions.length) throw new Error("Ein Quiz braucht mindestens zwei unterschiedliche Antworten im selben Stapel.");
    useStore.getState().openPanel("quiz", "Kartenquiz", { topic: deck || "Alle Stapel", questions, practice: true });
  } else {
    useStore.getState().openPanel("flashcards", "Freies Üben", { ...session, cards: session.cards.slice(0, limit), limit });
  }
}

/** Öffnet die Lernkarten: fällige (Standard) oder die Schwächen eines Stapels (leer = alle). */
export async function openFlashcards(deck = "", weak = false, limit = 30): Promise<void> {
  try {
    const version = useStore.getState().conversationVersion;
    const session = await (await getBackend()).flashcardsSession(deck, weak);
    if (version !== useStore.getState().conversationVersion) return;
    updateStudyStats(session.stats);
    const title = weak ? (deck ? `Schwächen — ${deck}` : "Schwächen üben") : deck ? `Lernkarten — ${deck}` : "Lernkarten";
    useStore.getState().openPanel("flashcards", title, { ...session, cards: session.cards.slice(0, limit), limit });
    if (weak) track("learn:weak_practice");
  } catch (error) { useStore.setState({ error: messageOf(error) }); }
}

/** Lernbereich: Thema erklären, Quiz, Lernkarten aus Dateien, Schwächen. */
export async function openLearnHub(): Promise<void> {
  track("open:learn");
  const version = useStore.getState().conversationVersion;
  let stats: StudyStats | null = null;
  let note = "";
  try { stats = (await (await getBackend()).flashcardsSession("")).stats; }
  catch (error) { note = messageOf(error); }
  const state = useStore.getState();
  if (version !== state.conversationVersion) return;
  const existing = state.panels.find(p => p.kind === "learn");
  if (existing) {
    // Den Entwurf und die Auswahl beim Zurückkehren aus einer Übung behalten.
    useStore.setState({
      panels: [{ ...existing, data: { stats, note } }, ...state.panels.filter(p => p.id !== existing.id)],
      focusedPanel: null,
    });
    document.querySelector(".panels")?.scrollTo({ top: 0 });
  } else state.openPanel("learn", "Lernen", { stats, note });
}

/**
 * Merkt falsch beantwortete Fragen als Schwächen, sobald `finished` wahr wird – genau einmal pro Durchgang.
 * Liefert einen Hinweis für das Panel und den Stapel, in dem die Fehler liegen.
 */
export function useMistakeSaver(topic: string, questions: QuizQuestion[], picks: (number | undefined)[], finished: boolean, event: string) {
  const [note, setNote] = useState("");
  const [saved, setSaved] = useState(0);
  const run = useRef(0);
  const deck = mistakeDeck(topic);
  useEffect(() => {
    const id = ++run.current;
    if (!finished) { setNote(""); setSaved(0); return; }
    track(event);
    const cards = quizMistakes(questions, picks);
    if (cards.length === 0) return;
    void getBackend().then(b => b.learnMistakes(deck, cards))
      .then(result => {
        updateStudyStats(result.stats);
        if (run.current !== id) return;
        setSaved(result.added + result.known);
        setNote(cards.length === 1 ? "Den Fehler übe ich später mit dir als Schwäche." : `Die ${cards.length} Fehler übe ich später mit dir als Schwächen.`);
      })
      .catch(error => run.current === id && setNote(`Fehler nicht gemerkt: ${messageOf(error)}`));
  }, [finished]);
  return { note, saved, deck };
}
