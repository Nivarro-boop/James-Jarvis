import { useEffect, useRef, useState } from "react";
import { ExternalLink, FileKey2, RefreshCw, X } from "lucide-react";
import { getBackend, isDesktop } from "./backend";
import {
  defaultGoogleAccess, googleClientError, googleReadAccess, googleRowStatus, googleServices,
  selectGoogleAccess, type GoogleAccess, type GoogleCheck, type GoogleStatus,
} from "./workspaceAccess";
import "./connections.css";

type Props = {
  act: (action: () => Promise<void>, success: string) => Promise<void>;
  onLogin: (active: boolean) => void;
  onPrivacy: () => void;
  canRead: boolean;
  canWrite: boolean;
};

const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);

export function GoogleWorkspace({ act, onLogin, onPrivacy, canRead, canWrite }: Props) {
  const [status, setStatus] = useState<GoogleStatus>();
  const [selected, setSelected] = useState<GoogleAccess[]>(defaultGoogleAccess);
  const [file, setFile] = useState<File>();
  const fileInput = useRef<HTMLInputElement>(null);
  const [error, setError] = useState("");
  const [checking, setChecking] = useState(false);
  const [checkFailed, setCheckFailed] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [checks, setChecks] = useState<GoogleCheck[]>([]);
  useEffect(() => {
    let current = true;
    void getBackend().then(b => b.googleStatus()).then(info => {
      if (!current) return;
      setStatus(info);
      if (info.requested.length) setSelected(info.requested);
    }).catch(e => { if (current) setError(messageOf(e)); });
    return () => { current = false; };
  }, []);
  const toggle = (keys: GoogleAccess[], enabled: boolean) =>
    setSelected(previous => selectGoogleAccess(previous, keys, enabled));
  const open = (url: string) => void getBackend().then(b => b.openUrl(url)).catch(e => setError(messageOf(e)));
  const connect = () => act(async () => {
    setError("");
    const b = await getBackend();
    const json = file ? await file.text() : undefined;
    onLogin(true);
    try {
      await b.connectGoogle(selected, json);
      setFile(undefined);
      setCheckFailed(false);
      setChecks([]);
      setStatus(await b.googleStatus());
      setExpanded(true);
    } finally { onLogin(false); }
  }, "Anmeldung abgeschlossen. Die Freigaben stehen bei den Diensten.");
  const disconnect = () => act(async () => {
    const b = await getBackend();
    setError("");
    setFile(undefined);
    setChecks([]);
    setExpanded(false);
    setCheckFailed(false);
    try { await b.disconnectGoogle(); }
    finally { setStatus(await b.googleStatus()); setSelected(defaultGoogleAccess); }
  }, "Google getrennt.");
  const check = () => act(async () => {
    setChecking(true);
    setExpanded(true);
    setChecks([]);
    setError("");
    try { setChecks(await (await getBackend()).checkGoogle()); setCheckFailed(false); }
    catch (e) { setCheckFailed(true); throw e; }
    finally { setChecking(false); }
  }, "Google-Prüfung abgeschlossen. Die Ergebnisse stehen bei den Diensten.");

  const allRead = googleReadAccess.every(key => selected.includes(key));
  const writeServices = googleServices.filter(service => service.write && selected.includes(service.write));
  const readServices = googleServices.filter(service => service.read.some(key => selected.includes(key)));
  const partial = status?.requested.some(key => !status.grants.includes(key));
  const failures = checkFailed || checks.some(result => !result.ok);
  const clientPicker = <div className="setting-actions">
    <input type="file" accept=".json,application/json" hidden ref={fileInput} aria-label="Google-Desktop-JSON" disabled={!isDesktop}
      onChange={event => {
        const picked = event.target.files?.[0];
        event.target.value = "";
        if (!picked) return;
        const problem = googleClientError(picked);
        setError(problem);
        setFile(problem ? undefined : picked);
      }} />
    <button type="button" disabled={!isDesktop} onClick={() => fileInput.current?.click()}><FileKey2 />{file ? "Andere JSON wählen" : "Desktop-JSON auswählen"}</button>
    {file && <button type="button" onClick={() => setFile(undefined)}>Auswahl entfernen <X /></button>}
  </div>;

  return <section className="setting-card google-workspace" aria-labelledby="workspace-title">
    <div className="connection-heading">
      <h3 id="workspace-title">Google Workspace</h3>
      <span className={failures || partial ? "warn" : status?.connected ? "connected" : "muted"}>
        {!status ? "…" : !status.connected ? "Nicht verbunden" : failures ? "Prüfen" : status.legacy ? "Ältere Verbindung" : partial ? "Teilweise verbunden" : "Angemeldet"}
      </span>
    </div>
    <p>Verbinde Google-Dienste unabhängig von deinem James-Konto.</p>
    {!isDesktop && <p className="connection-tip">Im Browser siehst du die Auswahl. Anmelden kannst du dich in der Windows-App.</p>}
    {isDesktop && status && !status.configured && <div className="connection-tip">
      <strong>Einmalig den Google-Client einrichten</strong>
      <p>Wähle die JSON-Datei eines OAuth-Clients vom Typ „Desktop-App“. Sie wird lokal eingelesen und gehört nie in den Chat.</p>
      {clientPicker}
    </div>}
    {isDesktop && <details className="connection-setup">
      <summary>{status?.configured ? "Google-Client wechseln und APIs einrichten" : "Wo finde ich die JSON-Datei?"}</summary>
      <p>Aktiviere im selben Google-Cloud-Projekt die APIs deiner Auswahl. Richte unter „Zielgruppe“ gegebenenfalls dein Testkonto ein. Erstelle dann unter „Clients“ eine Desktop-App und lade die JSON herunter.</p>
      <p>Gmail API, Calendar API für Termine mit Meet, Drive API, Tasks API, People API für Kontakte, Google Chat API und Classroom API. Für neue Dateien zusätzlich die gewünschte Docs, Sheets, Slides oder Forms API. Für Formulare ist die Forms API auch beim Lesen nötig. Richte für Chat die Chat-App ein.</p>
      <div className="setting-actions">
        <button type="button" onClick={() => open("https://console.cloud.google.com/apis/library")}>APIs öffnen <ExternalLink /></button>
        <button type="button" onClick={() => open("https://console.cloud.google.com/auth/clients")}>OAuth-Clients <ExternalLink /></button>
      </div>
      {status?.configured && clientPicker}
    </details>}
    {file && <p className="settings-notice">Desktop-JSON ausgewählt. James prüft sie vor der Anmeldung.</p>}
    {error && <p className="local-error" role="alert">{error}</p>}
    <details className="connection-setup workspace-selection" open={expanded} onToggle={e => setExpanded(e.currentTarget.open)}>
      <summary>Dienste und Rechte auswählen</summary>
      <div className="workspace-matrix">
      <div className="workspace-row workspace-header">
        <button type="button" className="link-btn" onClick={() => toggle(googleReadAccess, !allRead)}>{allRead ? "Lesen abwählen" : "Alle lesen"}</button>
        <span>Lesen</span><span>Schreiben</span>
      </div>
      {googleServices.map(service => {
        const row = status && googleRowStatus(service, status, checks);
        const write = service.write;
        return <div key={service.title} className="workspace-row">
          <div><strong>{service.title}</strong><small>{service.detail}</small>
            {row && <small className={row.warning ? "warn" : "connected"}>{row.text}</small>}
          </div>
          <input type="checkbox" aria-label={service.title + " lesen"} checked={service.read.every(key => selected.includes(key))}
            onChange={e => toggle(service.read, e.target.checked)} />
          {write ? <input type="checkbox" title={service.action} aria-label={service.title + " · " + service.action}
            checked={selected.includes(write)} onChange={e => toggle([write], e.target.checked)} /> : <span aria-label="Kein Schreibzugriff">–</span>}
        </div>;
      })}
      </div>
      <p>Google schließt beim Schreiben in Kalender und Tasks auch das Lesen ein. In James gilt zusätzlich deine Auswahl.</p>
    </details>
    {!expanded && <div className="workspace-summary">
      <p><strong>Lesen</strong> {readServices.map(s => s.title).join(", ") || "Aus"}</p>
      <p><strong>Schreiben</strong> {writeServices.map(s => s.title).join(", ") || "Aus"}</p>
    </div>}
    {status?.legacy && <p className="connection-tip">Erneuere die Anmeldung einmal, um die Zugriffe einzeln zu verwalten.</p>}
    {status?.outdated && <p className="connection-tip">James hat einen neuen Google-Zugang. Melde dich einmal neu an, um ihn zu nutzen.</p>}
    <p>James fragt vor jedem Zugriff. Ergebnisse gehen an den KI-Anbieter. Schreiben erfordert einen Klick.</p>
    {(!canRead || (writeServices.length > 0 && !canWrite)) && <p className="connection-tip">
      {!canRead && "Lesen ist in James gesperrt. "}{writeServices.length > 0 && !canWrite && "Schreiben ist in James gesperrt. "}
      {status?.connected ? <button type="button" className="link-btn" onClick={onPrivacy}>Datenschutz öffnen</button>
        : "Nach dem Verbinden kannst du das unter Erweitert → Datenschutz ändern."}
    </p>}
    {status?.connected && <p>Die Auswahl wird erst nach erneuter Anmeldung übernommen. „Dienste prüfen“ testet den Lesezugriff mit kleinen Statusabfragen. Für Schreibrechte prüft James nur die Freigabe.</p>}
    <div className="setting-actions">
      <button type="button" className="primary" disabled={!isDesktop || !status || (!status.configured && !file) || !selected.length}
        onClick={() => void connect()}>{status?.connected ? "Freigaben erneuern" : "Mit Google verbinden"}</button>
      {status?.connected && <>
        <button type="button" onClick={() => void check()}><RefreshCw />{checking ? "Prüfe …" : "Dienste prüfen"}</button>
        <button type="button" onClick={() => void disconnect()}>Google trennen</button>
      </>}
    </div>
  </section>;
}
