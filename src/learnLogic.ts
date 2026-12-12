// Lernen in der Oberfläche: Typen der Lern-Panels, Wiederholungsplan für die Browser-Demo,
// Quiz-Auswertung und die Phasen des Lern-Timers. Ohne React, damit die Tests sie direkt prüfen.

export type Grade = "again" | "hard" | "good" | "easy";

export interface Flashcard {
  id: number;
  deck: string;
  front: string;
  back: string;
  reps: number;
  interval: number;
  due: string;
  overdue: number;
  fresh: boolean;
  /** Schwächewert: > 0 heißt, die Karte wurde zuletzt nicht gewusst. */
  weak?: number;
  next?: string;
}

export interface DeckInfo { deck: string; total: number; due: number; fresh: number; weak?: number }

export interface StudyStats {
  decks: DeckInfo[];
  total: number;
  due: number;
  /** Karten mit Schwächen über alle Stapel. */
  weak: number;
  reviewed_today: number;
  correct_today: number;
  streak: number;
}

/** `weak` = Schwächen üben statt fälliger Karten. */
export interface FlashcardSession { deck: string; mode: "due" | "weak" | "practice"; cards: Flashcard[]; stats: StudyStats }

export const GRADES: { grade: Grade; label: string; key: string; hint: string }[] = [
  { grade: "again", label: "Nochmal", key: "1", hint: "Nicht gewusst – kommt gleich wieder" },
  { grade: "hard", label: "Schwer", key: "2", hint: "Mit Mühe gewusst" },
  { grade: "good", label: "Gut", key: "3", hint: "Gewusst" },
  { grade: "easy", label: "Leicht", key: "4", hint: "Sofort gewusst" },
];

export function emptyStats(): StudyStats {
  return { decks: [], total: 0, due: 0, weak: 0, reviewed_today: 0, correct_today: 0, streak: 0 };
}

/** Panel-Daten in eine verlässliche Form bringen; fehlende Felder werden leer. */
export function normalizeSession(data: any): FlashcardSession {
  const stats = { ...emptyStats(), ...(data?.stats ?? {}) };
  return {
    deck: typeof data?.deck === "string" ? data.deck : "",
    mode: data?.mode === "weak" || data?.mode === "practice" ? data.mode : "due",
    cards: Array.isArray(data?.cards) ? data.cards.filter((c: any) => Number.isInteger(c?.id) && typeof c.front === "string" && typeof c.back === "string") : [],
    stats: { ...stats, decks: Array.isArray(stats.decks) ? stats.decks : [] },
  };
}

export interface CardState { ease: number; interval: number; reps: number; lapses: number; due: number }

/** Derselbe Plan wie im Rust-Kern (db/cards.rs): Tage sind fortlaufende Nummern. */
export function schedule(card: CardState, grade: Grade, today: number): CardState {
  const next = { ...card };
  const grow = (factor: number) => Math.max(card.interval + 1, Math.round(card.interval * factor));
  if (grade === "again") {
    next.lapses += 1;
    next.reps = 0;
    next.interval = 0;
    next.ease = Math.max(1.3, card.ease - 0.2);
  } else if (grade === "hard") {
    next.interval = card.reps === 0 ? 1 : grow(1.2);
    next.ease = Math.max(1.3, card.ease - 0.15);
    next.reps += 1;
  } else if (grade === "good") {
    next.interval = card.reps === 0 ? 1 : card.reps === 1 && card.interval <= 1 ? 3 : grow(card.ease);
    next.reps += 1;
  } else {
    next.interval = card.reps === 0 ? 4 : grow(card.ease * 1.3);
    next.ease = card.ease + 0.15;
    next.reps += 1;
  }
  next.interval = Math.min(next.interval, 3650);
  next.due = today + next.interval;
  return next;
}

export function duePhrase(days: number): string {
  if (days <= 0) return "heute";
  if (days === 1) return "morgen";
  return `in ${days} Tagen`;
}

