// Dashboard der Jarvis Money Engine: Pipeline, Freigaben, Produkte, echte Zahlen, Ideen, Bericht und Protokoll.
// Veröffentlichen, Verträge und Zahlungen macht immer der Mensch; hier gibt er nur frei und trägt Ergebnisse ein.

import { useEffect, useState } from "react";
import { BarChart3, Code2, FolderOpen, Radar, Store, Wallet } from "lucide-react";
import { getBackend } from "../backend";
import { verifyAndSaveKey } from "../setupLogic";
import { centsOf, moneyText } from "../earnings";
import { useStore } from "../store";
import { PanelLink } from "./PanelLink";

type Item = { id: number; status: string; data: any; created: number; updated: number };
export interface EngineStatus {
  running: boolean; step: string; daily: boolean; folder: string;
  pipeline: { ideas: number; researched: number; rejected: number; products: number; approvals_open: number; freigegeben: number; published: number };
  finance: { income: Record<string, number>; expenses: Record<string, number>; profit: Record<string, number>; estimated_costs: Record<string, number> };
  approvals: Item[]; products: Item[]; ideas: Item[];
  log: { id: number; time: number; module: string; level: string; text: string }[];
  report: string; demo?: boolean;
}

const STATUS: Record<string, string> = {
  neu: "Neu", recherchiert: "Geprüft, gut", verworfen: "Verworfen", produkt: "Produkt erstellt", entwurf: "Entwurf",
  "geprüft": "Qualität geprüft", "freigabe_nötig": "Wartet auf deine Freigabe", freigegeben: "Freigegeben – bitte hochladen",
  "veröffentlicht": "Veröffentlicht", abgelehnt: "Abgelehnt",
};

const totals = (values: Record<string, number> | undefined) => {
  const list = Object.entries(values ?? {});
  return list.length ? list.map(([c, cents]) => moneyText(cents, c)).join(" · ") : "0";
};


export function normalizeEngine(value: any): EngineStatus | null {
  if (!value || typeof value !== "object" || !value.pipeline) return null;
  const list = (x: unknown) => Array.isArray(x) ? x.filter(i => i && typeof i === "object") : [];
  return { ...value, approvals: list(value.approvals), products: list(value.products), ideas: list(value.ideas), log: list(value.log),
    report: typeof value.report === "string" ? value.report : "", finance: value.finance ?? { income: {}, expenses: {}, profit: {}, estimated_costs: {} } };
}

