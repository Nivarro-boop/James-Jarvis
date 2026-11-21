import { useEffect, useRef, useState } from "react";
import { getBackend } from "../backend";
import { budgetSeconds, durationText, type ResearchStatus } from "../earnings";
import { useStore } from "../store";
import { PanelLink } from "./PanelLink";
import { PayoutPanel } from "./PayoutPanel";
import { WorkPlanner } from "./WorkPlanner";

const STATES = { idle: "Bereit", running: "Suche läuft", paused: "Websuche pausiert", stopped: "Gestoppt", finished: "Zeitbudget abgelaufen" };
const localTime = (seconds: number) => new Date(seconds * 1000).toLocaleString("de-AT", { dateStyle: "short", timeStyle: "medium" });

export function ResearchPanel({ initial }: { initial: ResearchStatus }) {
  const [report, setReport] = useState(initial);
  const [value, setValue] = useState("2");
  const [unit, setUnit] = useState(3600);
  const [now, setNow] = useState(() => Math.floor(Date.now() / 1000));
  const [changing, setChanging] = useState(false);
  const [error, setError] = useState("");
  const revision = useRef(0);
  const web = useStore(s => s.settings.tool_permissions?.web !== false);
  const canDraft = useStore(s => s.settings.provider !== "mock" && !s.submitting && s.state !== "thinking");
  const send = useStore(s => s.send);
  const active = report.state === "running" || report.state === "paused";
  const budget = budgetSeconds(value, unit);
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

  const change = async (action: "start" | "stop") => {
    revision.current++;
    setChanging(true);
    setError("");
    try {
      const next = await (await getBackend()).research(action, action === "start" && budget ? budget : undefined);
      setNow(Math.floor(Date.now() / 1000));
      setReport(next);
    } catch (e) { setError(String(e)); }
    finally { setChanging(false); }
  };

  return <div className="research">
    <p className="panel-note">{report.demo ? "Browservorschau · Die Live-Suche läuft in der Desktop-App." : "Öffentliche GitHub-Aufträge mit ausgeschriebener Prämie. James prüft sie bei geöffneter App alle 15 Minuten."}</p>
    {report.state !== "idle" && <div className="research-state">
      <strong role="status">{STATES[report.state]}</strong>
      {active && report.deadline !== null && report.started !== null && <>
        <span>Noch {durationText(Math.max(0, report.deadline - now))}</span>
        <progress aria-label="Verstrichene Suchzeit" max={report.deadline - report.started} value={Math.max(0, now - report.started)} />
        <small>Geplantes Ende am {localTime(report.deadline)}</small>
      </>}
    </div>}
    {active
      ? <button type="button" className="chip" disabled={changing} onClick={() => void change("stop")}>Suche stoppen</button>
      : <form className="research-budget" onSubmit={e => { e.preventDefault(); if (budget && web && !changing) void change("start"); }}>
          <label>Zeitbudget<input value={value} inputMode="decimal" required onChange={e => setValue(e.target.value)} /></label>
          <label>Einheit<select aria-label="Einheit" value={unit} onChange={e => setUnit(Number(e.target.value))}>
            <option value={1}>Sekunden</option><option value={60}>Minuten</option><option value={3600}>Stunden</option><option value={86400}>Tage</option><option value={604800}>Wochen</option>
          </select></label>
          <button className="primary" disabled={changing || !budget || !web}>{report.demo ? "Zeitbudget testen" : "Suche starten"}</button>
        </form>}
    {!web && <p className="panel-note">Aktiviere „Web &amp; Wetter“ in den Einstellungen, um Aufträge zu suchen.</p>}
    {error && <p role="alert">{error}</p>}
    {report.issue && <p role="status">{report.issue}</p>}
    {report.checked !== null && <p className="panel-note">Letzte Abfrage am {localTime(report.checked)}</p>}
    {!report.demo && <details className="research-section"><summary>Aufträge vergleichen</summary>
      <WorkPlanner report={report} active={active} />
    </details>}
    <details className="research-section"><summary>Geld auszahlen</summary><PayoutPanel /></details>
    {report.hits.length > 0 && <ul className="list research-hits">{report.hits.map(hit => <li key={hit.url}>
      <strong>{hit.reward}</strong>
      <PanelLink href={hit.url}>{hit.title}</PanelLink>
      {!report.demo && canDraft && web && <><button type="button" className="chip" onClick={() => {
        void send(`Lies diese Ausschreibung und entwirf hier im Chat eine kurze Anfrage an den Auftraggeber. Nenne Lieferumfang, ausgeschriebene Prämie und offene Fragen. ${hit.url}`).catch(() => {});
      }}>Anfrage entwerfen</button>
      <button type="button" className="chip" onClick={() => {
        const remaining = active && report.deadline ? Math.max(0, report.deadline - Math.floor(Date.now() / 1000)) : null;
        const time = remaining === null ? "" : ` Die Restzeit beträgt ${durationText(remaining)}.`;
        void send(`Lies die Ausschreibung ${hit.url} und prüfe Lieferumfang, Annahmekriterien und Zahlungsweg anhand der Quelle.${time} Erstelle hier im Chat einen konkreten ersten Arbeitsentwurf, soweit die Angaben reichen. Benenne fehlende Unterlagen oder nötige Tests. Entwürfe bleiben im Chat.`).catch(() => {});
      }}>Arbeitsentwurf erstellen</button></>}
    </li>)}</ul>}
    {report.legacy_report && <p className="research-legacy">{report.legacy_report}</p>}
    {!report.demo && report.state !== "idle" && !report.issue && !report.legacy_report && !report.hits.length &&
      <p className="panel-note">{report.checked === null ? "Bisher keine abgeschlossene Abfrage." : "Keine passenden Aufträge in der letzten Abfrage."}</p>}
  </div>;
}

