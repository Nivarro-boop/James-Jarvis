import { useEffect, useRef, useState } from "react";
import { Check, Download, Plus, Search, Ticket, Trash2 } from "lucide-react";
import { readableSize, ticketType } from "./ticketLogic";

export type TicketItem = { blob: Blob; name: string; key?: string };
type Row = { key: string; name: string; time: number };
const library = () => caches.open("james-tickets");

export function TicketLibrary({ current, select }: { current?: TicketItem; select: (item?: TicketItem) => void }) {
  const [rows, setRows] = useState<Row[]>([]);
  const [query, search] = useState("");
  const [busy, lock] = useState(false);
  const [error, report] = useState("");
  const [remove, ask] = useState(false);
  const [url, link] = useState("");
  const input = useRef<HTMLInputElement>(null);

  async function load() {
    const cache = await library();
    const entries = await Promise.all((await cache.keys()).map(async request => {
      const file = await cache.match(request);
      const encoded = file?.headers.get("X-Name");
      if (!file || !encoded) return;
      const key = new URL(request.url).pathname;
      return { key, name: decodeURIComponent(encoded), time: Number(file.headers.get("X-Saved") ?? 0) };
    }));
    setRows(entries.filter((row): row is Row => !!row).sort((a,b) => b.time - a.time));
  }
  useEffect(() => { void load().catch(() => report("Lokale Ticketliste nicht verfügbar.")); }, []);
  useEffect(() => {
    ask(false);
    const href = current && URL.createObjectURL(current.blob);
    link(href ?? "");
    return () => { if (href) URL.revokeObjectURL(href); };
  }, [current]);

  async function action(run: () => Promise<void>) {
    report(""); lock(true);
    try { await run(); }
    catch { report("Ticket konnte nicht geladen oder gespeichert werden."); }
    finally { lock(false); }
  }
  function importTicket(file?: File) {
    if (!file) return;
    if (!ticketType(file.name) || !file.size || file.size > 20 * 1024 ** 2) {
      report("Bitte ein Bild, PDF oder einen Wallet-Pass mit bis zu 20 MB auswählen.");
      return;
    }
    report(""); select({ name: file.name, blob: file });
  }
  async function save() {
    if (!current) return;
    const cache = await library();
    const key = "/tickets/" + crypto.randomUUID();
    await cache.put(key, new Response(current.blob, { headers: {
      "X-Name": encodeURIComponent(current.name), "X-Saved": String(Date.now()), "Content-Type": "application/octet-stream",
    }}));
    select({ ...current, key }); search(""); await load();
  }
  async function forget() {
    if (!current?.key) return;
    await (await library()).delete(current.key);
    window.dispatchEvent(new Event(current.key));
    select(undefined); await load();
  }
  const visible = rows.filter(row => row.name.toLowerCase().includes(query.trim().toLowerCase()));
  return <section className="ticket-library" aria-label="Meine Tickets">
    <input type="file" ref={input} hidden accept=".pdf,.pkpass,.jpg,.jpeg,.png,.gif,.webp,.heic"
      onChange={e => { importTicket(e.target.files?.[0]); e.target.value = ""; }} />
    <div className="ticket-toolbar">
      <strong>Meine Tickets · {rows.length}</strong>
      <button type="button" disabled={busy} onClick={() => input.current?.click()}><Plus size={16}/>Datei wählen</button>
    </div>
    {!!rows.length && <details open={!current || undefined}>
      <summary>Gespeicherte Tickets</summary>
      {rows.length > 3 && <label className="ticket-filter"><Search size={16}/><input type="search" value={query} placeholder="Nach Dateiname suchen" onChange={e => search(e.target.value)}/></label>}
      <div className="ticket-list">
        {visible.map(row => <button key={row.key} type="button" disabled={busy} aria-pressed={current?.key === row.key}
          onClick={() => void action(async () => {
            const response = await (await library()).match(row.key);
            if (!response) { await load(); throw Error(); }
            select({ ...row, blob: await response.blob() });
          })}>
          <Ticket size={17}/><span>{row.name}</span><small>{row.time ? new Date(row.time).toLocaleDateString("de-AT") : "Aus Chat"}</small>
          {current?.key === row.key && <Check size={16}/>}
        </button>)}
        {!visible.length && <p>Kein passender Dateiname.</p>}
      </div>
    </details>}
    {current ? <div className="ticket-preview">
      <div><Ticket size={26}/><strong>{current.name}</strong></div>
      <small>{ticketType(current.name)} · {readableSize(current.blob.size)} · {current.key ? "Lokal gespeichert" : "Nur ausgewählt"}</small>
      <div>
        {current.key ? <button type="button" disabled={busy} onClick={() => remove ? void action(forget) : ask(true)}>
          <Trash2 size={15}/>{remove ? "Aus James löschen?" : "Entfernen"}</button> :
          <button type="button" disabled={busy} onClick={() => void action(save)}>Lokal speichern</button>}
        {remove ? <button type="button" onClick={() => ask(false)}>Abbrechen</button> :
          url && <a href={url} download={current.name}><Download size={15}/>Download</a>}
      </div>
    </div> : <p>Wähle ein PDF, ein Bild oder einen Apple-Wallet-Pass. Gespeicherte Tickets bleiben auf diesem PC, auch wenn du den Chat löschst.</p>}
    {error && <p role="alert" className="local-error">{error}</p>}
  </section>;
}
