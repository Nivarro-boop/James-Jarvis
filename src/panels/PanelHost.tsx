// Zeigt die Panels, die Tools öffnen. Unbekannte Arten fallen auf eine generische Ansicht zurück.

import { useStore } from "../store";
import type { Panel } from "../types";

export function PanelHost() {
  const panels = useStore((s) => s.panels);
  const close = useStore((s) => s.closePanel);
  if (panels.length === 0) return null;
  return (
    <div className="panels">
      {panels.map((p) => (
        <section key={p.id} className={`panel panel-${p.kind}`}>
          <header>
            <h2>{p.title}</h2>
            <button className="icon-btn" onClick={() => close(p.id)} aria-label="Panel schließen">
              ×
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

/** Rounded number, or a dash when a tool sent no usable value. */
function num(value: unknown): string {
  return typeof value === "number" && Number.isFinite(value) ? String(Math.round(value)) : "–";
}

function Body({ panel }: { panel: Panel }) {
  const d = panel.data ?? {};
  switch (panel.kind) {
    case "weather":
      return (
        <div className="weather">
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
        </div>
      );
    case "clock":
      return (
        <div className="clock">
          <div className="clock-time">{d.time}</div>
          <div className="muted">{d.date}</div>
        </div>
      );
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
