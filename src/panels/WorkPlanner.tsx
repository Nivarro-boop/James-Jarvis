import { useState } from "react";
import { getBackend } from "../backend";
import { budgetSeconds, durationText, moneyCents, type PaidJob, type PaidPlan, type ResearchStatus } from "../earnings";
import { currencies, readPlannerDrafts, researchKey, writePlannerDraft, type DraftJob, type Hit, type PlannerDraft } from "../plannerDrafts";
import { PanelLink } from "./PanelLink";

const newJob = (id: number, hit?: Hit): DraftJob => ({
  id, title: hit?.title ?? "", minutes: "", payout: "", cost: "", hit,
});

function draftLabel(key: string) {
  if (key === "manual") return "Eigene Planung ohne Suche";
  const [started, generation] = key.split(".").map(Number);
  const date = new Date(started * 1000).toLocaleString("de-AT", { dateStyle: "short", timeStyle: "short" });
  return generation ? `Suche ${generation} vom ${date}` : `Suche vom ${date}`;
}

export function WorkPlanner({ report, active }: { report: ResearchStatus; active: boolean }) {
  const current = researchKey(report);
  const [library, setLibrary] = useState(() => {
    try { return readPlannerDrafts(window.localStorage); }
    catch { return { drafts: {} as Record<string, PlannerDraft>, unreadable: true }; }
  });
  const [archive, setArchive] = useState<{ current: string; selected: string } | null>(null);
  const [unsaved, setUnsaved] = useState<Record<string, boolean>>({});
  const selected = archive?.current === current ? archive.selected : current;
  const historical = selected !== current;
  const previous = Object.keys(library.drafts).filter(key => key !== current)
    .sort((a, b) => b.localeCompare(a, "de", { numeric: true }));
  const total = report.started !== null && report.deadline !== null ? report.deadline - report.started : 7200;
  const draft = library.drafts[selected] ?? { jobs: [], currency: "EUR", minutes: String(Number((total / 60).toFixed(3))) };
  function save(next: PlannerDraft) {
    setLibrary(old => ({ ...old, drafts: { ...old.drafts, [selected]: next } }));
    let failed = false;
    try { writePlannerDraft(window.localStorage, selected, next); }
    catch { failed = true; }
    setUnsaved(old => ({ ...old, [selected]: failed }));
  }
  return <div className="research">
    {previous.length > 0 && <div className="research-budget"><label>Gespeicherte Vergleiche
      <select value={selected} onChange={e => setArchive({ current, selected: e.target.value })}>
        <option value={current}>{draftLabel(current)} · aktuell</option>
        {previous.map(key => <option key={key} value={key}>{draftLabel(key)}</option>)}
      </select>
    </label></div>}
    {library.unreadable && <p role="alert">Gespeicherte Vergleiche konnten nicht vollständig geladen werden.</p>}
    <PlannerForm key={selected} hits={historical ? [] : report.hits} deadline={!historical && active ? report.deadline : null}
      draft={draft} save={save} />
    {unsaved[selected] ? <p role="alert">Speichern fehlgeschlagen. Deine Eingaben sind derzeit nur im geöffneten Vergleich verfügbar.
      {" "}<button type="button" className="chip" onClick={() => save(draft)}>Speichern wiederholen</button></p>
      : library.drafts[selected] && <small className="panel-note">Auf diesem Gerät gespeichert</small>}
  </div>;
}

