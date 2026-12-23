import { useState } from "react";
import { Download, RefreshCw } from "lucide-react";
import { version } from "../package.json";
import { getBackend } from "./backend";
import { availableUpdate, releaseApi, releasesPage } from "./updateLogic";

export function Updates() {
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [update, setUpdate] = useState<ReturnType<typeof availableUpdate>>(null);

  async function check() {
    setBusy(true);
    setUpdate(null);
    setMessage("Suche nach Updates …");
    try {
      const response = await fetch(releaseApi, {
        signal: AbortSignal.timeout(10000), credentials: "omit", redirect: "error", referrerPolicy: "no-referrer",
      });
      if (!response.ok) throw new Error();
      const next = availableUpdate(version, await response.json());
      setUpdate(next);
      setMessage(next ? `James ${next.tag} ist verfügbar. Beende James im Infobereich, bevor du den Installer startest.`
        : "Keine neuere Version verfügbar.");
    } catch {
      setMessage("Update-Prüfung fehlgeschlagen. Versuche es später erneut oder öffne die Downloadseite.");
    } finally { setBusy(false); }
  }

  async function open(url: string) {
    try { await (await getBackend()).openUrl(url); }
    catch { setMessage(`Öffne diese Adresse im Browser: ${url}`); }
  }

  return <div className="setting-card">
    <h4>Updates · James B{version}</h4>
    <p>Die Prüfung fragt GitHub nach der neuesten Version. Du startest die Installation selbst.</p>
    <p role="status" style={{ overflowWrap: "anywhere" }}>{message}</p>
    <div className="setting-actions">
      {update && <button type="button" className="primary" onClick={() => void open(update.url)}>
        <Download aria-hidden="true" />{update.tag} herunterladen</button>}
      <button type="button" disabled={busy} onClick={() => void check()}>
        <RefreshCw aria-hidden="true" />Auf Updates prüfen</button>
      <button type="button" onClick={() => void open(releasesPage)}>Downloadseite</button>
    </div>
  </div>;
}