export function MoneyEnginePanel({ data }: { data: any }) {
  const live = useStore(s => s.moneyEngine);
  const status = normalizeEngine(live ?? data);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    void getBackend().then(b => b.moneyEngine({ action: "status" })).then(s => useStore.setState({ moneyEngine: s })).catch(() => {});
  }, []);
  if (!status) return <p className="muted">Money Engine lädt …</p>;
  const act = async (args: Record<string, unknown>) => {
    setBusy(true); setError("");
    try {
      const next = await (await getBackend()).moneyEngine(args);
      if (next && typeof next === "object" && "pipeline" in next) useStore.setState({ moneyEngine: next });
      return next;
    } catch (e) { setError(e instanceof Error ? e.message : String(e)); return null; } finally { setBusy(false); }
  };
  const p = status.pipeline;
  const stage = (status.step || "").split(":")[0];
  const stages = [
    { icon: Radar, title: "Opportunity Scanner", text: "Findet Nischen", value: `${p.ideas} Ideen`, key: "Opportunity Scanner" },
    { icon: BarChart3, title: "Market Research", text: "Prüft Nachfrage und Konkurrenz", value: `${p.researched} gut · ${p.rejected} verworfen`, key: "Market Research" },
    { icon: Code2, title: "Product Creator", text: "Erstellt und prüft Produkte", value: `${p.products} Produkte`, key: "Product Creator" },
    { icon: Store, title: "Sales Manager", text: "Verkaufstext und Freigabe", value: `${p.approvals_open} offen · ${p.published} online`, key: "Marketing" },
    { icon: Wallet, title: "Revenue Tracker", text: "Echte Einnahmen und Kosten", value: `Gewinn ${totals(status.finance.profit)}`, key: "Revenue" },
  ];
  return <div className="engine">
    <ol className="engine-pipeline">
      {stages.map(({ icon: Icon, title, text, value, key }) => <li key={title} className={status.running && (stage === key || (key === "Product Creator" && stage === "Qualitätsprüfung")) ? "active" : ""}>
        <Icon aria-hidden="true" /><strong>{title}</strong><small>{text}</small><span>{value}</span></li>)}
    </ol>
    <div className="engine-controls">
      {status.running
        ? <><span className="spinner" aria-hidden="true" /><span role="status">{status.step || "Arbeitet …"}</span>
          <button type="button" className="link-btn" disabled={busy} onClick={() => void act({ action: "stop" })}>Stoppen</button></>
        : <button type="button" className="primary" disabled={busy} onClick={() => void act({ action: "run" })}>Zyklus starten</button>}
      <label className="check"><input type="checkbox" checked={status.daily} disabled={busy} onChange={e => void act({ action: "daily", daily: e.target.checked })} /> Jeden Tag selbst arbeiten</label>
      {!status.demo && <button type="button" className="link-btn" onClick={() => void act({ action: "open_folder" })}><FolderOpen /> Produktordner</button>}
    </div>
    {status.demo && <p className="panel-note">Browservorschau: Beispieldaten, nichts davon ist echt. Die Engine arbeitet nur in der Desktop-App mit echter KI.</p>}
    {error && <p role="alert">{error}</p>}
    <p className="panel-note">Wichtige Aktionen wie Veröffentlichen, Verträge und Zahlungen brauchen deine Freigabe und machst du selbst.</p>
    <Gumroad demo={!!status.demo} busy={busy} act={act} />

    {status.approvals.length > 0 && <section className="engine-section"><h4>Freigaben ({status.approvals.length})</h4>
      <ul className="engine-list">{status.approvals.map(a => <li key={a.id} className="engine-approval">
        <strong>{a.data.title}</strong>
        <small>{typeof a.data.price_eur === "number" ? moneyText(Math.round(a.data.price_eur * 100), "EUR") : ""} auf {a.data.platform} · Preis ist ein Vorschlag, keine Prognose</small>
        <p>{a.data.text}</p>
        <div className="setting-actions">
          <button type="button" className="primary" disabled={busy} onClick={() => void act({ action: "approve", id: a.id })}>Veröffentlichen freigeben</button>
          <button type="button" disabled={busy} onClick={() => void act({ action: "reject", id: a.id })}>Ablehnen</button>
        </div>
      </li>)}</ul></section>}

    <section className="engine-section"><h4>Produkte</h4>
      {status.products.length === 0 ? <p className="muted">Noch keine. Ein Zyklus findet Ideen, prüft den Markt und erstellt das erste Produkt.</p>
        : <ul className="engine-list">{status.products.map(product => <ProductRow key={product.id} product={product} busy={busy} act={act} />)}</ul>}
    </section>

    <section className="engine-section"><h4>Finanzen (nur echte Zahlen)</h4>
      <div className="cash-row">
        <span><small>Einnahmen</small><strong>{totals(status.finance.income)}</strong></span>
        <span><small>Ausgaben</small><strong>{totals(status.finance.expenses)}</strong></span>
        <span><small>Gewinn</small><strong>{totals(status.finance.profit)}</strong></span>
      </div>
      <small className="muted">KI-Kosten (Schätzung, nicht in den echten Zahlen): {totals(status.finance.estimated_costs)}</small>
      <Expense busy={busy} act={act} />
    </section>

    {status.ideas.length > 0 && <section className="engine-section"><h4>Ideen</h4>
      <ul className="engine-ideas">{status.ideas.map(idea => <li key={idea.id}>
        <span>{idea.data.title}</span>
        <small>{STATUS[idea.status] ?? idea.status}{idea.data.research ? ` · Nachfrage ${idea.data.research.demand}/5 · Konkurrenz ${idea.data.research.competition}/5` : ""}</small>
      </li>)}</ul></section>}

    {status.report && <details className="engine-section"><summary>Letzter Bericht</summary><pre className="engine-report">{status.report}</pre></details>}
    {status.log.length > 0 && <details className="engine-section"><summary>Protokoll</summary>
      <ul className="engine-log">{status.log.map(l => <li key={l.id} className={`log-${l.level}`}>
        <small>{new Date(l.time * 1000).toLocaleString("de-AT", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" })} · {l.module}</small>{l.text}</li>)}</ul>
    </details>}
  </div>;
}

function ProductRow({ product, busy, act }: { product: Item; busy: boolean; act: (args: Record<string, unknown>) => Promise<any> }) {
  const [url, setUrl] = useState("");
  const [amount, setAmount] = useState("");
  const [question, setQuestion] = useState("");
  const [reply, setReply] = useState("");
  const d = product.data ?? {};
  const cents = centsOf(amount);
  return <li className="engine-product">
    <strong>{d.name}</strong>
    <small>{STATUS[product.status] ?? product.status}{d.listing?.price_eur ? ` · Preisvorschlag ${moneyText(Math.round(d.listing.price_eur * 100), "EUR")}` : ""}{Array.isArray(d.files) ? ` · ${d.files.length} Dateien` : ""}</small>
    {d.todo && <p className="panel-note">{d.todo}</p>}
    {d.gumroad_url && product.status !== "veröffentlicht" && <PanelLink href={d.gumroad_url}>Gumroad-Entwurf ansehen ↗</PanelLink>}
    {product.status === "freigegeben" && <div className="engine-inline">
      <input value={url} onChange={e => setUrl(e.target.value)} placeholder="https://… Adresse der Verkaufsseite" aria-label="Adresse der Verkaufsseite" />
      <button type="button" disabled={busy || !url.startsWith("https://")} onClick={() => void act({ action: "published", id: product.id, url })}>Ist veröffentlicht</button>
    </div>}
    {product.status === "veröffentlicht" && <>
      {d.url && <PanelLink href={d.url}>Verkaufsseite ↗</PanelLink>}
      <div className="engine-inline">
        <input value={amount} onChange={e => setAmount(e.target.value)} inputMode="decimal" placeholder="Betrag in €" aria-label="Verkaufsbetrag in Euro" />
        <button type="button" disabled={busy || cents === null} onClick={() => void act({ action: "sale", id: product.id, cents, currency: "EUR", note: "" }).then(() => setAmount(""))}>Verkauf eintragen</button>
      </div>
      <details><summary>Kundenfrage beantworten</summary>
        <textarea value={question} onChange={e => setQuestion(e.target.value)} rows={3} placeholder="Frage des Kunden einfügen" aria-label="Kundenfrage" />
        <button type="button" disabled={busy || !question.trim()} onClick={() => void act({ action: "support", id: product.id, question }).then(r => r?.reply && setReply(r.reply))}>Antwort entwerfen</button>
        {reply && <><pre className="engine-report">{reply}</pre><small className="muted">Entwurf: Prüfen und selbst senden.</small></>}
      </details>
    </>}
  </li>;
}

function Expense({ busy, act }: { busy: boolean; act: (args: Record<string, unknown>) => Promise<any> }) {
  const [amount, setAmount] = useState("");
  const [note, setNote] = useState("");
  const cents = centsOf(amount);
  return <details><summary>Ausgabe eintragen</summary><div className="engine-inline">
    <input value={amount} onChange={e => setAmount(e.target.value)} inputMode="decimal" placeholder="Betrag in €" aria-label="Ausgabe in Euro" />
    <input value={note} onChange={e => setNote(e.target.value)} placeholder="Wofür? z. B. Etsy-Gebühr" aria-label="Wofür" />
    <button type="button" disabled={busy || cents === null || !note.trim()} onClick={() => void act({ action: "expense", cents, currency: "EUR", note }).then(() => { setAmount(""); setNote(""); })}>Eintragen</button>
  </div></details>;
}

const GUMROAD_SETTINGS = "https://app.gumroad.com/settings/advanced";

/** Gumroad verbinden: Nach deinem Ja legt James das Produkt als Entwurf an, Verkäufe holt er alle 6 Stunden selbst. */
function Gumroad({ demo, busy, act }: { demo: boolean; busy: boolean; act: (args: Record<string, unknown>) => Promise<any> }) {
  const connected = useStore(s => !!s.secrets.gumroad);
  const [key, setKey] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  if (demo) return null;
  if (connected) return <div className="engine-inline">
    <span className="connection">Gumroad verbunden</span>
    <button type="button" disabled={busy} onClick={() => void act({ action: "gumroad_sync" })}>Verkäufe von Gumroad holen</button>
  </div>;
  const save = async () => {
    setSaving(true); setError("");
    try {
      const backend = await getBackend();
      await verifyAndSaveKey(backend, "gumroad", key);
      const boot = await backend.bootstrap();
      useStore.setState({ secrets: boot.secrets ?? {} });
      setKey("");
    } catch (e) { setError(e instanceof Error ? e.message : String(e)); } finally { setSaving(false); }
  };
  return <details className="engine-section"><summary>Gumroad verbinden (weniger Handarbeit)</summary>
    <p className="panel-note">Dann legt James freigegebene Produkte samt Dateien als unveröffentlichten Entwurf auf Gumroad an, und Verkäufe kommen automatisch in die Finanzen. Veröffentlichen klickst du selbst in Gumroad. In Gumroad unter Einstellungen → Erweitert eine Anwendung anlegen und „Generate access token“ wählen.</p>
    <div className="engine-inline">
      <input type="password" autoComplete="off" value={key} onChange={e => setKey(e.target.value)} placeholder="Gumroad-Zugangsschlüssel" aria-label="Gumroad-Zugangsschlüssel" />
      <button type="button" className="primary" disabled={saving || !key.trim()} onClick={() => void save()}>Prüfen und speichern</button>
    </div>
    <PanelLink href={GUMROAD_SETTINGS}>Gumroad-Einstellungen öffnen ↗</PanelLink>
    {error && <p role="alert">{error}</p>}
  </details>;
}
