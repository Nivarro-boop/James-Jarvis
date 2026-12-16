import { useEffect, useState } from "react";
import { QrCode, X } from "lucide-react";
import { useWorkspaceDialog } from "./workspaceDialog";
import { makeLinkCode } from "./qrLogic";

function generate(value: string) {
  try { return { code: makeLinkCode(value), error: "" }; }
  catch (e) { return { code: null, error: e instanceof Error ? e.message : "QR-Code konnte nicht erstellt werden." }; }
}

export default function LinkCode({ initial, onClose }: { initial: string; onClose: () => void }) {
  const dialog = useWorkspaceDialog();
  const [link, setLink] = useState(initial);
  const [result, setResult] = useState(() => initial ? generate(initial) : null);
  const code = result?.code;
  useEffect(() => {
    if (!code) return;
    const timeout = window.setTimeout(onClose, 5 * 60_000);
    return () => window.clearTimeout(timeout);
  }, [code, onClose]);

  return <dialog ref={dialog} className="settings link-code" aria-labelledby="qr-title" onCancel={onClose}>
    <header className="settings-heading">
      <h2 id="qr-title"><QrCode aria-hidden="true" /> Auf dem Handy öffnen</h2>
      <button type="button" aria-label="Schließen" onClick={onClose}><X size={18} /></button>
    </header>
    {code ? <>
      <strong dir="ltr">{code.host}</strong>
      <img src={code.image} alt="QR-Code zum Öffnen des Links" />
      <p>Mit der Handykamera scannen und den Link öffnen. Bei einem Wallet-Ticket auf „Hinzufügen“ tippen.</p>
      <p>Die Anzeige schließt nach 5 Minuten. Der Link bleibt so lange gültig, wie der Anbieter festlegt.</p>
      <button onClick={() => setResult(null)}>Link ändern</button>
    </> : <form onSubmit={e => { e.preventDefault(); setResult(generate(link)); }}>
      <label htmlFor="qr-link">Ticket- oder Webseitenlink</label>
      <input id="qr-link" type="text" inputMode="url" autoFocus autoComplete="off" spellCheck={false}
        placeholder="https://…" value={link} onChange={e => { setLink(e.target.value); setResult(null); }} />
      {result?.error && <span role="alert">{result.error}</span>}
      <p>James erstellt den Code auf diesem Gerät. Für Apple Wallet brauchst du einen Wallet-Link vom Anbieter. Wer den Code sieht, kann ihn scannen.</p>
      <button className="primary" disabled={!link.trim()}>QR-Code anzeigen</button>
    </form>}
  </dialog>;
}
