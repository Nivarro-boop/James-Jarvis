import { useState } from "react";
import { getBackend } from "../backend";
import { verifyAndSaveKey } from "../setupLogic";
import { useStore } from "../store";
import { PanelLink } from "./PanelLink";

type Payment = { id: string; date: string; cents: number; currency: string; refund?: string; dispute?: string };
export type DodoState = { url?: string; error?: string; checked?: number; payments_checked?: number; payments_error?: string; payments?: Payment[] };

function paidAmount(payment: Payment) {
  const format = new Intl.NumberFormat("de-AT", { style: "currency", currency: payment.currency });
  return format.format(payment.cents / 10 ** (format.resolvedOptions().maximumFractionDigits ?? 2));
}

export function DodoShop({ state, demo, busy, act }: {
  state: DodoState; demo: boolean; busy: boolean; act: (args: Record<string, unknown>) => Promise<unknown>;
}) {
  const connected = useStore(s => !!s.secrets.dodo);
  const allowed = useStore(s => s.settings.tool_permissions?.business !== false && s.settings.tool_permissions?.web !== false);
  const [key, setKey] = useState("");
  const [working, setWorking] = useState(false);
  const [notice, setNotice] = useState("");
  async function activate() {
    setWorking(true); setNotice("");
    try {
      const backend = await getBackend();
      await verifyAndSaveKey(backend, "dodo", key);
      setKey("");
      const boot = await backend.bootstrap();
      useStore.setState({ secrets: boot.secrets ?? {} });
      await act({ action: "dodo_sync" });
    } catch (e) { setNotice(String(e instanceof Error ? e.message : e)); }
    finally { setWorking(false); }
  }
  return <section className="engine-section" aria-label="Direktverkauf">
    <h4>Direktverkauf · Umzugskisten-Planer</h4>
    <p>Kisten inventarisieren, Inhalte wiederfinden und Etiketten drucken. Der fertige Planer läuft offline im Browser. Einmalpreis <strong>4,90 €</strong>.</p>
    {!demo && <button type="button" className="link-btn" disabled={busy || working} onClick={() => void act({ action: "planner_preview" })}>Planer auf diesem PC öffnen</button>}
    {demo ? <p className="panel-note">In der Desktop-App kannst du den Planer mit deinem Dodo-Verkäuferkonto verkaufen.</p> :
      !allowed ? <p role="status">Aktiviere Business und Web &amp; Wetter in den Einstellungen, um den Verkauf einzurichten.</p> :
      !connected ? <>
        <p>Erstelle in deinem Dodo-Verkäuferkonto unter <strong>Developer → API Keys</strong> einen Live-Schlüssel für Produkte und Zahlungen. Beim Aktivieren lädt James den Planer hoch. Für echte Käufe und Auszahlungen schließt du die Verifizierung bei Dodo ab.</p>
        <PanelLink href="https://app.dodopayments.com">Verkäuferkonto bei Dodo öffnen ↗</PanelLink>
        <div className="engine-inline">
          <input type="password" aria-label="Dodo Live-Schlüssel" placeholder="Dodo Live-Schlüssel" autoComplete="off" value={key} onChange={e => setKey(e.target.value)} />
          <button className="primary" type="button" disabled={busy || working || !key.trim()} onClick={() => void activate()}>Verkauf für 4,90 € aktivieren</button>
        </div>
      </> : <>
        {state.url && <>
          <p><strong>Kauflink erstellt und Datei geprüft.</strong> Sobald Dodo dein Konto für Zahlungen freischaltet, können Käufer den Planer über diesen Link kaufen und herunterladen. Teile ihn dort, wo deine Käufer den Planer finden.</p>
          <PanelLink href={state.url}>Kaufseite öffnen ↗</PanelLink>
          <div className="engine-inline"><input aria-label="Kauflink zum Teilen" value={state.url} readOnly onFocus={e=>e.target.select()} />
            <button type="button" onClick={() => void navigator.clipboard.writeText(state.url!).then(()=>setNotice("Kauflink kopiert."),()=>setNotice("Markiere und kopiere den Link im Feld."))}>Link kopieren</button></div>
        </>}
        {!state.url && !state.error && <p>Die Downloadprüfung steht aus.</p>}
        {state.error && <p role="alert">{state.error}</p>}
        <button type="button" disabled={busy || working} onClick={() => void act({ action: "dodo_sync" })}>Angebot und Zahlungen prüfen</button>
        {state.payments_checked && <details><summary>Letzte Zahlungen für den Planer</summary>
          <small>Stand {new Date(state.payments_checked * 1000).toLocaleString("de-AT")}. Bis zu zehn Kaufzahlungen vor Gebühren. Auszahlungen siehst du bei Dodo.</small>
          {state.payments?.length ? <ul>{state.payments.map(p => <li key={p.id}>{new Date(p.date).toLocaleDateString("de-AT")} · {paidAmount(p)}
            {p.refund === "full" ? " · erstattet" : p.refund === "partial" ? " · teilweise erstattet" : ""}{p.dispute ? " · Zahlungsstreitfall" : ""}</li>)}</ul> :
            <p>Beim letzten Abruf lag keine erfolgreiche Zahlung für den Planer vor.</p>}
        </details>}
        {state.payments_error && <p role="alert">{state.payments_error}</p>}
        <PanelLink href="https://app.dodopayments.com">Verkäufe und Auszahlungen bei Dodo ↗</PanelLink>
      </>}
    {(working || (busy && connected)) && <small role="status">James arbeitet …</small>}
    {notice && <p role="status">{notice}</p>}
  </section>;
}
