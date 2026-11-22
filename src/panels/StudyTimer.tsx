// Lern-Timer (Pomodoro): Fokuszeit und Pausen im Wechsel, mit Ring, Pause/Weiter und einem leisen Ton beim Wechsel.

import { useEffect, useRef, useState } from "react";
import { Coffee, Pause, Play, RotateCcw, Sparkles } from "lucide-react";
import { clockText, timerPhase, timerPlan } from "../learnLogic";

/** Kurzer, leiser Zweiklang über WebAudio; still, wenn das Fenster keinen Ton ausgeben darf. */
function chime(high: boolean) {
  try {
    const audio = new AudioContext();
    [0, 0.18].forEach((delay, i) => {
      const osc = audio.createOscillator();
      const gain = audio.createGain();
      osc.frequency.value = (high ? 880 : 660) * (i ? 1.5 : 1);
      gain.gain.setValueAtTime(0.0001, audio.currentTime + delay);
      gain.gain.exponentialRampToValueAtTime(0.12, audio.currentTime + delay + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, audio.currentTime + delay + 0.5);
      osc.connect(gain).connect(audio.destination);
      osc.start(audio.currentTime + delay);
      osc.stop(audio.currentTime + delay + 0.55);
    });
    setTimeout(() => void audio.close(), 1200);
  } catch { /* kein Ton verfügbar */ }
}

export function StudyTimer({ initial }: { initial: any }) {
  const plan = timerPlan(initial);
  const [elapsedBefore, setElapsedBefore] = useState(0);
  const [startedAt, setStartedAt] = useState<number | null>(() => Date.now());
  const [now, setNow] = useState(() => Date.now());
  const elapsed = elapsedBefore + (startedAt === null ? 0 : (now - startedAt) / 1000);
  const phase = timerPhase(plan, elapsed);
  const lastKind = useRef(`${phase.kind}:${phase.round}`);

  useEffect(() => {
    if (startedAt === null || phase.kind === "done") return;
    const timer = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(timer);
  }, [startedAt, phase.kind]);

  useEffect(() => {
    const key = `${phase.kind}:${phase.round}`;
    if (key !== lastKind.current) {
      lastKind.current = key;
      chime(phase.kind !== "break");
    }
  }, [phase.kind, phase.round]);

  const running = startedAt !== null && phase.kind !== "done";
  const toggle = () => {
    if (running) { setElapsedBefore(elapsed); setStartedAt(null); }
    else { const t = Date.now(); setNow(t); setStartedAt(t); }
  };
  const reset = () => {
    const t = Date.now();
    lastKind.current = "focus:1";
    setElapsedBefore(0); setNow(t); setStartedAt(t);
  };

  const share = phase.kind === "done" ? 1 : 1 - phase.remaining / phase.length;
  const radius = 54, circumference = 2 * Math.PI * radius;
  const plain = initial?.mode === "timer";
  const label = phase.kind === "focus" ? (plain ? "Läuft" : "Fokus") : phase.kind === "break" ? "Pause" : plain ? "Zeit ist um" : "Geschafft";
  return <div className={`study-timer timer-${phase.kind}${running ? "" : " paused"}`}>
    <div className="timer-ring">
      <svg viewBox="0 0 128 128" aria-hidden="true">
        <circle className="track" cx="64" cy="64" r={radius} />
        <circle className="bar" cx="64" cy="64" r={radius} strokeDasharray={circumference} strokeDashoffset={circumference * (1 - share)} />
      </svg>
      <div className="timer-center" role="timer" aria-live="off">
        {phase.kind === "done" ? <Sparkles className="timer-done-icon" /> : <strong>{clockText(phase.remaining)}</strong>}
        <span>{phase.kind === "break" && <Coffee />}{label}</span>
      </div>
    </div>
    <p className="panel-note timer-meta">
      {plain ? `${plan.minutes} min${initial?.label ? ` · ${initial.label}` : ""}` : <>{plan.rounds > 1 ? `Runde ${phase.round} von ${plan.rounds} · ` : ""}{plan.minutes} min Fokus{plan.rounds > 1 && plan.breakMinutes ? ` · ${plan.breakMinutes} min Pause` : ""}</>}
    </p>
    {plan.rounds > 1 && <div className="timer-rounds" aria-hidden="true">
      {Array.from({ length: plan.rounds }, (_, i) => <i key={i} className={i + 1 < phase.round || phase.kind === "done" ? "done" : i + 1 === phase.round ? "now" : ""} />)}
    </div>}
    <div className="timer-actions">
      {phase.kind !== "done" && <button type="button" className="primary" onClick={toggle}>{running ? <><Pause />Pause</> : <><Play />Weiter</>}</button>}
      <button type="button" onClick={reset}><RotateCcw />Neu starten</button>
    </div>
  </div>;
}
