import { useEffect, useState, type ReactNode } from "react";
import { Bot, Check, Circle } from "lucide-react";
import { getBackend } from "../backend";
import { durationText, moneyText, normalizeAutopilot, PAY_STEPS, payStep, type Ledger } from "../earnings";
import { verifyAndSaveKey } from "../setupLogic";
import { useStore } from "../store";
import { PanelLink } from "./PanelLink";

const QUICK: [string, number][] = [["20 Min.", 1200], ["1 Std.", 3600], ["2 Std.", 7200]];
/** Klassischer Schlüssel mit genau dem Recht, das der Autopilot braucht: öffentliche Projekte forken und Pull Requests öffnen. */
const TOKEN_PAGE = "https://github.com/settings/tokens/new?scopes=public_repo&description=James%20Autopilot";
const BADGE: Record<string, string> = { eingereicht: "Eingereicht", übersprungen: "Übersprungen", fehlgeschlagen: "Fehler" };
const ALGORA = "https://algora.io/user/transactions";

/** Der ganze Weg bis aufs Bankkonto; erledigte Schritte sind abgehakt, soweit James sie sehen kann. */
function MoneyPath({ model, github, sent, accepted, paid }: { model: boolean; github: boolean; sent: boolean; accepted: boolean; paid: boolean }) {
  const steps: [boolean | null, string, ReactNode][] = [
    [model, "Starke KI wählen: ChatGPT oder API-Schlüssel (Einstellungen).", null],
    [github, "GitHub-Schlüssel speichern (oben, einmalig).", null],
    [null, "Auf algora.io mit GitHub anmelden und die Auszahlung aufs Bankkonto einrichten (über Stripe). Das kann nur du.", <PanelLink key="a" href="https://algora.io">algora.io öffnen ↗</PanelLink>],
    [sent, "Autopilot laufen lassen: „Autopilot 2h“.", null],
    [accepted, "Ein Projekt nimmt deinen Pull Request an. Das dauert oft Tage.", null],
    [paid, "Algora zahlt die Prämie. Dort überweist du sie auf dein Bankkonto.", <PanelLink key="t" href={ALGORA}>Algora-Transaktionen ↗</PanelLink>],
  ];
  return <ol className="money-path">
    {steps.map(([done, text, link], i) => <li key={i} className={done ? "done" : ""}>
      <span aria-hidden="true">{done ? <Check /> : <Circle />}</span>
      <span>{text}{link && <> {link}</>}{done === null && <small> · Selbst prüfen</small>}</span>
    </li>)}
  </ol>;
}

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
  const sent = status.results.filter(r => r.status === "eingereicht");
  const accepted = sent.some(r => payStep(r.pay) >= 1);
  const paid = sent.some(r => payStep(r.pay) >= 2);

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
    {status.works.length > 0 && <div className="autopilot-works">
      <strong>Bewährt, wird bevorzugt</strong>
      <ul>{status.works.map(w => <li key={w.repo}>{w.repo}: {w.paid > 0 && `${w.paid} bezahlt`}{w.paid > 0 && w.accepted > 0 && ", "}{w.accepted > 0 && `${w.accepted} angenommen`} von {w.sent}</li>)}</ul>
    </div>}
    <Cash ledger={status.ledger} flatRate={provider === "chatgpt"} disabled={working} onChange={(selfFunded, percent, price) => void act(async () => {
      const next = await (await getBackend()).autopilotConfig(selfFunded, percent, price);
      useStore.setState({ autopilot: normalizeAutopilot(next) });
    })} />
    <details className="money-help" open={sent.length === 0}>
      <summary>So kommst du zu deinem Geld</summary>
      <MoneyPath model={demo || !needsModel} github={demo || hasKey} sent={sent.length > 0} accepted={accepted} paid={paid} />
    </details>
    {sent.length > 0 && <div className="setting-actions">
      <button type="button" disabled={working} onClick={() => void act(async () => {
        const next = await (await getBackend()).autopilot("check");
        useStore.setState({ autopilot: normalizeAutopilot(next) });
      })}>Geld-Stand prüfen</button>
      {paid && <PanelLink href={ALGORA}>Geld bei Algora abholen ↗</PanelLink>}
    </div>}
    {error && <p role="alert">{error}</p>}
    {results.length > 0 && <ul className="autopilot-results">{results.map((r, i) => <li key={`${r.url}-${i}`} className={`result-${r.status === "eingereicht" ? "ok" : r.status === "fehlgeschlagen" ? "bad" : "skip"}`}>
      <span className="autopilot-badge">{BADGE[r.status] ?? r.status}</span>
      <span className="autopilot-title">{r.reward && <strong>{r.reward}</strong>} {r.title}</span>
      {r.pr ? <PanelLink href={r.pr}>Pull Request ansehen ↗</PanelLink> : r.url ? <PanelLink href={r.url}>Auftrag ansehen ↗</PanelLink> : null}
      {r.status === "eingereicht" && <PayTrack pay={r.pay} />}
      {r.detail && <small>{r.detail}</small>}
    </li>)}</ul>}
  </section>;
}

