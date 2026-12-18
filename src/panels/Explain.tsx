// Erklär-Modus: ein Schritt nach dem anderen, danach Verständnisfragen. Falsche Antworten werden zu Schwächen.

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { ArrowLeft, ArrowRight, Check, MessageSquareText, RotateCcw, Target, X } from "lucide-react";
import { useStore } from "../store";
import { explainReport, normalizeExplain, quizScore, quizVerdict } from "../learnLogic";
import { openFlashcards, useMistakeSaver } from "./learnActions";

type Phase = "steps" | "questions" | "done";

export function ExplainPanel({ initial }: { initial: unknown }) {
  const [{ topic, steps, questions }] = useState(() => normalizeExplain(initial));
  const root = useRef<HTMLDivElement>(null);
  const [phase, setPhase] = useState<Phase>("steps");
  const [step, setStep] = useState(0);
  const [index, setIndex] = useState(0);
  const [picks, setPicks] = useState<(number | undefined)[]>([]);
  const [sent, setSent] = useState(false);
  const busy = useStore(s => s.submitting || s.state === "thinking");
  const { note, saved, deck } = useMistakeSaver(topic, questions, picks, phase === "done", "learn:explain_done");

  useEffect(() => {
    if (!document.activeElement?.matches("textarea, input, select")) root.current?.focus();
  }, [phase, index, step]);

  if (steps.length === 0) return <p className="muted">Diese Erklärung enthält keine Schritte.</p>;

  const restart = () => { setPhase("steps"); setStep(0); setIndex(0); setPicks([]); setSent(false); };
  const ask = () => {
    setSent(true);
    void useStore.getState().send(explainReport(topic, questions, picks)).catch(() => setSent(false));
  };
  const nextStep = () => {
    if (step + 1 < steps.length) setStep(step + 1);
    else setPhase(questions.length ? "questions" : "done");
  };
  const pick = (option: number) => {
    if (picks[index] !== undefined) return;
    const next = [...picks];
    next[index] = option;
    setPicks(next);
  };
  const nextQuestion = () => {
    if (index + 1 < questions.length) setIndex(index + 1);
    else setPhase("done");
  };

  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.repeat || e.ctrlKey || e.altKey || e.metaKey) return;
    if (phase === "steps" && (e.key === "ArrowRight" || e.key === "Enter")) {
      if ((e.target as HTMLElement).closest("button") && e.key === "Enter") return;
      e.preventDefault(); e.stopPropagation(); nextStep();
    } else if (phase === "steps" && e.key === "ArrowLeft" && step > 0) {
      e.preventDefault(); e.stopPropagation(); setStep(step - 1);
    } else if (phase === "questions") {
      const number = Number(e.key);
      if (Number.isInteger(number) && number >= 1 && number <= questions[index].options.length) {
        e.preventDefault(); e.stopPropagation(); pick(number - 1);
      } else if (e.key === "Enter" && picks[index] !== undefined) {
        e.preventDefault(); e.stopPropagation(); nextQuestion();
      }
    }
  };

  if (phase === "done") {
    const score = quizScore(questions, picks);
    return <div className="quiz quiz-result explain-done" ref={root} tabIndex={0} aria-label="Auswertung">
      {questions.length > 0 ? <>
        <div className="score-ring" style={{ "--share": score / questions.length } as React.CSSProperties} role="img" aria-label={`${score} von ${questions.length} richtig`}>
          <span><strong>{score}</strong><small>von {questions.length}</small></span>
        </div>
        <h3>{quizVerdict(score, questions.length)}</h3>
      </> : <h3>Erklärung abgeschlossen</h3>}
      {note && <p className="learn-note" role="status">{note}</p>}
      <div className="quiz-actions">
        {score < questions.length && <button type="button" onClick={() => {
          useStore.getState().openPanel("quiz", "Verständnisfragen", {
            topic, questions: questions.filter((q, i) => picks[i] !== q.answer), practice: true,
          });
        }}><RotateCcw />Nur Fehler wiederholen</button>}
        {saved > 0 && <button type="button" className="primary" onClick={() => void openFlashcards(deck, true)}><Target />Schwächen üben</button>}
        <button type="button" disabled={busy || sent} onClick={ask}><MessageSquareText />{sent ? "An James gesendet" : score < questions.length ? "Anders erklären lassen" : "Wie geht es weiter?"}</button>
        <button type="button" onClick={restart}><RotateCcw />Nochmal</button>
      </div>
    </div>;
  }

  if (phase === "questions") {
    const q = questions[index];
    const chosen = picks[index];
    const answered = chosen !== undefined;
    return <div className="quiz" ref={root} tabIndex={0} onKeyDown={onKey} aria-label={`Verständnisfragen ${topic}`}>
      <div className="quiz-steps" aria-hidden="true">
        {questions.map((item, i) => <i key={i} className={i === index ? "now" : picks[i] === undefined ? "" : picks[i] === item.answer ? "right" : "wrong"} />)}
      </div>
      <p className="panel-note">Verständnisfrage {index + 1} von {questions.length}</p>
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
        <button type="button" className="primary" autoFocus onClick={nextQuestion}>{index + 1 < questions.length ? "Weiter" : "Auswertung"}</button>
      </div>}
    </div>;
  }

  const current = steps[step];
  const last = step + 1 === steps.length;
  return <div className="explain" ref={root} tabIndex={0} onKeyDown={onKey} aria-label={`Erklärung ${topic}`}>
    <div className="quiz-steps" aria-hidden="true">
      {steps.map((_, i) => <i key={i} className={i === step ? "now" : i < step ? "right" : ""} />)}
    </div>
    <p className="panel-note">Schritt {step + 1} von {steps.length}{questions.length ? ` · danach ${questions.length} ${questions.length === 1 ? "Frage" : "Fragen"}` : ""}</p>
    <h3 className="explain-title" key={`t${step}`}>{current.title}</h3>
    <p className="explain-text" key={`x${step}`}>{current.text}</p>
    <div className="quiz-actions">
      <button type="button" disabled={step === 0} onClick={() => setStep(step - 1)}><ArrowLeft />Zurück</button>
      <button type="button" className="primary" onClick={nextStep}>{last ? (questions.length ? "Zu den Fragen" : "Fertig") : "Weiter"}<ArrowRight /></button>
    </div>
  </div>;
}
