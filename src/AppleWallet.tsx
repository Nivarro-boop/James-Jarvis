import { useEffect, useRef, useState } from "react";
import { QRCodeSVG } from "qrcode.react";
import { invoke } from "@tauri-apps/api/core";
import { bookingLink } from "./ticketLogic";

const check = (url: string, stop = false) => invoke<boolean>("wallet_active", { url, stop });

export function AppleWallet({ saved, expanded }: { saved?: Blob; expanded?: boolean }) {
  const [link, setLink] = useState("");
  const [qr, setQr] = useState<{ url: string; local: boolean }>();
  const [note, report] = useState("");
  const [busy, setBusy] = useState(false);
  const [seconds, setSeconds] = useState(120);
  const generation = useRef(0);
  const target = bookingLink(link);
  useEffect(() => () => { generation.current++; }, []);
  useEffect(() => {
    if (!qr) return;
    let active = true;
    const end = Date.now() + 120000;
    const timer = window.setInterval(async () => {
      const remaining = Math.ceil((end - Date.now()) / 1000);
      if (remaining <= 0 || (qr.local && !await check(qr.url).catch(() => false))) {
        if (active) { setQr(undefined); report("Freigabe beendet. Prüfe auf dem iPhone, ob das Ticket gespeichert wurde."); }
      } else if (active) setSeconds(remaining);
    }, 1000);
    return () => {
      active = false;
      window.clearInterval(timer);
      if (qr.local) void check(qr.url, true).catch(() => {});
    };
  }, [qr]);

  async function share(file: Blob) {
    if (!file.size || file.size > 20 * 1024 ** 2) { report("Bitte eine .pkpass-Datei bis 20 MB auswählen."); return; }
    const id = ++generation.current;
    setBusy(true); report("");
    try {
      const data = await file.arrayBuffer();
      if (id !== generation.current) return;
      const url = await invoke<string>("wallet_start", new Uint8Array(data));
      if (id !== generation.current) { await check(url, true); return; }
      setSeconds(120);
      setQr({ url, local: true });
    } catch (e) { report(String(e)); }
    finally { setBusy(false); }
  }
  return <details className="ticket-wallet" open={saved || expanded ? true : undefined}
    onToggle={e => { if (!e.currentTarget.open) { generation.current++; setQr(undefined); setLink(""); } }}>
    <summary>Apple Wallet · Ticket aufs iPhone</summary>
    {qr ? <section className="ticket-handoff">
      <strong>{qr.local ? "Ticket im WLAN abrufen" : new URL(qr.url).hostname}</strong>
      <QRCodeSVG value={qr.url} size={240} marginSize={4} level="M" title="Apple Wallet · Ticket öffnen" />
      <p>Mit der iPhone-Kamera scannen, in Safari öffnen und den Pass mit „Hinzufügen“ speichern.</p>
      <small>{qr.local ? "Ein Abruf möglich" : "Nur die Anzeige endet, der Anbieterlink bleibt gültig"} · {seconds} s</small>
      <button type="button" onClick={() => setQr(undefined)}>{qr.local ? "Freigabe stoppen" : "QR-Code ausblenden"}</button>
    </section> : <>
      <p>PC und iPhone ins gleiche vertrauenswürdige WLAN bringen. Die lokale Übertragung ist unverschlüsselt. Wer den QR-Code sieht, kann das Ticket einmal abrufen. Nach zwei Minuten endet die Freigabe.</p>
      {saved ? <button type="button" disabled={busy} onClick={() => void share(saved)}>Gespeicherten Pass freigeben</button> :
        <label>Originalpass auswählen und freigeben
          <input type="file" accept=".pkpass" disabled={busy} onChange={e => {
            const file = e.target.files?.[0]; e.target.value = "";
            if (file) void share(file);
          }} />
        </label>}
      <label>Oder den Apple-Wallet-Link vom Ticketanbieter einfügen
        <input type="password" autoComplete="off" disabled={busy} placeholder="https://…" value={link} onChange={e => setLink(e.target.value)} />
      </label>
      {link && <small>{target ? "Ziel prüfen · " + target.host : "Bitte einen gültigen, kurzen HTTPS-Link verwenden."}</small>}
      <button type="button" disabled={!target || busy} onClick={() => {
        if (target) { setSeconds(120); report(""); setQr({ url: target.href, local: false }); setLink(""); }
      }}>Wallet-Link als QR-Code anzeigen</button>
      <p>Apple Wallet braucht einen vom Anbieter signierten Pass. PDFs und Bilder bleiben normale Tickets.</p>
    </>}
    {note && <small role="status">{note}</small>}
  </details>;
}
