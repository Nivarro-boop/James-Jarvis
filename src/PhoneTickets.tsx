import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { QRCodeSVG } from "qrcode.react";
import { invoke } from "@tauri-apps/api/core";
import { Mail, Smartphone, Wallet, Wifi, X } from "lucide-react";
import { TicketLibrary, type TicketItem as Ticket } from "./TicketLibrary";
import { useStore } from "./store";
import { useWorkspaceDialog } from "./workspaceDialog";
import { AppleWallet } from "./AppleWallet";
import { phoneName } from "./ticketLogic";

type Session = { id: string; seconds: number; code: string | null; connected: boolean; name: string; pending: boolean; delivered: boolean };
let pairingUrl = "";

type MailState = {
  address: string | null; google: boolean; write: boolean; read: boolean;
  auto: { checked: number; sent: number; uncertain: number; error: string } | null;
};
function MailDelivery({ ticket, name }: { ticket?: Ticket; name: string }) {
  const [state, set] = useState<MailState>();
  const [email, address] = useState("");
  const [code, change] = useState("");
  const [waiting, verify] = useState(false);
  const [busy, lock] = useState(false);
  const [note, report] = useState("");
  const [lastSent, sent] = useState<Blob>();
  const tooLarge = !!ticket && ticket.blob.size > 18 * 1024 ** 2;
  const delivered = !!ticket && lastSent === ticket.blob;
  useEffect(() => { report(""); }, [ticket?.blob]);
  async function act(action: string) {
    lock(true); report("");
    try {
      if (action === "send" && ticket && state?.address) {
        await invoke("phone_mail_send", new Uint8Array(await ticket.blob.arrayBuffer()), {
          headers: { "x-james-recipient": state.address }
        });
        sent(ticket.blob);
        report("Gmail hat " + ticket.name + " angenommen. Öffne den Anhang in Apple Mail.");
        return;
      }
      const value = action === "verify" ? code : action === "auto_on" ? state?.address : email.trim();
      const next = await invoke<MailState>("phone_mail_pair", { action, value });
      set(next);
      if (action === "start") { verify(true); report("Sechsstelligen Code aus der E-Mail eingeben. Er gilt zehn Minuten."); }
      if (action === "remove" || action === "verify") { verify(false); address(""); change(""); }
    } catch (e) { report(String(e)); }
    finally { lock(false); }
  }
  useEffect(() => { void act("status"); }, []);
  const auto = state?.auto;
  useEffect(() => {
    if (!auto || busy) return;
    let active = true;
    const timer = window.setInterval(async () => {
      try {
        const next = await invoke<MailState>("phone_mail_pair", { action: "status", value: "" });
        if (active) set(next);
      } catch { if (active) report("Der aktuelle Gmail-Status ist nicht verfügbar."); }
    }, 10000);
    return () => { active = false; window.clearInterval(timer); };
  }, [auto, busy]);
  const ready = state?.google && state.write;
  return <section className="setting-card">
    <h3>James → {name} · per Mail</h3>
    {!state?.address && <p>Bestätige einmal deine Adresse aus Apple Mail. Danach kannst du neue Tickets aus Gmail automatisch dorthin schicken lassen.</p>}
    {state && !ready && <p>{!state.google ? "Google unter Einstellungen → Erweitert → Verbindungen zu anderen Apps anmelden." : "Unter Einstellungen → Erweitert → Datenschutz und Gedächtnis den Google-Schreibzugriff aktivieren."}</p>}
    {state?.address ? <>
      <strong>{state.address}</strong>
      <div className="ticket-auto">
        <button type="button" role="switch" aria-checked={!!auto} disabled={busy || (!auto && (!ready || !state.read))}
          onClick={() => void act(auto ? "auto_off" : "auto_on")}>
          Neue Tickets automatisch senden<span aria-hidden="true" />
        </button>
        <p>Solange James läuft, prüft er Gmail etwa jede Minute. Ab Aktivierung sendet er erkannte Ticketanhänge ohne Rückfrage an die bestätigte Adresse. Nach einer Pause holt er verpasste Mails nach.</p>
        {!state.read && <p>Bitte unter Datenschutz und Gedächtnis „Gmail &amp; Kalender lesen“ aktivieren.</p>}
        {auto && <div role="status">
          <strong>{!ready || !state.read ? "Pausiert" : auto.error ? "Verbindung prüfen" : "Aktiv"} · {auto.sent} an Gmail übergeben</strong>
          {!!auto.checked && <p>Zuletzt geprüft am {new Date(auto.checked).toLocaleString("de-AT")}</p>}
          {auto.error && <p>{auto.error}</p>}
          {auto.uncertain > 0 && <p>{auto.uncertain} unbestätigt. Bitte prüfe „Gesendet“ in Gmail. James sendet diese Anhänge nicht erneut.</p>}
        </div>}
        <details><summary>Welche Tickets erkennt James?</summary>
          <p>Wallet-Tickets (.pkpass) sowie als Ticket erkennbare PDFs, PNGs und JPEGs bis je 18 MB. Betreff und Dateiname helfen bei der Zuordnung. Links und reine App-Tickets bleiben in Gmail.</p>
          <p>James prüft die Anhänge lokal ohne KI. Die Erkennung kann sich irren. Öffne nur Tickets von Anbietern, bei denen du bestellt hast. In Wallet bestätigst du das Hinzufügen selbst.</p>
        </details>
      </div>
      <p>{ticket ? ticket.name : "Für den manuellen Versand oben eine Datei wählen."}</p>
      {tooLarge && <p>Für E-Mail sind maximal 18 MB möglich. Wähle WLAN für diese Datei.</p>}
      {delivered ? <button type="button" onClick={() => {sent(undefined); report("");}}>Erneuten Versand freigeben</button> :
        <button type="button" className="primary" disabled={!ready || !ticket || busy || tooLarge} onClick={() => void act("send")}>Ticket per Gmail senden</button>}
      <details><summary>Empfänger ändern</summary><button type="button" disabled={busy} onClick={() => void act("remove")}>Adresse entfernen</button></details>
    </> : <>
      <label>Empfänger auf dem iPhone<input type="email" placeholder="name@icloud.com" disabled={busy || waiting} value={email} onChange={e => address(e.target.value)} /></label>
      {waiting ? <>
        <label>Bestätigungscode<input inputMode="numeric" maxLength={6} value={code} onChange={e => change(e.target.value)} /></label>
        <button type="button" disabled={busy || code.length !== 6} onClick={() => void act("verify")}>Adresse bestätigen</button>
        <button type="button" disabled={busy} onClick={() => {verify(false); change(""); report("");}}>Neu anfordern</button>
      </> : <button type="button" disabled={!ready || !email || busy} onClick={() => void act("start")}>Code per Gmail senden</button>}
    </>}
    {note && <p role="status">{note}</p>}
  </section>;
}

