// Hilfsagenten: Jede Teilaufgabe als Karte mit Live-Status, den letzten Werkzeugschritten und dem Ergebnis.

import { useMemo, useState, type MouseEvent } from "react";
import { Bot, Check, ChevronDown, LoaderCircle, X } from "lucide-react";
import { getBackend } from "../backend";
import { renderMarkdown } from "../markdown";
import { useStore } from "../store";

interface Step { id: string; label: string; status: string }
interface AgentTask { title: string; status: "running" | "done" | "error"; steps: Step[]; result: string }

/** Links im Ergebnis öffnen den Systembrowser statt das App-Fenster. */
function openLink(e: MouseEvent<HTMLElement>) {
  const link = (e.target as HTMLElement).closest("a");
  if (!link) return;
  e.preventDefault();
  const href = link.getAttribute("href") ?? "";
  if (!/^https?:\/\//i.test(href)) return;
  void getBackend().then(b => b.openUrl(href)).catch(error => useStore.setState({ error: String(error) }));
}

function TaskCard({ task, index }: { task: AgentTask; index: number }) {
  const [open, setOpen] = useState(false);
  const html = useMemo(() => renderMarkdown(task.result || ""), [task.result]);
  const steps = task.steps.slice(-3);
  const Icon = task.status === "running" ? LoaderCircle : task.status === "done" ? Check : X;
  return <li className={`agent-card agent-${task.status}`} style={{ animationDelay: `${index * 70}ms` }}>
    <div className="agent-head">
      <span className="agent-badge" aria-hidden="true"><Bot /><b>{index + 1}</b></span>
      <strong>{task.title}</strong>
      <span className="agent-status" title={task.status === "running" ? "Arbeitet" : task.status === "done" ? "Fertig" : "Fehlgeschlagen"}><Icon /></span>
    </div>
    {task.status === "running" && <div className="agent-scan" aria-hidden="true" />}
    {steps.length > 0 && <ul className="agent-steps">
      {steps.map(step => <li key={step.id} className={`step-${step.status}`}>{step.label}</li>)}
    </ul>}
    {task.result && <>
      <div className={open ? "agent-result open jarvis" : "agent-result jarvis"} onClick={openLink} dangerouslySetInnerHTML={{ __html: html }} />
      {task.result.length > 220 && <button type="button" className="agent-more" aria-expanded={open} onClick={() => setOpen(o => !o)}>
        {open ? "Weniger" : "Ganzes Ergebnis"}<ChevronDown /></button>}
    </>}
  </li>;
}

export function AgentsPanel({ data }: { data: any }) {
  const tasks: AgentTask[] = Array.isArray(data?.tasks) ? data.tasks : [];
  const finished = tasks.filter(t => t.status !== "running").length;
  return <div className={finished === tasks.length ? "agents finished" : "agents"}>
    <div className="agents-summary">
      <span className="agents-orbit" aria-hidden="true"><i /><i /><i /></span>
      <p>{finished === tasks.length ? `${tasks.length} Hilfsagenten fertig` : `${tasks.length - finished} von ${tasks.length} arbeiten gleichzeitig`}</p>
      <div className="learn-progress" role="progressbar" aria-valuemin={0} aria-valuemax={tasks.length} aria-valuenow={finished}>
        <i style={{ width: `${tasks.length ? (finished / tasks.length) * 100 : 0}%` }} />
      </div>
    </div>
    <ol className="agent-list">{tasks.map((task, i) => <TaskCard key={i} task={task} index={i} />)}</ol>
  </div>;
}

export function LocalFiles({ data }: { data: any }) {
  const files: any[] = Array.isArray(data?.files) ? data.files : [];
  const size = (bytes: number) => bytes >= 1_048_576 ? `${(bytes / 1_048_576).toFixed(1).replace(".", ",")} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return <>
    <p className="panel-note">{files.length} {files.length === 1 ? "Treffer" : "Treffer"} für „{data?.query}“ · nur Namen, kein Inhalt gelesen</p>
    <ul className="list web-hits">
      {files.map(f => <li key={f.path}>
        <span><strong className="file-name">{f.name}</strong><small className="muted" title={f.path}>{f.path}</small></span>
        <small className="muted file-meta">{size(Number(f.size) || 0)}<br />{f.modified}</small>
      </li>)}
    </ul>
  </>;
}