/** Reihenfolge der Abfrage: Eine Karte mit „Nochmal“ kommt ans Ende der Runde, die anderen fallen heraus. */
export function requeue<T>(queue: T[], grade: Grade): T[] {
  const [current, ...rest] = queue;
  if (current === undefined) return [];
  return grade === "again" ? [...rest, current] : rest;
}

/** Anteil richtiger Antworten heute in Prozent; null ohne Wiederholungen. */
export function accuracy(stats: StudyStats): number | null {
  return stats.reviewed_today > 0 ? Math.round((stats.correct_today / stats.reviewed_today) * 100) : null;
}

export function streakText(days: number): string {
  if (days <= 0) return "Noch keine Lernserie";
  return days === 1 ? "1 Tag in Folge" : `${days} Tage in Folge`;
}

// ---- Quiz ----

export interface QuizQuestion { question: string; options: string[]; answer: number; explanation?: string }

export function normalizeQuiz(data: any): { topic: string; questions: QuizQuestion[] } {
  const questions = (Array.isArray(data?.questions) ? data.questions : []).filter((q: any) =>
    typeof q?.question === "string" && q.question.trim() && Array.isArray(q.options) && q.options.length >= 2 &&
    q.options.every((o: unknown) => typeof o === "string" && o.trim()) &&
    (q.explanation == null || typeof q.explanation === "string") &&
    Number.isInteger(q.answer) && q.answer >= 0 && q.answer < q.options.length);
  return { topic: typeof data?.topic === "string" ? data.topic : "Quiz", questions };
}

/** Punkte für die gewählten Antworten (Index je Frage, undefined = offen). */
export function quizScore(questions: QuizQuestion[], picks: (number | undefined)[]): number {
  return questions.reduce((sum, q, i) => sum + (picks[i] === q.answer ? 1 : 0), 0);
}

export function quizVerdict(score: number, total: number): string {
  if (total === 0) return "";
  const share = score / total;
  if (share === 1) return "Perfekt – alles richtig!";
  if (share >= 0.8) return "Stark! Fast alles sitzt.";
  if (share >= 0.5) return "Solide Basis – ein paar Lücken.";
  return "Das Thema braucht noch Übung.";
}

/** Nachricht an James nach dem Quiz: Ergebnis und die falsch beantworteten Fragen. */
export function quizReport(topic: string, questions: QuizQuestion[], picks: (number | undefined)[]): string {
  const score = quizScore(questions, picks);
  const wrong = questions
    .map((q, i) => ({ q, pick: picks[i] }))
    .filter(({ q, pick }) => pick !== q.answer)
    .map(({ q, pick }) => `- ${q.question} (meine Antwort: ${pick === undefined ? "keine" : q.options[pick]}, richtig: ${q.options[q.answer]})`);
  if (wrong.length === 0) return `Quiz „${topic}“: ${score} von ${questions.length} richtig. Was ist der nächste Schritt?`;
  return `Quiz „${topic}“: ${score} von ${questions.length} richtig. Erklär mir bitte kurz, was ich hier falsch verstanden habe:\n${wrong.join("\n")}`;
}

/** Falsch beantwortete Fragen als Lernkarten: Frage vorne, richtige Antwort (mit Begründung) hinten. */
export function quizMistakes(questions: QuizQuestion[], picks: (number | undefined)[]): { front: string; back: string }[] {
  return questions
    .map((q, i) => ({ q, pick: picks[i] }))
    .filter(({ q, pick }) => pick !== undefined && pick !== q.answer)
    .slice(0, 20)
    .map(({ q }) => {
      const answer = q.options[q.answer];
      const back = q.explanation ? `${answer} – ${q.explanation}` : answer;
      return { front: q.question.replace(/\s+/g, " ").trim().slice(0, 300), back: back.trim().slice(0, 1000) };
    })
    .filter(card => card.front && card.back);
}

/** Stapelname für Fehler aus einem Thema; leer wird „Schwächen“. */
export function mistakeDeck(topic: string): string {
  const name = topic.replace(/\s+/g, " ").trim().slice(0, 60);
  return name || "Schwächen";
}

