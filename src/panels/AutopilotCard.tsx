import { useEffect, useState } from "react";
import { Bot } from "lucide-react";
import { getBackend } from "../backend";
import { durationText, normalizeAutopilot } from "../earnings";
import { verifyAndSaveKey } from "../setupLogic";
import { useStore } from "../store";
import { PanelLink } from "./PanelLink";

const QUICK: [string, number][] = [["20 Min.", 1200], ["1 Std.", 3600], ["2 Std.", 7200]];
/** Klassischer Schlüssel mit genau dem Recht, das der Autopilot braucht: öffentliche Projekte forken und Pull Requests öffnen. */
const TOKEN_PAGE = "https://github.com/settings/tokens/new?scopes=public_repo&description=James%20Autopilot";
const BADGE: Record<string, string> = { eingereicht: "Eingereicht", übersprungen: "Übersprungen", fehlgeschlagen: "Fehler" };

/** Autopilot: James sucht, löst und reicht allein ein, während der Nutzer weg ist. */
export function AutopilotCard() {
  const status = useStore(s => s.autopilot);
  const hasKey = useStore(s => !!s.secrets.github);
  const provider = useStore(s => s.settings.provider as string);
  const [key, setKey] = useState("");
  const [working, setWorking] = useState(false);
  const [error, setError] = useState("");
  const [now, setNow] = useState(() => Math.floor(Date.now() / 1000));
  const running = status.state === "running";

  useEffect(() => {
    void getBackend().then(b => b.autopilot("status")).then(s => useStore.setState({ autopilot: normalizeAutopilot(s) })).catch(() => {});
  }, []);
  useEffect(() => {
    if (!running) return;
    const clock = setInterval(() => setNow(Math.floor(Date.now() / 1000)), 1000);
    return () => clearInterval(clock);
  }, [running]);

  const act = async (work: () => Promise<void>) => {
    setWorking(true); setError("");
    try { await work(); } catch (e) { setError(e instanceof Error ? e.message : String(e)); } finally { setWorking(false); }
  };
  const command = (action: "start" | "stop", seconds?: number) => act(async () => {
    const next = await (await getBackend()).autopilot(action, seconds);
    useStore.setState({ autopilot: normalizeAutopilot(next) });
    setNow(Math.floor(Date.now() / 1000));
  });
  const saveKey = () => act(async () => {
    const backend = await getBackend();
    await verifyAndSaveKey(backend, "github", key);
    const boot = await backend.bootstrap();
    useStore.setState({ secrets: boot.secrets ?? {} });
    setKey("");
  });

  const demo = !!status.demo;
  const needsModel = !demo && (provider === "ollama" || provider === "lmstudio" || provider === "mock");
  const needsKey = !demo && !hasKey;
  const left = running && status.deadline !== null ? Math.max(0, status.deadline - now) : 0;
  const results = status.results.slice(0, 6);

  return <section className="autopilot" aria-label="Autopilot">
    <div className="autopilot-head">
      <Bot aria-hidden="true" />
      <div><h4>Autopilot</h4><p>James arbeitet allein: sucht Aufträge, löst kleine davon und reicht bis zu {status.limit} ein. Du kannst weg.</p></div>
    </div>
    {running ? <div className="research-state">
      <div className="earn-status"><strong role="status">Arbeitet noch {durationText(left)}</strong>
        <button type="button" className="link-btn" disabled={working} onClick={() => void command("stop")}>Stoppen</button></div>
      {status.started !== null && status.deadline !== null &&
        <progress aria-label="Verstrichene Zeit" max={status.deadline - status.started} value={Math.max(0, now - status.started)} />}
      <span className="autopilot-step">{status.step}</span>
      <small>Eingereicht: {status.submitted} von {status.limit}</small>
    </div>
    : needsModel ? <p className="panel-note">Der Autopilot braucht ChatGPT oder einen API-Schlüssel. Die KI auf diesem PC ist für echte Aufträge zu schwach. Wechsle den Anbieter in den Einstellungen.</p>
    : needsKey ? <div className="autopilot-key">
      <p className="panel-note">Einmalig: Damit James unter deinem Namen einreichen darf, braucht er einen GitHub-Schlüssel mit dem Recht „public_repo“.</p>
      <label>GitHub-Schlüssel<input type="password" autoComplete="off" value={key} onChange={e => setKey(e.target.value)} placeholder="ghp_…" /></label>
      <div className="setting-actions">
        <PanelLink href={TOKEN_PAGE}>Schlüssel erstellen ↗</PanelLink>
        <button type="button" className="primary" disabled={working || !key.trim()} onClick={() => void saveKey()}>Prüfen und speichern</button>
      </div>
    </div>
    : <>
      <div className="earn-start">
        <span>{status.state === "idle" ? "Wie lange bist du weg?" : "Nochmal starten:"}</span>
        {QUICK.map(([label, seconds]) => <button key={label} type="button" className="chip" disabled={working} onClick={() => void command("start", seconds)}>{label}</button>)}
      </div>
      {status.state !== "idle" && status.step && <p className="panel-note">{status.step}</p>}
      <p className="panel-note">Reicht unter deinem GitHub-Namen ein, höchstens {status.limit} pro Lauf, mit Hinweis auf KI-Hilfe. Fremder Code läuft nie auf deinem PC.</p>
    </>}
    {demo && <p className="panel-note">Browservorschau: zeigt nur den Ablauf und reicht nichts ein.</p>}
    {error && <p role="alert">{error}</p>}
    {results.length > 0 && <ul className="autopilot-results">{results.map((r, i) => <li key={`${r.url}-${i}`} className={`result-${r.status === "eingereicht" ? "ok" : r.status === "fehlgeschlagen" ? "bad" : "skip"}`}>
      <span className="autopilot-badge">{BADGE[r.status] ?? r.status}</span>
      <span className="autopilot-title">{r.reward && <strong>{r.reward}</strong>} {r.title}</span>
      {r.pr ? <PanelLink href={r.pr}>Pull Request ansehen ↗</PanelLink> : r.url ? <PanelLink href={r.url}>Auftrag ansehen ↗</PanelLink> : null}
      {r.detail && <small>{r.detail}</small>}
    </li>)}</ul>}
  </section>;
}
