// Gemeinsame Lern-Aktionen der Panels: Fehler als Schwächen merken, Schwächen üben, Lernbereich öffnen.

import { useEffect, useRef, useState } from "react";
import { getBackend } from "../backend";
import { useStore } from "../store";
import { track } from "../telemetry";
import { mistakeDeck, quizMistakes, type QuizQuestion, type StudyStats } from "../learnLogic";

const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);

/** Öffnet die Lernkarten: fällige (Standard) oder die Schwächen eines Stapels (leer = alle). */
export async function openFlashcards(deck = "", weak = false): Promise<void> {
  try {
    const session = await (await getBackend()).flashcardsSession(deck, weak);
    const title = weak ? (deck ? `Schwächen — ${deck}` : "Schwächen üben") : deck ? `Lernkarten — ${deck}` : "Lernkarten";
    useStore.getState().openPanel("flashcards", title, session);
    if (weak) track("learn:weak_practice");
  } catch (error) { useStore.setState({ error: messageOf(error) }); }
}

/** Lernbereich: Thema erklären, Quiz, Lernkarten aus Dateien, Schwächen. */
export async function openLearnHub(): Promise<void> {
  track("open:learn");
  let stats: StudyStats | null = null;
  let note = "";
  try { stats = (await (await getBackend()).flashcardsSession("")).stats; }
  catch (error) { note = messageOf(error); }
  useStore.getState().openPanel("learn", "Lernen", { stats, note });
}

/**
 * Merkt falsch beantwortete Fragen als Schwächen, sobald `finished` wahr wird – genau einmal pro Durchgang.
 * Liefert einen Hinweis für das Panel und den Stapel, in dem die Fehler liegen.
 */
export function useMistakeSaver(topic: string, questions: QuizQuestion[], picks: (number | undefined)[], finished: boolean, event: string) {
  const [note, setNote] = useState("");
  const [saved, setSaved] = useState(0);
  const done = useRef(false);
  const deck = mistakeDeck(topic);
  useEffect(() => {
    if (!finished) { done.current = false; setNote(""); setSaved(0); return; }
    if (done.current) return;
    done.current = true;
    track(event);
    const cards = quizMistakes(questions, picks);
    if (cards.length === 0) return;
    void getBackend().then(b => b.learnMistakes(deck, cards))
      .then(() => {
        setSaved(cards.length);
        setNote(cards.length === 1 ? "Den Fehler übe ich später mit dir als Schwäche." : `Die ${cards.length} Fehler übe ich später mit dir als Schwächen.`);
      })
      .catch(error => setNote(`Fehler nicht gemerkt: ${messageOf(error)}`));
  }, [finished]);
  return { note, saved, deck };
}