export function weakText(count: number): string {
  if (count <= 0) return "Keine Schwächen";
  return count === 1 ? "1 Schwäche" : `${count} Schwächen`;
}

// ---- Erklär-Modus ----

export interface ExplainStep { title: string; text: string }
export interface ExplainLesson { topic: string; steps: ExplainStep[]; questions: QuizQuestion[] }

export function normalizeExplain(data: any): ExplainLesson {
  const steps = (Array.isArray(data?.steps) ? data.steps : [])
    .filter((s: any) => typeof s?.title === "string" && typeof s?.text === "string" && s.text.trim())
    .map((s: any) => ({ title: s.title, text: s.text }));
  const { questions } = normalizeQuiz({ questions: data?.questions });
  return { topic: typeof data?.topic === "string" && data.topic.trim() ? data.topic : "Thema", steps, questions };
}

/** Nachricht an James: Erklär-Modus für ein Thema. */
export function explainPrompt(topic: string): string {
  const clean = topic.replace(/\s+/g, " ").trim().slice(0, 200);
  return `Erklär mir Schritt für Schritt im Erklär-Modus (explain_topic): ${clean}. Danach ein paar Verständnisfragen.`;
}

/** Nachricht an James, wenn er aus angehängten Dateien Lernkarten machen soll. */
export const FILE_CARDS_PROMPT = "Mach aus den angehängten Dateien Lernkarten mit flashcards_add: nur das Wichtigste, eine Sache pro Karte, höchstens 20 Karten. Nenne den Stapel nach dem Thema der Datei.";

/** Nachricht an James nach dem Erklär-Modus: offene Fragen klären. */
export function explainReport(topic: string, questions: QuizQuestion[], picks: (number | undefined)[]): string {
  const wrong = questions.filter((q, i) => picks[i] !== undefined && picks[i] !== q.answer);
  if (questions.length === 0 || wrong.length === 0) return `Ich habe die Erklärung zu „${topic}“ durch. Was sollte ich als Nächstes üben?`;
  const list = wrong.map(q => `- ${q.question} (richtig: ${q.options[q.answer]})`).join("\n");
  return `Bei „${topic}“ hatte ich ${wrong.length} von ${questions.length} Fragen falsch:\n${list}\nErklär mir das bitte noch einmal anders, mit einem Beispiel.`;
}

// ---- Lern-Timer ----

export interface TimerPlan { minutes: number; breakMinutes: number; rounds: number }
export interface TimerPhase { kind: "focus" | "break" | "done"; round: number; remaining: number; length: number }

export function timerPlan(data: any): TimerPlan {
  const clamp = (value: unknown, low: number, high: number, fallback: number) =>
    Number.isInteger(value) ? Math.min(high, Math.max(low, value as number)) : fallback;
  return { minutes: clamp(data?.minutes, 1, 180, 25), breakMinutes: clamp(data?.break_minutes, 0, 60, 5), rounds: clamp(data?.rounds, 1, 8, 1) };
}

/** Phase nach `elapsed` Sekunden: Lernzeit, Pause, Lernzeit … ohne Pause nach der letzten Runde. */
export function timerPhase(plan: TimerPlan, elapsed: number): TimerPhase {
  const focus = plan.minutes * 60;
  const pause = plan.breakMinutes * 60;
  let t = Math.max(0, elapsed);
  for (let round = 1; round <= plan.rounds; round++) {
    if (t < focus) return { kind: "focus", round, remaining: focus - t, length: focus };
    t -= focus;
    if (round === plan.rounds) break;
    if (t < pause) return { kind: "break", round, remaining: pause - t, length: pause };
    t -= pause;
  }
  return { kind: "done", round: plan.rounds, remaining: 0, length: focus };
}

export function clockText(seconds: number): string {
  const s = Math.max(0, Math.ceil(seconds));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), rest = s % 60;
  const mm = String(m).padStart(h ? 2 : 1, "0"), ss = String(rest).padStart(2, "0");
  return h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}
