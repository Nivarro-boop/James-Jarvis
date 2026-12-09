// Einmalige Frage nach der anonymen Nutzungsstatistik. Beide Antworten sind gleich leicht; ohne Antwort zählt James nichts.

import { useEffect, useState } from "react";
import { BarChart3 } from "lucide-react";
import { getBackend, type TelemetryStatus } from "./backend";
import { useStore } from "./store";
import { TELEMETRY_FACTS, TELEMETRY_NEVER } from "./telemetry";

export function TelemetryConsent({ hidden }: { hidden: boolean }) {
  const consent = useStore(s => s.settings.telemetry ?? "");
  const ready = useStore(s => s.ready && !!s.settings.setup_done);
  const [available, setAvailable] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!ready || consent !== "") return;
    let current = true;
    void getBackend().then(b => b.telemetryStatus()).then(s => { if (current) setAvailable(s.available); }).catch(() => {});
    return () => { current = false; };
  }, [ready, consent]);
  if (!ready || consent !== "" || !available || hidden) return null;
  const answer = async (yes: boolean) => {
    setBusy(true); setError("");
    try {
      const status = await (await getBackend()).telemetrySet(yes);
      const settings = useStore.getState().settings;
      useStore.getState().updateSettings({ ...settings, telemetry: status.consent, telemetry_id: status.install_id });
    } catch (e) { setError(e instanceof Error ? e.message : String(e)); }
    finally { setBusy(false); }
  };
  return <aside className="consent-card" aria-labelledby="consent-title">
    <BarChart3 aria-hidden="true" />
    <div>
      <h2 id="consent-title">Hilfst du, James zu verbessern?</h2>
      <p>James kann anonym zählen, welche Funktionen du nutzt, und das einmal am Tag an den Entwickler schicken. {TELEMETRY_NEVER}</p>
      <details><summary>Was genau gezählt wird</summary>
        <ul>{TELEMETRY_FACTS.map(fact => <li key={fact}>{fact}</li>)}</ul>
        <p className="muted">Ändern, ansehen und löschen jederzeit unter Einstellungen → Erweitert → Datenschutz.</p>
      </details>
      {error && <p className="local-error" role="alert">{error}</p>}
      <div className="setting-actions">
        <button type="button" disabled={busy} onClick={() => void answer(true)}>Ja, anonym zählen</button>
        <button type="button" disabled={busy} onClick={() => void answer(false)}>Nein, danke</button>
      </div>
    </div>
  </aside>;
}

/** Einstellungen → Datenschutz: Zustimmung ändern, Gezähltes ansehen, gesendete Daten löschen lassen. */
export function TelemetrySettings() {
  const [status, setStatus] = useState<TelemetryStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    let current = true;
    void getBackend().then(b => b.telemetryStatus()).then(s => { if (current) setStatus(s); }).catch(e => { if (current) setError(String(e)); });
    return () => { current = false; };
  }, []);
  const run = async (step: () => Promise<TelemetryStatus>, done: string) => {
    setBusy(true); setError(""); setMessage("");
    try {
      const next = await step();
      setStatus(next);
      const settings = useStore.getState().settings;
      useStore.getState().updateSettings({ ...settings, telemetry: next.consent, telemetry_id: next.install_id });
      setMessage(done);
    } catch (e) { setError(e instanceof Error ? e.message : String(e)); }
    finally { setBusy(false); }
  };
  if (!status) return <div className="setting-card"><h4>Anonyme Nutzungsstatistik</h4><p className="muted">{error || "Wird geladen …"}</p></div>;
  const on = status.consent === "on";
  const counted = status.pending.reduce((sum, day) => sum + Object.values(day.counts).reduce((a, b) => a + b, 0), 0);
  return <div className="setting-card telemetry-settings">
    <h4>Anonyme Nutzungsstatistik <span className="connection">{!status.available ? "Nicht eingerichtet" : on ? "An" : "Aus"}</span></h4>
    {!status.available ? <p className="muted">In dieser Version ist kein Statistik-Server eingebaut. James zählt und sendet nichts.</p> : <>
      <label className="check"><input type="checkbox" checked={on} disabled={busy}
        onChange={e => void run(async () => (await getBackend()).telemetrySet(e.target.checked), e.target.checked ? "Danke! James zählt ab jetzt anonym mit." : "Aus. Lokale Zähler gelöscht; James sendet nichts mehr.")} />
        James darf anonym zählen, welche Funktionen ich nutze, und es einmal am Tag an den Entwickler senden</label>
      <ul className="muted">{TELEMETRY_FACTS.map(fact => <li key={fact}>{fact}</li>)}</ul>
      <p className="muted">{TELEMETRY_NEVER} Eine zufällige Kennung trennt Installationen; sie verrät nicht, wer du bist.</p>
      {status.pending.length > 0 && <details><summary>Noch nicht gesendet ({counted} {counted === 1 ? "Ereignis" : "Ereignisse"})</summary>
        <pre className="telemetry-preview">{JSON.stringify(status.pending, null, 2)}</pre></details>}
      <div className="setting-actions">
        <button type="button" disabled={busy || (!on && !status.install_id && status.pending.length === 0)}
          onClick={() => void run(async () => (await getBackend()).telemetryForget(), "Gelöscht: lokal und beim Entwickler. Ab jetzt gilt eine neue Kennung.")}>
          Gesendete Daten löschen lassen</button>
      </div>
    </>}
    {message && <p className="settings-notice" role="status">{message}</p>}
    {error && <p className="local-error" role="alert">{error}</p>}
  </div>;
}
