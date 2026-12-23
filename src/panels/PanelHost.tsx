// Zeigt die Panels, die Tools öffnen. Unbekannte Arten fallen auf eine generische Ansicht zurück.

import { lazy, Suspense, useEffect, useState } from "react";
import { Maximize2, Minimize2, X } from "lucide-react";
import { PanelLink as Link } from "./PanelLink";
import { ResearchPanel } from "./ResearchPanel";
import { WorkPlan } from "./WorkPlanner";
import { PayoutPanel } from "./PayoutPanel";
import { FlashcardsPanel } from "./Flashcards";
import { QuizPanel } from "./Quiz";
import { ExplainPanel } from "./Explain";
import { LearnHub } from "./LearnHub";
import { StudyTimer } from "./StudyTimer";
import { AgentsPanel, LocalFiles } from "./AgentsPanel";
import { RemindersPanel } from "./Reminders";
import { RoutinesPanel, SkillsPanel } from "./Learned";
import { WalletPanel, CalendarPanel } from "./WalletPanel";
import { MoneyEnginePanel } from "./MoneyEngine";
import { useStore } from "../store";
import type { Panel } from "../types";

const WeatherGlobe = lazy(() => import("./WeatherGlobe").then(module => ({ default: module.WeatherGlobe })));

export function PanelHost() {
  const panels = useStore((s) => s.panels);
  const close = useStore((s) => s.closePanel);
  const focusId = useStore(s => s.focusedPanel);
  const setFocusId = useStore(s => s.focusPanel);
  const focused = panels.find(p => p.id === focusId);
  const first = panels[0];
  useEffect(() => {
    if (first && ["learn", "quiz", "flashcards", "explain", "study_timer"].includes(first.kind)) {
      document.querySelector(".panels > .panel:first-child")?.scrollIntoView({ block: "start" });
    }
  }, [first?.id]);
  if (panels.length === 0) return null;
  return (
    <div className={focused ? "panels panel-focus" : "panels"}>
      {panels.map((p) => (
        <section key={p.id} hidden={!!focused && p.id !== focusId} className={`panel panel-${p.kind}`}>
          <header>
            <h2>{p.title}</h2>
            <button className="icon-btn panel-expand" aria-pressed={!!focused} aria-label={focused ? "Zur Übersicht" : "Großansicht"} title={focused ? "Zur Übersicht" : "Großansicht"} onClick={() => setFocusId(focused ? null : p.id)}>{focused ? <Minimize2 /> : <Maximize2 />}</button>
            <button className="icon-btn" onClick={() => close(p.id)} aria-label="Panel schließen">
              <X />
            </button>
          </header>
          <div className="panel-body">
            <Body panel={p} />
          </div>
        </section>
      ))}
    </div>
  );
}

const EURO = new Intl.NumberFormat("de-DE", { minimumFractionDigits: 2, maximumFractionDigits: 2 });

/** Amount with two decimals, or a dash when a tool sent no usable value. */
function money(value: unknown): string {
  return typeof value === "number" && Number.isFinite(value) ? EURO.format(value) : "–";
}

/** Rounded number, or a dash when a tool sent no usable value. */
function num(value: unknown): string {
  return typeof value === "number" && Number.isFinite(value) ? String(Math.round(value)) : "–";
}

// Die Uhr läuft im Panel weiter, statt bei der Abfragezeit stehenzubleiben.
function LiveClock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = setInterval(() => setNow(new Date()), 1000);
    return () => clearInterval(timer);
  }, []);
  return (
    <div className="clock">
      <div className="clock-time">
        {now.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" })}
        <span className="clock-sec">{String(now.getSeconds()).padStart(2, "0")}</span>
      </div>
      <div className="muted">{now.toLocaleDateString("de-DE", { weekday: "long", day: "2-digit", month: "long", year: "numeric" })}</div>
    </div>
  );
}

