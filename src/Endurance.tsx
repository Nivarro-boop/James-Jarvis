import { PROVIDER_LABELS } from "./attachmentLogic";
import { useEffect, useState } from "react";
import { ListChecks, Pause, Square, Timer, X } from "lucide-react";
import { isDesktop } from "./backend";
import { useStore } from "./store";
import { DURATIONS, TOKEN_BUDGETS, durationLabel, elapsedLabel, tokenLabel, type EnduranceLimits, type EnduranceProgress } from "./enduranceLogic";
import "./endurance.css";

type LimitsProps = { limits: EnduranceLimits; onChange: (limits: EnduranceLimits) => void };

function Budget({ limits, onChange }: LimitsProps) {
  return <div className="endurance-budget">
    <select aria-label="Zeitbudget" value={limits.minutes} onChange={event => onChange({ ...limits, minutes: Number(event.target.value) })}>
      {DURATIONS.map(value => <option value={value} key={value}>{durationLabel(value)}</option>)}
    </select>
    <select aria-label="Geschätztes Tokenbudget" value={limits.tokens} onChange={event => onChange({ ...limits, tokens: Number(event.target.value) })}>
      {TOKEN_BUDGETS.map(value => <option value={value} key={value}>{tokenLabel(value)} Tokens</option>)}
    </select>
  </div>;
}

export function EnduranceSetup({ limits, onChange, onClose }: LimitsProps & { onClose: () => void }) {
  const saved = useStore(s => s.settings.save_history !== false);
  const demo = useStore(s => !isDesktop || s.settings.provider === "mock");
  return <section className="endurance-box" aria-label="Ausdauer für die nächste Texteingabe">
    <div className="endurance-row">
      <strong><Timer aria-hidden="true" />Ausdauer</strong>
      <Budget limits={limits} onChange={onChange} />
      <button type="button" className="icon-btn" onClick={onClose} aria-label="Ausdauer ausschalten" title="Ausdauer ausschalten"><X /></button>
    </div>
    <p>Nur für diese Texteingabe. {demo ? "Demo ohne echte KI-Prüfung." : "Die Tokens sind geschätzt. Online können Kosten entstehen."}
      {isDesktop && (saved ? " Fortsetzen über /jobs." : " Ohne Verlauf ist kein Fortsetzen möglich.")}</p>
  </section>;
}

export function EnduranceLive({ progress, onJobs }: { progress: EnduranceProgress; onJobs: () => void }) {
  const saved = useStore(s => isDesktop && s.settings.save_history !== false);
  const [elapsed, setElapsed] = useState(progress.elapsed);
  const [stopping, setStopping] = useState(false);
  useEffect(() => {
    const started = Date.now() - progress.elapsed * 1000;
    const tick = () => setElapsed((Date.now() - started) / 1000);
    tick();
    const timer = window.setInterval(tick, 1000);
    return () => window.clearInterval(timer);
  }, [progress]);
  const { limits, rounds, phase, tokens_used, plan } = progress;
  return <section className="endurance-box" aria-label="Laufender Ausdauer-Auftrag">
    <div className="endurance-row">
      <strong role="status"><Timer aria-hidden="true" />{stopping ? "Halte an …" : `Ausdauer · ${phase}`}</strong>
      <span className="endurance-stats">Runde {rounds} · {elapsedLabel(elapsed)} / {durationLabel(limits.minutes)}</span>
      <div className="endurance-controls">
        {saved && <button type="button" onClick={onJobs}><ListChecks />Aufträge</button>}
        <button type="button" disabled={stopping} onClick={() => {
          setStopping(true);
          void useStore.getState().cancel().finally(() => setStopping(false));
        }}>{saved ? <><Pause />Pausieren</> : <><Square />Stoppen</>}</button>
      </div>
    </div>
    <div className="endurance-meter">
      <progress aria-label="Geschätzter Tokenverbrauch" value={Math.min(tokens_used, limits.tokens)} max={limits.tokens} />
      <span>ca. {tokenLabel(tokens_used)} / {tokenLabel(limits.tokens)} Tokens</span>
    </div>
    {plan && <details><summary>Arbeitsplan</summary><p>{plan}</p></details>}
    {progress.summary && <details><summary>Zwischenstand</summary><p>{progress.summary}</p></details>}
  </section>;
}

export function EnduranceJob({ progress, onResume, disabled }: {
  progress: EnduranceProgress; onResume?: (limits: EnduranceLimits) => void; disabled: boolean;
}) {
  const [limits, setLimits] = useState(progress.limits);
  return <section className="endurance-job">
    <p>{progress.phase} · {progress.rounds} {progress.rounds === 1 ? "Modellaufruf" : "Modellaufrufe"} · {elapsedLabel(progress.elapsed)} · ca. {tokenLabel(progress.tokens_used)} Tokens</p>
    {progress.plan && <details><summary>Arbeitsplan</summary><p>{progress.plan}</p></details>}
    {progress.summary && <details><summary>Zwischenstand</summary><p>{progress.summary}</p></details>}
    {progress.draft && <details><summary>Ungeprüfter Entwurf</summary><p>{progress.draft}</p></details>}
    {onResume && <>
      <p>Mit neuem Budget fortsetzen · {PROVIDER_LABELS[progress.provider] ?? progress.provider} · Tokens geschätzt</p>
      <div className="endurance-row">
        <Budget limits={limits} onChange={setLimits} />
        <button type="button" className="primary" disabled={disabled} onClick={() => onResume(limits)}>Fortsetzen</button>
      </div>
    </>}
  </section>;
}
