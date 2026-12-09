import { useEffect, useRef, useState } from "react";
import { getBackend } from "../backend";
import { durationText, type ResearchStatus } from "../earnings";
import { useStore } from "../store";
import { AutopilotCard } from "./AutopilotCard";
import { PanelLink } from "./PanelLink";
import { PayoutPanel } from "./PayoutPanel";
import { WorkPlanner } from "./WorkPlanner";

const STATES = { idle: "Bereit", running: "Suche läuft", paused: "Websuche pausiert", stopped: "Gestoppt", finished: "Zeitbudget abgelaufen" };
/** Feste Zeitbudgets statt Zahl und Einheit; andere Zeiten nennt man James im Gespräch. */
const QUICK: [string, number][] = [["20 Min.", 1200], ["1 Std.", 3600], ["2 Std.", 7200]];

export function ResearchPanel({ initial }: { initial: ResearchStatus }) {
  const [report, setReport] = useState(initial);
  const [now, setNow] = useState(() => Math.floor(Date.now() / 1000));
  const [changing, setChanging] = useState(false);
  const [error, setError] = useState("");
  const revision = useRef(0);
  const web = useStore(s => s.settings.tool_permissions?.web !== false);
  const canDraft = useStore(s => s.settings.provider !== "mock" && !s.submitting && s.state !== "thinking");
  const send = useStore(s => s.send);
  const active = report.state === "running" || report.state === "paused";
  // Eine laufende Suche oder vorhandene Treffer zeigen die eigene Auswahl gleich offen.
  const [manual, setManual] = useState(() => active || initial.hits.length > 0);
  useEffect(() => { setReport(initial); setNow(Math.floor(Date.now() / 1000)); }, [initial]);
  useEffect(() => {
    if (!active || changing) return;
    let closed = false;
    let timer: ReturnType<typeof setTimeout>;
    const version = revision.current;
    const refresh = async () => {
      try {
        const next = await (await getBackend()).research("status");
        if (!closed && version === revision.current) { setReport(next); setError(""); }
      } catch (e) { if (!closed && version === revision.current) setError(String(e)); }
      if (!closed && version === revision.current) timer = setTimeout(refresh, 3000);
    };
    void refresh();
    const clock = setInterval(() => setNow(Math.floor(Date.now() / 1000)), 1000);
    return () => { closed = true; clearInterval(clock); clearTimeout(timer); };
  }, [active, changing, initial]);

  const change = async (action: "start" | "stop", budget?: number) => {
    revision.current++;
    setChanging(true);
    setError("");
    try {
      const next = await (await getBackend()).research(action, action === "start" ? budget : undefined);
      setNow(Math.floor(Date.now() / 1000));
      setReport(next);
    } catch (e) { setError(String(e)); }
    finally { setChanging(false); }
  };

  const remaining = () => active && report.deadline ? Math.max(0, report.deadline - Math.floor(Date.now() / 1000)) : null;
  const startWork = (url: string, source?: string) => {
    const left = remaining();
    const time = left === null ? "" : ` Mir bleiben noch ${durationText(left)}.`;
    const contest = source === "Superteam Earn" ? " Das ist ein Wettbewerb auf Superteam Earn: Hilf mir, einen starken eigenen Beitrag zu entwerfen, den ich selbst einreiche." : "";
    void send(`Ich will diesen Auftrag machen: ${url}${contest} Lies die Ausschreibung und erklär mir in einfachen Worten, was zu tun ist, wie viel es bringt und wie ich bezahlt werde.${time} Dann mach einen ersten Arbeitsentwurf und sag mir, was ich als Nächstes tun muss. Entwürfe bleiben im Chat.`).catch(() => {});
  };

  return <div className="research">
    <AutopilotCard />
    <details className="research-section" open={manual} onToggle={e => setManual((e.target as HTMLDetailsElement).open)}>
    <summary>Lieber selbst aussuchen</summary>
    <div className="research">
    <ol className="earn-steps" aria-label="So geht's">
      <li><span>1</span>Auftrag aussuchen</li>
      <li><span>2</span>Mit James erledigen</li>
      <li><span>3</span>Geld abholen</li>
    </ol>
    {active && report.deadline !== null && report.started !== null && <div className="research-state">
      <div className="earn-status"><strong role="status">{report.state === "paused" ? STATES.paused : `Sucht noch ${durationText(Math.max(0, report.deadline - now))}`}</strong>
        <button type="button" className="link-btn" disabled={changing} onClick={() => void change("stop")}>Stoppen</button></div>
      <progress aria-label="Verstrichene Suchzeit" max={report.deadline - report.started} value={Math.max(0, now - report.started)} />
    </div>}
    {!active && <div className="earn-start">
      <span>{report.state === "idle" ? "Wie lange hast du Zeit?" : `${STATES[report.state]}. Nochmal suchen:`}</span>
      {QUICK.map(([label, seconds]) => <button key={label} type="button" className="chip" disabled={changing || !web} onClick={() => void change("start", seconds)}>{label}</button>)}
    </div>}
    {report.demo && <p className="panel-note">Browservorschau: Die echte Suche läuft nur in der Desktop-App.</p>}
    {!web && <p className="panel-note">Aktiviere „Web &amp; Wetter“ in den Einstellungen, um Aufträge zu suchen.</p>}
    {error && <p role="alert">{error}</p>}
    {report.issue && <p role="status">{report.issue}</p>}
    {report.hits.length > 0 && <ul className="list research-hits">{report.hits.map((hit, i) => <li key={`${hit.url}-${i}`}>
      <strong className="earn-reward">{hit.reward}</strong>
      {hit.source && hit.source !== "GitHub" && <span className="earn-source">{hit.source}</span>}
      <span className="earn-title">{hit.title}</span>
      {hit.note && <small className="muted">{hit.note}</small>}
      <div className="setting-actions">
        {!report.demo && canDraft && web && <button type="button" className="primary" onClick={() => startWork(hit.url, hit.source)}>Loslegen</button>}
        <PanelLink href={hit.url}>Ansehen ↗</PanelLink>
      </div>
    </li>)}</ul>}
    {report.legacy_report && <p className="research-legacy">{report.legacy_report}</p>}
    {!report.demo && report.state !== "idle" && !report.issue && !report.legacy_report && !report.hits.length &&
      <p className="panel-note">{report.checked === null ? "James sucht gerade die ersten Aufträge …" : "Gerade nichts Passendes. James sucht alle 15 Minuten weiter."}</p>}
    </div>
    </details>
    <details className="research-section"><summary>Geld abholen</summary><PayoutPanel /></details>
    {!report.demo && <details className="research-section"><summary>Für Profis: Aufträge durchrechnen</summary>
      <WorkPlanner report={report} active={active} />
    </details>}
  </div>;
}