/** Eingereicht → Angenommen → Bezahlt, mit dem erreichten Schritt hervorgehoben. */
function PayTrack({ pay }: { pay: string }) {
  const step = payStep(pay);
  if (step < 0) return <span className="pay-track rejected">Abgelehnt: kein Geld für diesen Auftrag.</span>;
  return <span className="pay-track" aria-label={`Geld-Stand: ${PAY_STEPS[step]}`}>
    {PAY_STEPS.map((label, i) => <span key={label} className={i <= step ? "reached" : ""}>{label}</span>)}
  </span>;
}

/** Kasse: Was reinkam, was die KI gekostet hat, und ob James mit dem Überschuss selbst neue Läufe startet. */
function Cash({ ledger, flatRate, disabled, onChange }: { ledger: Ledger; flatRate: boolean; disabled: boolean;
  onChange: (selfFunded: boolean, percent: number, price: number) => void }) {
  const [price, setPrice] = useState(String(ledger.price_per_million).replace(".", ","));
  const [dirty, setDirty] = useState(false);
  // Neuer Wert vom Kern übernimmt das Feld, solange man nicht gerade selbst tippt.
  useEffect(() => { if (!dirty) setPrice(String(ledger.price_per_million).replace(".", ",")); }, [ledger.price_per_million, dirty]);
  const income = Object.entries(ledger.income);
  const savePrice = () => {
    if (!dirty) return;
    setDirty(false);
    const value = Number(price.replace(",", "."));
    if (Number.isFinite(value) && value >= 0 && value <= 200 && value !== ledger.price_per_million) onChange(ledger.self_funded, ledger.percent, value);
  };
  return <div className="autopilot-cash">
    <div className="cash-row">
      <span><small>Einnahmen</small><strong>{income.length ? income.map(([c, cents]) => moneyText(cents, c)).join(" · ") : "noch keine"}</strong></span>
      <span><small>KI-Kosten (Schätzung)</small><strong>{flatRate && !ledger.costs_usd ? "im ChatGPT-Plan" : moneyText(ledger.costs_usd, "USD")}</strong></span>
      <span><small>Topf für neue Läufe</small><strong className={ledger.pool_usd > 0 ? "cash-plus" : ""}>{moneyText(Math.max(0, ledger.pool_usd), "USD")}</strong></span>
    </div>
    <label className="check"><input type="checkbox" checked={ledger.self_funded} disabled={disabled}
      onChange={e => onChange(e.target.checked, ledger.percent, ledger.price_per_million)} />
      Mehr KI-Leistung aus Einnahmen: Ist Geld im Topf, startet James selbst einen 2-Stunden-Lauf, höchstens einmal am Tag.</label>
    {ledger.self_funded && <div className="cash-settings">
      <label>Anteil der Einnahmen<select value={ledger.percent} disabled={disabled} onChange={e => onChange(true, Number(e.target.value), ledger.price_per_million)}>
        {[25, 50, 75, 100].map(p => <option key={p} value={p}>{p} %</option>)}</select></label>
      {!flatRate && <label>KI-Preis je 1 Mio. Tokens (USD)<input inputMode="decimal" value={price} disabled={disabled}
        onChange={e => { setPrice(e.target.value); setDirty(true); }} onBlur={savePrice} /></label>}
    </div>}
    {ledger.entries.length > 0 && <ul className="cash-entries">{ledger.entries.slice(0, 5).map((e, i) => <li key={i} className={e.kind === "einnahme" ? "cash-plus" : ""}>
      <span>{e.kind === "einnahme" ? "+" : "−"}{moneyText(e.cents, e.currency)}</span><small>{e.text}</small></li>)}</ul>}
    <p className="panel-note">James gibt nie selbst Geld aus. Der Topf bestimmt nur, ob er weitere Läufe startet; die KI bezahlst du wie bisher über dein Konto beim Anbieter.</p>
  </div>;
}