function PlannerForm({ hits, deadline, draft, save }: {
  hits: Hit[]; deadline: number | null; draft: PlannerDraft; save: (next: PlannerDraft) => void;
}) {
  const { jobs, currency, minutes } = draft;
  const [plan, setPlan] = useState<PaidPlan | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const update = (patch: Partial<PlannerDraft>) => {
    save({ ...draft, ...patch });
    setPlan(null);
    setError("");
  };
  const add = (hit?: Hit) => update({ jobs: [...jobs, newJob((jobs.at(-1)?.id ?? 0) + 1, hit)] });
  const edit = (id: number, patch: Partial<DraftJob>) =>
    update({ jobs: jobs.map(row => row.id === id ? { ...row, ...patch } : row) });
  const calculate = async () => {
    setPlan(null);
    setError("");
    const budget = deadline === null ? budgetSeconds(minutes, 60) : deadline - Math.floor(Date.now() / 1000);
    if (!budget || budget <= 0) { setError("Für den Vergleich wird ein positives Zeitbudget benötigt."); return; }
    const entries: PaidJob[] = [];
    for (const job of jobs) {
      const seconds = budgetSeconds(job.minutes, 60);
      const payout = moneyCents(job.payout);
      const cost = moneyCents(job.cost);
      if (!job.title.trim() || !seconds || payout === null || cost === null) {
        setError("Prüfe Titel, Aufwand und Beträge. Beträge brauchen maximal zwei Nachkommastellen. Trage bei kostenfreien Aufträgen 0 ein.");
        return;
      }
      entries.push({ title: job.title.trim(), seconds, payout_cents: payout, cost_cents: cost });
    }
    setBusy(true);
    try {
      const backend = await getBackend();
      setPlan(await backend.planWork({ budget_seconds: budget, currency, jobs: entries }));
    } catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  };
  return <form className="research" onSubmit={e => { e.preventDefault(); if (!busy && jobs.length) void calculate(); }}>
    <p className="panel-note">Vergleiche unabhängige Aufträge in derselben Währung. Trage die vereinbarte Vergütung, direkte Kosten und deinen geschätzten Gesamtaufwand ein.</p>
    <div className="research-budget">
      {deadline === null ? <label>Zeitbudget (Min.)<input required inputMode="decimal" value={minutes} disabled={busy}
        onChange={e => update({ minutes: e.target.value })} /></label>
        : <span>Der Vergleich nutzt die Restzeit der laufenden Suche.</span>}
      <label>Währung<select value={currency} disabled={busy} onChange={e => update({ currency: e.target.value })}>
        {currencies.map(code => <option key={code}>{code}</option>)}
      </select></label>
    </div>
    <div className="research-budget">
      <button type="button" className="chip" disabled={busy || jobs.length >= 16} onClick={() => add()}>Eigenen Auftrag hinzufügen</button>
      {!!hits.length && <label>Treffer übernehmen<select value="" disabled={busy || jobs.length >= 16} onChange={e => {
        const hit = hits.find(h => h.url === e.target.value);
        if (hit) add(hit);
      }}><option value="">Ausschreibung wählen</option>{hits.map(hit =>
        <option key={hit.url} value={hit.url} disabled={jobs.some(job => job.hit?.url === hit.url)}>{hit.reward} · {hit.title}</option>
      )}</select></label>}
    </div>
    {jobs.map((job, index) => <fieldset key={job.id} disabled={busy} className="research">
      <legend>Auftrag {index + 1}</legend>
      {job.hit && <PanelLink href={job.hit.url}>{job.hit.title} · {job.hit.reward}</PanelLink>}
      <div className="research-budget"><label>Titel<input required maxLength={200} value={job.title} onChange={e => edit(job.id, { title: e.target.value })} /></label></div>
      <div className="research-budget">
        <label>Aufwand (Min.)<input required inputMode="decimal" value={job.minutes} onChange={e => edit(job.id, { minutes: e.target.value })} /></label>
        <label>Vergütung ({currency})<input required inputMode="decimal" value={job.payout} onChange={e => edit(job.id, { payout: e.target.value })} /></label>
        <label>Kosten ({currency})<input required inputMode="decimal" value={job.cost} onChange={e => edit(job.id, { cost: e.target.value })} /></label>
      </div>
      <button type="button" className="chip" onClick={() => update({ jobs: jobs.filter(row => row.id !== job.id) })}>Entfernen</button>
    </fieldset>)}
    {!!jobs.length && <button className="primary" disabled={busy}>Beste Kombination berechnen</button>}
    {error && <p role="alert">{error}</p>}
    {plan && <div role="status"><WorkPlan plan={plan} /></div>}
  </form>;
}

export function WorkPlan({ plan }: { plan: PaidPlan }) {
  const money = new Intl.NumberFormat("de-AT", { style: "currency", currency: plan.currency });
  return <div className="research">
    <div><strong className="income-total">{money.format(plan.net_cents / 100)}</strong><p className="panel-note">Möglicher Überschuss vor Steuern</p></div>
    <p>{durationText(plan.used_seconds)} verplant · {durationText(plan.remaining_seconds)} frei</p>
    {plan.chosen.length ? <ul className="list">{plan.chosen.map((job, i) => <li key={i}>
      <span>{job.title}<small className="muted"> · {durationText(job.seconds)}</small></span>
      <strong>{money.format(job.net_cents / 100)}</strong>
    </li>)}</ul> : <p className="panel-note">Keiner der angegebenen Aufträge passt mit positivem Überschuss ins Zeitbudget.</p>}
  </div>;
}
