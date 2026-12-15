import { useEffect, useRef, useState } from "react";
import { CalendarDays, CheckCircle2, QrCode, RefreshCw, ShieldCheck, WalletCards } from "lucide-react";
import { QRCodeSVG } from "qrcode.react";
import { getBackend, isDesktop } from "../backend";
import { useStore } from "../store";
import {
  calendarDraft, countdown, phaseMessage, signingDraft, walletForm, type CalendarEntry,
  type WalletDraft, type WalletOptions, type WalletPhase, type WalletShare,
} from "../walletLogic";
import "./wallet.css";

const messageOf = (e: unknown) => e instanceof Error ? e.message : String(e);
const when = (start: string) => Number.isFinite(Date.parse(start))
  ? new Date(start).toLocaleString("de-DE", { dateStyle: "medium", timeStyle: "short" })
  : "";

export function CalendarPanel({ events }: { events: CalendarEntry[] }) {
  return <div className="calendar-cards">
    {events.map((event, index) => {
      const draft = calendarDraft(event);
      return <div key={index}>
        <strong>{draft.title}</strong>
        <p>{event.start?.dateTime ? when(event.start.dateTime) : draft.detail}</p>
        {event.location && <p>{event.location}</p>}
        <button type="button" className="chip" onClick={() => useStore.getState().openPanel("wallet", "Apple Wallet", draft)}>
          <WalletCards /> Als Wallet-Pass
        </button>
      </div>;
    })}
  </div>;
}

function Card({ form, signed }: { form: WalletDraft; signed: boolean }) {
  const event = form.kind === "event";
  return <div className="pass-preview" aria-label="Kartenvorschau">
    <div className="pass-top"><span><span className="pass-orb" /> James</span><em>{signed ? "Signiert" : "Entwurf"}</em></div>
    <div className="pass-main">
      <small>{event ? "Termin" : "Infokarte"}</small>
      <strong>{form.title.trim() || (event ? "Dein Termin" : "Deine Karte")}</strong>
    </div>
    {event && <div className="pass-facts">
      <span><small>Beginn</small>{when(form.start) || "Noch offen"}</span>
      {form.location.trim() && <span><small>Ort</small>{form.location.trim()}</span>}
    </div>}
    {form.detail.trim() && <span className="pass-detail"><small>Info</small>{form.detail.trim()}</span>}
  </div>;
}

type ActiveShare = WalletShare & { until: number };
type End = Exclude<WalletPhase, "active" | "preparing">;

