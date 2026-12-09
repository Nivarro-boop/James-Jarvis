import { useEffect, useState } from "react";
import { getBackend, isDesktop } from "../backend";
import { verifyAndSaveKey } from "../setupLogic";
import { useStore } from "../store";
import { formatCents } from "./money";
import { PanelLink } from "./PanelLink";

type Amount = { cents: number; currency: string };
type Payment = Amount & { id: string; created: number; refund?: "full" | "partial" | null; dispute?: boolean; description?: string };
type Payout = Amount & { id: string; arrival: number; status: string };
export type StripeOverview = { demo?: boolean; live: boolean; available: Amount[]; pending: Amount[]; payments: Payment[]; payouts: Payout[]; checked: number };

const PAYOUT_STATUS: Record<string, string> = {
  paid: "ausgezahlt", pending: "geplant", in_transit: "unterwegs", canceled: "abgebrochen", failed: "fehlgeschlagen",
};
const day = (unix: number) => new Date(unix * 1000).toLocaleDateString("de-AT");
const sum = (list: Amount[]) => list.length ? list.map(a => formatCents(a.cents, a.currency)).join(" · ") : formatCents(0, "EUR");
const message = (e: unknown) => String(e instanceof Error ? e.message : e);

/** Liest das eigene Stripe-Konto mit einem eingeschränkten Schlüssel. James bewegt dabei kein Geld. */
export function StripeAccount({ initial, initialError }: { initial?: StripeOverview; initialError?: string }) {
  // In der Browser-Vorschau zeigt die Karte Beispieldaten statt eines echten Kontos.
  const connected = useStore(s => !isDesktop || !!s.secrets.stripe);
  const [view, setView] = useState<StripeOverview | undefined>(initial);
  const [error, setError] = useState(initialError ?? "");
  const [key, setKey] = useState("");
  const [working, setWorking] = useState(false);

  async function refresh() {
    setWorking(true); setError("");
    try { setView(await (await getBackend()).stripeOverview()); }
    catch (e) { setError(message(e)); }
    finally { setWorking(false); }
  }
  async function updateSecrets() {
    const boot = await (await getBackend()).bootstrap();
    useStore.setState({ secrets: boot.secrets ?? {} });
  }
  async function connect() {
    setWorking(true); setError("");
    try {
      const backend = await getBackend();
      await verifyAndSaveKey(backend, "stripe", key);
      setKey("");
      await updateSecrets();
      setView(await backend.stripeOverview());
    } catch (e) { setError(message(e)); }
    finally { setWorking(false); }
  }
  async function disconnect() {
    setWorking(true); setError("");
    try { await (await getBackend()).setSecret("stripe_api_key", ""); setView(undefined); await updateSecrets(); }
    catch (e) { setError(message(e)); }
    finally { setWorking(false); }
  }
  useEffect(() => { if (connected && !initial && !initialError) void refresh(); }, [connected]);

  if (!connected) return <div className="stripe-account">
    <h4>Stripe verbinden</h4>
    <p className="panel-note">Erstelle bei Stripe unter <strong>Entwickler → API-Schlüssel → Eingeschränkten Schlüssel erstellen</strong> einen Schlüssel. Setze <strong>Balance</strong>, <strong>Charges</strong> und <strong>Payouts</strong> auf <strong>Lesen</strong>, alles andere auf Keine. James sieht damit Guthaben und Zahlungen, kann aber kein Geld bewegen.</p>
    <PanelLink href="https://dashboard.stripe.com/apikeys">API-Schlüssel bei Stripe öffnen ↗</PanelLink>
    <div className="engine-inline">
      <input type="password" aria-label="Eingeschränkter Stripe-Schlüssel" placeholder="rk_live_…" autoComplete="off" value={key} onChange={e => setKey(e.target.value)} />
      <button className="primary" type="button" disabled={working || !key.trim()} onClick={() => void connect()}>Prüfen und verbinden</button>
    </div>
    {working && <small role="status">Prüfe den Schlüssel …</small>}
    {error && <p role="alert">{error}</p>}
  </div>;

  const nextPayout = view?.payouts.find(p => p.status === "pending" || p.status === "in_transit");
  return <div className="stripe-account">
    <h4>Stripe{view?.demo ? <span className="connection">Beispieldaten</span> : view && !view.live && <span className="connection">Testmodus</span>}</h4>
    {view?.demo && <p className="panel-note">So sieht es aus, wenn du in der Desktop-App dein Stripe-Konto verbindest.</p>}
    {view && <>
      <dl className="stripe-balance">
        <div><dt>Verfügbar</dt><dd>{sum(view.available)}</dd></div>
        <div><dt>Ausstehend</dt><dd>{sum(view.pending)}</dd></div>
        {nextPayout && <div><dt>Nächste Auszahlung</dt><dd>{formatCents(nextPayout.cents, nextPayout.currency)} · {day(nextPayout.arrival)}</dd></div>}
      </dl>
      <details><summary>Letzte Zahlungen</summary>
        {view.payments.length ? <ul>{view.payments.map(p => <li key={p.id}>{day(p.created)} · {formatCents(p.cents, p.currency)}
          {p.description ? ` · ${p.description}` : ""}{p.refund === "full" ? " · erstattet" : p.refund === "partial" ? " · teilweise erstattet" : ""}{p.dispute ? " · Zahlungsstreitfall" : ""}</li>)}</ul>
          : <p>Unter den letzten zehn Zahlungen war keine erfolgreiche.</p>}
      </details>
      <details><summary>Auszahlungen</summary>
        {view.payouts.length ? <ul>{view.payouts.map(p => <li key={p.id}>{day(p.arrival)} · {formatCents(p.cents, p.currency)} · {PAYOUT_STATUS[p.status] ?? p.status}</li>)}</ul>
          : <p>Noch keine Auszahlung.</p>}
      </details>
      <small>Stand {new Date(view.checked * 1000).toLocaleString("de-AT")}. Beträge vor Stripe-Gebühren; Auszahlungsplan und Bankkonto verwaltest du bei Stripe.</small>
    </>}
    {!view && !error && <p role="status">Lade Stripe-Daten …</p>}
    {error && <p role="alert">{error}</p>}
    <div className="setting-actions">
      <button type="button" disabled={working} onClick={() => void refresh()}>{working ? "Lädt …" : "Aktualisieren"}</button>
      <PanelLink href="https://dashboard.stripe.com/payouts">Auszahlungen bei Stripe ↗</PanelLink>
      {isDesktop && <button type="button" className="link-btn" disabled={working} onClick={() => void disconnect()}>Trennen</button>}
    </div>
  </div>;
}
