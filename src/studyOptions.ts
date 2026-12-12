import type { Flashcard, QuizQuestion } from "./learnLogic";

export type CardInput = { front: string; back: string };
export const levels = {
  basics: "Einstieg",
  standard: "Mittelstufe",
  advanced: "Fortgeschritten",
};
export type Level = keyof typeof levels;

export function studyPrompt(topic: string, level: Level, count: number, quiz: boolean) {
  const clean = topic.replace(/\s+/g, " ").trim().slice(0, 100);
  const guidance = {
    basics: "Nutze einfache Alltagsbeispiele und erläutere Fachbegriffe.",
    standard: "Verbinde die Grundlagen mit konkreten Anwendungsaufgaben.",
    advanced: "Setze die Grundlagen voraus und prüfe auch Transfer und typische Denkfehler.",
  }[level];
  const request = quiz
    ? `Mach mir ein Quiz mit ${count} Fragen zu „${clean}“. Nutze das Quiz-Panel und begründe jede richtige Antwort kurz.`
    : `Erklär mir „${clean}“ Schritt für Schritt im Erklär-Modus (explain_topic). Stelle am Ende drei Verständnisfragen.`;
  return `${request} Niveau: ${levels[level]}. ${guidance}`;
}

/** Tabellen lassen sich direkt aus der Zwischenablage einfügen. Keine Teilimporte bei Fehlern. */
export function parseCards(text: string): { cards: CardInput[]; error: string } {
  const cards: CardInput[] = [];
  for (const [index, line] of text.split(/\r?\n/).entries()) {
    if (!line.trim()) continue;
    const split = line.indexOf(line.includes("\t") ? "\t" : ";");
    const front = line.slice(0, split).replace(/\s+/g, " ").trim();
    const back = line.slice(split + 1).trim();
    const fail = (error: string) => ({ cards: [], error: `Zeile ${index + 1} – ${error}` });
    if (split < 0 || !front || !back) return fail("Frage und Antwort mit Semikolon oder Tab trennen.");
    if (back.includes("\t")) return fail("Bitte genau zwei Spalten einfügen.");
    if (front.length > 300 || back.length > 1000) return fail("Maximal 300 Zeichen pro Frage und 1000 pro Antwort.");
    if (cards.length === 20) return fail("Bitte höchstens 20 Karten auf einmal einfügen.");
    cards.push({ front, back });
  }
  return { cards, error: "" };
}

export function shuffled<T>(items: readonly T[]): T[] {
  const result = [...items];
  for (let i = result.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [result[i], result[j]] = [result[j], result[i]];
  }
  return result;
}

const key = (s: string) => s.normalize().replace(/\s+/g, " ").trim().toLowerCase();

/** Eine Frage je Karte, Ablenker nur aus demselben Stapel. */
export function deckQuiz(cards: Pick<Flashcard, "front" | "back" | "deck">[], count: number): QuizQuestion[] {
  const questions: QuizQuestion[] = [];
  for (const card of shuffled(cards)) {
    if (questions.length >= count) break;
    const others = cards.filter(c => c.deck === card.deck && key(c.front) !== key(card.front));
    const unique = new Map(others.map(c => [key(c.back), c.back]));
    unique.delete(key(card.back));
    if (!unique.size) continue;
    const options = shuffled([card.back, ...shuffled([...unique.values()]).slice(0, 3)]);
    questions.push({ question: card.front, options, answer: options.indexOf(card.back) });
  }
  return questions;
}

export function retryQuiz(questions: QuizQuestion[], picks?: (number | undefined)[]) {
  return shuffled(questions.filter((q, i) => !picks || picks[i] !== q.answer)).map(q => {
    const indices = shuffled(q.options.map((_, i) => i));
    return { ...q, options: indices.map(i => q.options[i]), answer: indices.indexOf(q.answer) };
  });
}