export function WalletPanel({ initial }: { initial: Partial<WalletDraft> }) {
  const [form, setForm] = useState(() => walletForm(initial));
  const [initialStart, setInitialStart] = useState(initial.start);
  const [options, setOptions] = useState<WalletOptions>({ issuers: [], networks: [] });
  const [issuer, setIssuer] = useState("");
  const [ip, setIp] = useState("");
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [share, setShare] = useState<ActiveShare>();
  const [seconds, setSeconds] = useState(0);
  const [signedBy, setSignedBy] = useState("");
  const [end, setEnd] = useState<End>();
  const [error, setError] = useState("");
  const active = useRef<string | null>(null);
  const generation = useRef(0);
  const event = form.kind === "event";
  const certificate = options.issuers.find(c => c.id === issuer);
  const reload = async () => {
    const current = ++generation.current;
    setError("");
    setLoading(true);
    try {
      const result = await (await getBackend()).walletOptions();
      if (current !== generation.current) return;
      setOptions(result);
      setIssuer(prev => result.issuers.some(c => c.id === prev) ? prev : result.issuers[0]?.id ?? "");
      setIp(prev => result.networks.some(n => n.ip === prev) ? prev : result.networks[0]?.ip ?? "");
    } catch (e) {
      if (current === generation.current) { setOptions({ issuers: [], networks: [] }); setError(messageOf(e)); }
    } finally { if (current === generation.current) setLoading(false); }
  };
  const cancel = (id: string) => getBackend().then(b => b.cancelWalletTransfer(id));
  useEffect(() => {
    void reload();
    return () => {
      generation.current++;
      const id = active.current;
      active.current = null;
      if (id) void cancel(id).catch(() => {});
    };
  }, []);

  useEffect(() => {
    if (!share) return;
    let stopped = false;
    let polling = false;
    const poll = async () => {
      if (polling || stopped || active.current !== share.id) return;
      polling = true;
      const left = Math.max(0, Math.ceil((share.until - Date.now()) / 1000));
      setSeconds(left);
      try {
        const status = await (await getBackend()).walletTransferStatus(share.id);
        if (stopped || active.current !== share.id) return;
        if (status !== "active" && status !== "preparing") {
          active.current = null;
          setShare(undefined);
          setEnd(status);
        } else if (left === 0) {
          await cancel(share.id);
          if (!stopped && active.current === share.id) {
            active.current = null;
            setShare(undefined);
            setEnd("expired");
          }
        }
      } catch {
        if (!stopped) setError("Der Übertragungsstatus konnte nicht geprüft werden. Der Link läuft auf dem PC automatisch ab.");
      } finally { polling = false; }
    };
    void poll();
    const timer = window.setInterval(() => void poll(), 1000);
    return () => { stopped = true; window.clearInterval(timer); };
  }, [share]);

  function update(patch: Partial<WalletDraft>) {
    setError("");
    setEnd(undefined);
    if (patch.start !== undefined) setInitialStart(undefined);
    setForm(previous => ({ ...previous, ...patch }));
  }
  async function create() {
    if (!isDesktop || busy || active.current || !certificate || !ip || loading) return;
    const current = ++generation.current;
    setError("");
    setEnd(undefined);
    setBusy(true);
    try {
      const draft = signingDraft(form, initialStart);
      const b = await getBackend();
      if (generation.current !== current) return;
      const result = await b.createWalletPass(draft, issuer, ip);
      if (generation.current !== current) { await b.cancelWalletTransfer(result.id); return; }
      active.current = result.id;
      setSignedBy(issuer);
      setSeconds(result.expires_in);
      setShare({ ...result, until: Date.now() + result.expires_in * 1000 });
    } catch (e) {
      if (generation.current === current) setError(messageOf(e));
    } finally { if (generation.current === current) setBusy(false); }
  }
  async function stop() {
    const id = active.current;
    if (!id || busy) return;
    setBusy(true);
    try {
      await cancel(id);
      if (active.current === id) {
        active.current = null;
        setShare(undefined);
        setError("");
        setEnd("cancelled");
      }
    } catch (e) { setError(messageOf(e)); }
    finally { setBusy(false); }
  }

  return <div className="wallet-builder">
    <div className="wallet-layout">
      <div className="wallet-art">
        <Card form={form} signed={!!share || (end === "downloaded" && issuer === signedBy)} />
        {form.note.trim() && <div className="wallet-note"><strong>Rückseite</strong><p>{form.note.trim()}</p></div>}
        {certificate && <p className="wallet-issuer"><ShieldCheck />{certificate.organization} · {certificate.pass_type}</p>}
        {!share && <p>Vorschau einer persönlichen Karte. Wallet kann die Felder anders anordnen. Eine Terminkarte ersetzt keine Eintrittskarte.</p>}
      </div>
      {share ? <div className="wallet-delivery">
        <h3>Mit dem iPhone scannen</h3>
        <p>Öffne den Link aus der Kamera in Safari. Tippe in Apple Wallet auf „Hinzufügen“.</p>
        {seconds > 0 && <QRCodeSVG value={share.url} marginSize={4} size={238} level="M" role="img" title="QR-Code zum einmaligen Abruf des Wallet-Passes" />}
        <p className="wallet-timer">Ein Abruf · noch {countdown(seconds)}</p>
        <p>Beide Geräte brauchen dasselbe private Netz. Schließe diese Ansicht erst nach dem Abruf.</p>
        <button type="button" disabled={busy} onClick={() => void stop()}>Übertragung beenden</button>
      </div> : <div className="wallet-form">
        {end && <div role="status" className={"wallet-result " + end}>
          {end === "downloaded" && <CheckCircle2 />}{phaseMessage[end]}
        </div>}
        <fieldset disabled={busy}>
          <div className="wallet-kind" role="group" aria-label="Kartenart">
            <button type="button" aria-pressed={!event} onClick={() => update({ kind: "info" })}><WalletCards /> Infokarte</button>
            <button type="button" aria-pressed={event} onClick={() => update({ kind: "event" })}><CalendarDays /> Termin</button>
          </div>
          <div className="wallet-title-info"><label>Titel<input maxLength={60} required value={form.title} placeholder={event ? "z. B. Lerntreffen" : "z. B. Bibliothek"}
            onChange={e => update({ title: e.target.value })} /></label>
            <label>Zusatzinfo<input value={form.detail} maxLength={100} placeholder="Optional" onChange={e => update({ detail: e.target.value })} /></label>
          </div>
          {event && <div className="wallet-date-place">
            <label>Beginn · Ortszeit des PCs<input required type="datetime-local" lang="de" value={form.start} onChange={e => update({ start: e.target.value })} /></label>
            <label>Ort<input value={form.location} maxLength={100} placeholder="Optional" onChange={e => update({ location: e.target.value })} /></label>
          </div>}
          <label>Notiz auf der Rückseite<textarea rows={2} maxLength={600} value={form.note} placeholder="Optional" onChange={e => update({ note: e.target.value })} /></label>
          {!isDesktop ? <p className="wallet-help">In der Windows-App kannst du die Karte mit deinem Apple-Passzertifikat signieren und den QR-Code anzeigen.</p>
            : loading ? <p role="status">Prüfe Zertifikate und Netzwerk …</p> : <>
              {options.issuers.length > 1 && <label>Passzertifikat
                <select value={issuer} onChange={e => { setIssuer(e.target.value); setEnd(undefined); }}>
                  {options.issuers.map(c => <option key={c.id} value={c.id}>{c.pass_type} · {c.organization} · {c.id.slice(0, 8)}</option>)}
                </select>
              </label>}
              {!certificate && <div className="wallet-help">
                <strong>Apple-Passzertifikat fehlt</strong>
                <p>Importiere dein gültiges Pass-Type-ID-Zertifikat mit privatem Schlüssel in Windows unter „Aktueller Benutzer → Eigene Zertifikate“. Öffne dafür deine .p12- oder .pfx-Datei auf dem PC.</p>
                <p>Der Schlüssel bleibt in Windows. Teile die Datei und das Passwort mit niemandem.</p>
              </div>}
              {options.networks.length ? <label>Privates Netzwerk<select value={ip} onChange={e => setIp(e.target.value)}>
                {options.networks.map(net => <option key={net.ip} value={net.ip}>{net.name} · {net.ip}</option>)}
              </select></label> : <p className="wallet-help">Kein privates IPv4-Netz gefunden. Verbinde PC und iPhone mit demselben WLAN.</p>}
              <button type="button" className="wallet-reload" onClick={() => void reload()}><RefreshCw /> Zertifikate und Netzwerk prüfen</button>
            </>}
          <p>Wer den QR-Code im selben Netz sieht, kann die Karte drei Minuten lang einmal abrufen. Nur im vertrauten WLAN nutzen. HTTP ist unverschlüsselt.</p>
          <button type="button" onClick={() => void create()} className="primary" disabled={!isDesktop || !certificate || !ip || loading || !form.title.trim() || (event && !form.start)}>
            <QrCode />{busy ? "Signiere …" : "Signieren und QR-Code anzeigen"}
          </button>
        </fieldset>
      </div>}
    </div>
    {error && <p role="alert">{error}</p>}
  </div>;
}