export function PhoneButton({ saved }: { saved?: Ticket }) {
  const [visible, setVisible] = useState(false);
  return <>
    <button type="button" className="phone-button" title="Tickets ans iPhone senden" aria-label="Tickets ans iPhone senden"
      onClick={() => setVisible(true)}><Smartphone size={19} />{saved ? "Ans iPhone senden" : <span>Tickets aufs iPhone</span>}</button>
    {visible && createPortal(<PhoneTickets saved={saved} close={() => setVisible(false)} />, document.body)}
  </>;
}

function PhoneTickets({ saved, close }: { saved?: Ticket; close: () => void }) {
  const dialog = useWorkspaceDialog();
  const name = useStore(s => phoneName(s.settings.user_name));
  const [session, update] = useState<Session | null>();
  const [ticket, select] = useState(saved);
  const [mode, choose] = useState<"mail" | "wifi" | "wallet">("mail");
  const [busy, setBusy] = useState(false);
  const [error, report] = useState("");
  const [approved, confirm] = useState("");
  useEffect(() => {
    let alive = true;
    async function refresh() {
      try {
        const state = await invoke<Session | null>("phone_status", { stop: false });
        if (alive) update(state);
      } catch { if (alive) report("Die iPhone-Verbindung braucht die Windows-App."); }
    }
    void refresh();
    const timer = window.setInterval(refresh, 1200);
    return () => { alive = false; window.clearInterval(timer); };
  }, []);

  async function act(action: "pair" | "stop" | "send") {
    setBusy(true); report("");
    try {
      if (action === "pair") {
        pairingUrl = (await invoke<{url:string}>("phone_pair", {name})).url;
        confirm("");
      } else if (action === "stop") {
        pairingUrl = ""; confirm("");
      } else if (session?.connected && session.id === approved && ticket) {
        if (!ticket.blob.size || ticket.blob.size > 20 * 1024 ** 2) throw new Error("Bitte eine Datei bis 20 MB auswählen.");
        const data = await ticket.blob.arrayBuffer();
        await invoke("phone_send", new Uint8Array(data), { headers: { "x-james-session": session.id } });
      }
      update(await invoke<Session | null>("phone_status", { stop: action === "stop" }));
    } catch (e) { report(String(e)); }
    finally { setBusy(false); }
  }
  return <dialog ref={dialog} className="settings phone-dialog" aria-label="Tickets ans iPhone" onCancel={e => {e.preventDefault(); close();}}>
    <div className="settings-heading"><h2>Tickets ans iPhone</h2><button type="button" onClick={close} aria-label="Schließen"><X /></button></div>
    <div className="settings-scroll">
      <TicketLibrary current={ticket} select={select} />
      <div className="ticket-modes" role="group" aria-label="Übertragung">
        <button type="button" aria-pressed={mode === "mail"} onClick={() => choose("mail")}><Mail size={17}/>Mail</button>
        <button type="button" aria-pressed={mode === "wifi"} onClick={() => choose("wifi")}><Wifi size={17}/>{session?.connected ? "Verbunden" : "WLAN"}</button>
        <button type="button" aria-pressed={mode === "wallet"} onClick={() => choose("wallet")}><Wallet size={17}/>Wallet</button>
      </div>
      <div hidden={mode !== "mail"}><MailDelivery ticket={ticket} name={name} /></div>
      {mode === "wifi" && <>
      <section className="setting-card">
        <h3>James → {session?.name ?? name} · per WLAN</h3>
        <p>Für Kino, Bahn, Flüge, Konzerte, Sport und weitere Tickets. Verwende ein vertrauenswürdiges privates WLAN. Die Übertragung ist unverschlüsselt.</p>
        {!session && <button type="button" className="primary" disabled={busy || session === undefined} onClick={() => void act("pair")}>iPhone koppeln</button>}
        {session && <>
          {!session.code && pairingUrl && <section className="ticket-handoff">
            <QRCodeSVG value={pairingUrl} size={210} marginSize={4} title="James in Safari öffnen" />
            <p>Code mit der iPhone-Kamera scannen und Safari offen lassen.</p>
          </section>}
          {session.code && <>
            <h4>{session.connected ? "Verbunden" : "Safari auf dem iPhone öffnen"} · {session.code.toUpperCase()}</h4>
            <label className="check"><input type="checkbox" checked={approved === session.id} onChange={e => confirm(e.target.checked ? session.id : "")} /> Der Code stimmt mit meinem iPhone überein</label>
          </>}
          <p>Auch bei geschlossenem Dialog noch {Math.floor(session.seconds / 60)} min {session.seconds % 60} s aktiv.</p>
          <button type="button" disabled={busy} onClick={() => void act("stop")}>Verbindung beenden</button>
        </>}
      </section>
      <section className="setting-card">
        {ticket && <p>{ticket.name}</p>}
        <button type="button" className="primary" disabled={!ticket || busy || !session?.connected || session.id !== approved || session.pending} onClick={() => void act("send")}>
          An {session?.name ?? name} senden
        </button>
        <p role="status">{session?.pending ? "Ticket wartet auf dem iPhone. Tippe dort auf Öffnen." : session?.delivered ? "Letztes Ticket wurde abgerufen." : "Ein Ticket pro Übertragung, bis 20 MB."}</p>
      </section>
      {error && <p role="alert" className="local-error">{error}</p>}
      </>}
      {mode === "wallet" && <AppleWallet expanded key={ticket?.key ?? ticket?.name} saved={ticket && /\.pkpass$/i.test(ticket.name) ? ticket.blob : undefined} />}
    </div>
  </dialog>;
}
