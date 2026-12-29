import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { EnduranceJob } from "./Endurance";
import { getBackend } from "./backend";
import { openMoneyEngine } from "./Navigation";
import type { Job, JobStep } from "./types";
import { useWorkspaceDialog } from "./workspaceDialog";
import "./history.css";

const JOB_STATUS: Record<string, string> = {
  running: "Läuft", waiting: "Wartet", completed: "Abgeschlossen",
  failed: "Fehlgeschlagen", retried: "Wiederholt",
};

function stepStatus(step: JobStep): string {
  if (step.needs_clarification) return "Status offen";
  if (step.external_status === "user_retry") return "Zur Wiederholung vorgemerkt";
  if (step.external_status === "user_skip" || step.status === "skipped") return "Wird übersprungen";
  return ({ running: "Läuft", done: "Erledigt", error: "Fehler", denied: "Abgelehnt" } as Record<string, string>)[step.status] ?? step.status;
}

export function Jobs({ onClose }: { onClose: () => void }) {
  const dialog = useWorkspaceDialog();
  const [jobs, setJobs] = useState<Job[] | null>(null);
  const [loadError, setLoadError] = useState("");
  const [actionError, setActionError] = useState("");
  const [working, setWorking] = useState(false);
  const [refresh, setRefresh] = useState(0);

  useEffect(() => {
    let active = true;
    let request = 0;
    let unsubscribe: (() => void) | undefined;
    let timer: ReturnType<typeof setInterval> | undefined;
    void getBackend().then(backend => {
      if (!active) return;
      const load = async () => {
        const current = ++request;
        try {
          const rows = await backend.listJobs();
          if (!active || current !== request) return;
          setJobs(rows);
          setLoadError("");
        } catch (error) {
          if (active && current === request) setLoadError(String(error));
        }
      };
      unsubscribe = backend.onEvent(event => {
        if (event.type === "jobs_changed" || event.type === "confirm" || event.type === "confirm_resolved") void load();
      });
      void load();
      timer = setInterval(() => void load(), 5000);
    }).catch(error => { if (active) setLoadError(String(error)); });
    return () => {
      active = false;
      unsubscribe?.();
      clearInterval(timer);
    };
  }, [refresh]);

  async function act(action: (backend: Awaited<ReturnType<typeof getBackend>>) => Promise<unknown>) {
    if (working) return;
    setWorking(true);
    setActionError("");
    try { await action(await getBackend()); }
    catch (error) { setActionError(String(error)); }
    finally {
      setWorking(false);
      setRefresh(count => count + 1);
    }
  }

  return <dialog ref={dialog} className="settings history jobs" aria-labelledby="jobs-title"
    onCancel={event => { event.preventDefault(); onClose(); }}>
    <div className="settings-heading">
      <h2 id="jobs-title">Aufträge</h2>
      <button type="button" className="icon-btn" onClick={onClose} aria-label="Schließen"><X aria-hidden="true" /></button>
    </div>
    {loadError && <p className="settings-error" role="alert">{loadError}</p>}
    {actionError && <p className="settings-error" role="alert">{actionError}</p>}
    {jobs === null && !loadError && <p role="status">Aufträge werden geladen …</p>}
    {jobs?.length === 0 && <p>Hier erscheinen deine Aufträge.</p>}
    <div className="jobs-list">
      {jobs?.map(job => <details className="settings-group" key={job.id}>
        <summary>{job.endurance && "Ausdauer · "}{job.title} · {job.endurance && job.status === "failed" ? (job.current_step === "Pausiert" ? "Pausiert" : "Unterbrochen") : JOB_STATUS[job.status] ?? job.status}</summary>
        {job.endurance && <EnduranceJob progress={job.endurance} disabled={working}
          onResume={job.can_retry ? limits => void act(async b => { await b.retryJob(job.id, limits); onClose(); }) : undefined} />}
        {(!job.endurance || !["Pausiert", "Unterbrochen"].includes(job.current_step)) && <p>{job.current_step}</p>}
        {job.last_error && <p className="settings-error">{job.last_error}</p>}
        {job.open_approvals.length > 0 && <ul>
          {job.open_approvals.map(approval => <li key={approval.id}>{approval.title}</li>)}
        </ul>}
        {job.steps.length > 0 && <ul className="jobs-steps">
          {job.steps.map(step => <li key={step.id}>
            <strong>{step.label}</strong> · {stepStatus(step)}
            {step.detail && <p>{step.detail}</p>}
            {step.external_ref && step.external_ref !== step.detail && <p>{step.external_ref}</p>}
            {job.status === "failed" && step.needs_clarification && <div className="jobs-actions">
              <button type="button" disabled={working} onClick={() => void act(b => b.resolveJobAction(job.id, step.id, "skip"))}>Als erledigt markieren</button>
              <button type="button" disabled={working} onClick={() => void act(b => b.resolveJobAction(job.id, step.id, "retry"))}>Zur Wiederholung vormerken</button>
            </div>}
          </li>)}
        </ul>}
        <div className="jobs-actions">
          {job.can_cancel && <button type="button" disabled={working} onClick={() => void act(b => b.cancelJob(job.id))}>{job.endurance ? "Pausieren" : "Auftrag stoppen"}</button>}
          {job.status === "failed" && job.uncertain_actions > 0 && <button type="button" disabled={working} onClick={() => void act(b => b.checkJobActions(job.id))}>Unklare Schritte prüfen</button>}
          {job.can_retry && !job.endurance && <button type="button" disabled={working} onClick={() => void act(b => b.retryJob(job.id))}>Auftrag wiederholen</button>}
          {job.open_approvals.some(approval => approval.kind === "money_engine") &&
            <button type="button" onClick={() => { onClose(); openMoneyEngine(); }}>Freigaben in Money Engine öffnen</button>}
        </div>
      </details>)}
    </div>
  </dialog>;
}
