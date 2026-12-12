// Multiple-Choice-Quiz: eine Frage nach der anderen, sofortige Auflösung, am Ende Punktzahl
// und auf Wunsch das Ergebnis an James, der die Lücken erklärt.

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Check, MessageSquareText, RotateCcw, Target, X } from "lucide-react";
import { useStore } from "../store";
import { normalizeQuiz, quizReport, quizScore, quizVerdict } from "../learnLogic";
import { retryQuiz } from "../studyOptions";
import { openFlashcards, useMistakeSaver } from "./learnActions";

export function QuizPanel({ initial }: { initial: unknown }) {
  const [{ topic, questions: all }] = useState(() => normalizeQuiz(initial));
  const [questions, setQuestions] = useState(all);
  const practice = (initial as { practice?: boolean } | null)?.practice === true;
  const root = useRef<HTMLDivElement>(null);
  const [picks, setPicks] = useState<(number | undefined)[]>([]);
  const [index, setIndex] = useState(0);
  const [sent, setSent] = useState(false);
  const busy = useStore(s => s.submitting || s.state === "thinking");
  const finished = index >= questions.length;
  const score = quizScore(questions, picks);
  const { note, saved, deck } = useMistakeSaver(topic, questions, picks, !practice && finished && questions.length > 0, "learn:quiz_done");

  useEffect(() => {
    if (!document.activeElement?.matches("textarea, input, select")) root.current?.focus();
  }, [index, questions]);

  if (questions.length === 0) return <p className="muted">Dieses Quiz enthält keine gültigen Fragen.</p>;

  const pick = (option: number) => {
    if (picks[index] !== undefined) return;
    const next = [...picks];
    next[index] = option;
    setPicks(next);
  };
  const restart = (mistakesOnly = false) => {
    setQuestions(mistakesOnly ? retryQuiz(questions, picks) : retryQuiz(all));
    setPicks([]); setIndex(0); setSent(false);
  };
  const report = () => {
    setSent(true);
    void useStore.getState().send(quizReport(topic, questions, picks)).catch(() => setSent(false));
  };

  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (finished || e.repeat || e.ctrlKey || e.altKey || e.metaKey) return;
    const number = Number(e.key);
    if (Number.isInteger(number) && number >= 1 && number <= questions[index].options.length) {
      e.preventDefault();
      e.stopPropagation();
      pick(number - 1);
    } else if (e.key === "Enter" && picks[index] !== undefined) {
      e.preventDefault();
      e.stopPropagation();
      setIndex(i => i + 1);
    }
  };

  if (finished) {
    const share = score / questions.length;
    return <div className="quiz quiz-result" ref={root} tabIndex={0} aria-label="Auswertung">
      <div className="score-ring" style={{ "--share": share } as React.CSSProperties} role="img" aria-label={`${score} von ${questions.length} richtig`}>
        <span><strong>{score}</strong><small>von {questions.length}</small></span>
      </div>
      <h3>{quizVerdict(score, questions.length)}</h3>
      <ol className="quiz-review">
        {questions.map((q, i) => <li key={i} className={picks[i] === q.answer ? "right" : "wrong"}>
          {picks[i] === q.answer ? <Check /> : <X />}
          <span>{q.question}
            {picks[i] !== q.answer && <small className="quiz-missed">Deine Wahl · {q.options[picks[i]!]}</small>}
            <small className="muted">Richtig · {q.options[q.answer]}</small>
            {picks[i] !== q.answer && q.explanation && <small>{q.explanation}</small>}
          </span>
        </li>)}
      </ol>
      {note && <p className="learn-note" role="status">{note}</p>}
      <div className="quiz-actions">
        {score < questions.length && <button type="button" className="primary" onClick={() => restart(true)}>
          <RotateCcw />Nur Fehler wiederholen</button>}
        {!practice && score < questions.length && <button type="button" disabled={busy || sent} onClick={report}>
          <MessageSquareText />{sent ? "An James gesendet" : "Lücken erklären lassen"}</button>}
        {saved > 0 && <button type="button" onClick={() => void openFlashcards(deck, true)}><Target />Schwächen üben</button>}
        <button type="button" onClick={() => restart()}><RotateCcw />Alle nochmal</button>
      </div>
    </div>;
  }

  const q = questions[index];
  const chosen = picks[index];
  const answered = chosen !== undefined;
  return <div className="quiz" ref={root} tabIndex={0} onKeyDown={onKey} aria-label={`Quiz ${topic}`}>
    <div className="quiz-steps" aria-hidden="true">
      {questions.map((item, i) => <i key={i} className={i === index ? "now" : picks[i] === undefined ? "" : picks[i] === item.answer ? "right" : "wrong"} />)}
    </div>
    <p className="panel-note">{practice ? "Freies Quiz · " : ""}Frage {index + 1} von {questions.length} · {score} richtig</p>
    <h3 className="quiz-question" key={index}>{q.question}</h3>
    <div className="quiz-options" role="group" aria-label="Antworten">
      {q.options.map((option, i) => {
        const state = !answered ? "" : i === q.answer ? "right" : i === chosen ? "wrong" : "dim";
        return <button type="button" key={i} className={`quiz-option ${state}`} disabled={answered && state === "dim"} aria-pressed={chosen === i} onClick={() => pick(i)}>
          <kbd>{i + 1}</kbd><span>{option}</span>{state === "right" && <Check />}{state === "wrong" && <X />}
        </button>;
      })}
    </div>
    {answered && <div className={chosen === q.answer ? "quiz-explain right" : "quiz-explain wrong"} aria-live="polite">
      <strong>{chosen === q.answer ? "Richtig!" : `Richtig wäre: ${q.options[q.answer]}`}</strong>
      {q.explanation && <p>{q.explanation}</p>}
      <button type="button" className="primary" autoFocus onClick={() => setIndex(i => i + 1)}>{index + 1 < questions.length ? "Weiter" : "Auswertung"}</button>
    </div>}
  </div>;
}