function Body({ panel }: { panel: Panel }) {
  const d = panel.data ?? {};
  switch (panel.kind) {
    case "wallet":
      return <WalletPanel initial={d} />;
    case "calendar":
      return <CalendarPanel events={d.events ?? []} />;
    case "earning_research":
      return <ResearchPanel initial={d} />;
    case "paid_work_plan":
      return <WorkPlan plan={d} />;
    case "payout_options":
      return <PayoutPanel initial={d} />;
    case "flashcards":
      return <FlashcardsPanel initial={d} />;
    case "quiz":
      return <QuizPanel initial={d} />;
    case "explain":
      return <ExplainPanel initial={d} />;
    case "learn":
      return <LearnHub initial={d} />;
    case "study_timer":
    case "timer":
      return <StudyTimer initial={d} />;
    case "agents":
      return <AgentsPanel data={d} />;
    case "local_files":
      return <LocalFiles data={d} />;
    case "reminders":
      return <RemindersPanel data={d} />;
    case "skills":
      return <SkillsPanel data={d} />;
    case "money_engine":
      return <MoneyEnginePanel data={d} />;
    case "routines":
      return <RoutinesPanel data={d} />;
    case "weather":
      return (
        <div className="weather">
          {Number.isFinite(d.lat) && Number.isFinite(d.lon) && <Suspense fallback={null}><WeatherGlobe lat={d.lat} lon={d.lon} city={d.city} /></Suspense>}
          <div className="weather-main">
            <span className="weather-icon">{d.icon}</span>
            <span className="weather-temp">{num(d.temp)}°</span>
          </div>
          <div className="weather-desc">{d.desc}</div>
          <dl className="facts">
            <div><dt>Gefühlt</dt><dd>{num(d.feels)}°</dd></div>
            <div><dt>Wind</dt><dd>{num(d.wind)} km/h</dd></div>
            <div><dt>Feuchte</dt><dd>{num(d.humidity)} %</dd></div>
          </dl>
          {Array.isArray(d.tips) && d.tips.length > 0 && <p className="weather-tips">{d.tips.join(" · ")}</p>}
          {Array.isArray(d.days) && d.days.length > 1 && <ul className="weather-days">
            {d.days.map((day: any) => <li key={day.date}>
              <span>{day.weekday}</span><span aria-hidden="true">{day.icon}</span>
              <span>{num(day.min)}° / {num(day.max)}°</span><small className="muted">{num(day.rain_chance)} % Regen</small>
            </li>)}
          </ul>}
        </div>
      );
    case "clock":
      return <LiveClock />;
    case "calc":
      return (
        <div className="calc">
          <div className="muted">{d.expr}</div>
          <div className="calc-result">{d.result}</div>
        </div>
      );
    case "notes":
      return (
        <ul className="list">
          {(d.notes ?? []).map((n: any) => (
            <li key={n.id}>
              <span>{n.text}</span>
              <small className="muted">{n.created}</small>
            </li>
          ))}
          {(d.notes ?? []).length === 0 && <li className="muted">Keine Notizen.</li>}
        </ul>
      );
    case "tasks": {
      const tasks: any[] = d.tasks ?? [];
      const open = tasks.filter((t) => !t.done).length;
      return (
        <>
          {tasks.length > 0 && <p className="panel-note">{open} offen · {tasks.length - open} erledigt</p>}
          <ul className="list">
            {tasks.map((t) => (
              <li key={t.id} className={t.done ? "task done" : "task"}>
                <span className="task-mark" aria-hidden="true">{t.done ? "✓" : ""}</span>
                <span className="task-text">{t.text}</span>
                <small className="muted">#{t.id}</small>
              </li>
            ))}
            {tasks.length === 0 && <li className="muted">Keine Aufgaben.</li>}
          </ul>
        </>
      );
    }
    case "shopping": {
      const items: any[] = d.items ?? [];
      const open = items.filter((t) => !t.done).length;
      return (
        <>
          {items.length > 0 && <p className="panel-note">{open} offen · {items.length - open} im Wagen</p>}
          <ul className="list">
            {items.map((t) => (
              <li key={t.id} className={t.done ? "task done" : "task"}>
                <span className="task-mark" aria-hidden="true">{t.done ? "✓" : ""}</span>
                <span className="task-text">{t.text}</span>
              </li>
            ))}
            {items.length === 0 && <li className="muted">Die Einkaufsliste ist leer.</li>}
          </ul>
        </>
      );
    }
    case "school": {
      const items: any[] = d.items ?? [];
      const open = items.filter((t) => !t.done);
      const exams = open.filter((t) => t.kind === "exam").length;
      return (
        <>
          {items.length > 0 && <p className="panel-note">{open.length - exams} Hausaufgaben · {exams} Prüfungen offen</p>}
          <ul className="list school-list">
            {items.map((t) => (
              <li key={t.id} className={`task${t.done ? " done" : ""}${t.kind === "exam" ? " exam" : ""}`}>
                <span className="task-mark" aria-hidden="true">{t.done ? "✓" : t.kind === "exam" ? "!" : ""}</span>
                <span className="task-text">
                  <strong>{t.subject}</strong> {t.kind === "exam" ? "Prüfung" : ""} {t.text}
                  <small className={t.late && !t.done ? "late" : "muted"}>{t.when} · {t.countdown}</small>
                  {t.study && <small>Heute lernen: {t.study}</small>}
                </span>
              </li>
            ))}
            {items.length === 0 && <li className="muted">Keine Hausaufgaben oder Prüfungen.</li>}
          </ul>
        </>
      );
    }
    case "income": {
      const entries: any[] = d.entries ?? [];
      return (
        <>
          <div className="income-total">{money(d.total)}</div>
          <p className="panel-note">{entries.length} {entries.length === 1 ? "Eintrag" : "Einträge"} seit {d.since}</p>
          <ul className="list">
            {entries.map((e) => (
              <li key={e.id}>
                <span>{e.source}<small className="muted"> · {e.date}</small></span>
                <span className="amount">{money(e.amount)}</span>
              </li>
            ))}
            {entries.length === 0 && <li className="muted">Keine Einnahmen.</li>}
          </ul>
        </>
      );
    }
    case "memory": {
      const entries: any[] = d.entries ?? [];
      return (
        <>
          {entries.length > 0 && <p className="panel-note">{entries.length} {entries.length === 1 ? "Eintrag" : "Einträge"} · steht James in jedem Gespräch zur Verfügung</p>}
          <ul className="list">
            {entries.map((e) => (
              <li key={e.id}>
                <span>{e.fact}</span>
                <small className="muted">#{e.id}</small>
              </li>
            ))}
            {entries.length === 0 && <li className="muted">Noch nichts gemerkt.</li>}
          </ul>
        </>
      );
    }
    case "web_results": {
      const hits: any[] = d.hits ?? [];
      return (
        <>
          <p className="panel-note">{typeof d.note === "string" ? d.note : `${hits.length} Treffer für „${d.query}“ · im Hintergrund gesucht`}</p>
          <ul className="list web-hits">
            {hits.map((h, i) => (
              <li key={i}>
                <span><Link href={h.url}>{h.title}</Link><small className="muted">{(() => { try { return new URL(h.url).host; } catch { return ""; } })()}</small><small>{h.snippet}</small></span>
              </li>
            ))}
            {hits.length === 0 && <li className="muted">Keine Treffer.</li>}
          </ul>
        </>
      );
    }
    case "web_page":
      return (
        <div className="web-page">
          <h3><Link href={d.url}>{d.title || d.url}</Link></h3>
          <p className="panel-note">{(() => { try { return new URL(d.url).host; } catch { return ""; } })()} · im Hintergrund gelesen</p>
          <p className="web-excerpt">{d.excerpt}</p>
        </div>
      );
    case "files": {
      const files: any[] = d.files ?? [];
      return (
        <ul className="list web-hits">
          {files.map((f) => (
            <li key={f.id}>
              <span><Link href={f.webViewLink ?? ""}>{f.name}</Link><small className="muted">{String(f.mimeType ?? "").replace("application/vnd.google-apps.", "Google ").replace("application/", "")} · {String(f.modifiedTime ?? "").slice(0, 10)}</small></span>
            </li>
          ))}
          {files.length === 0 && <li className="muted">Keine Dateien.</li>}
        </ul>
      );
    }
    case "limit":
      return (
        <div>
          <p>{d.message}</p>
          <p className="muted">Limit pro App einstellbar: ChatGPT → Einstellungen → Nutzung.</p>
        </div>
      );
    default:
      return <pre className="raw">{JSON.stringify(d, null, 2)}</pre>;
  }
}
