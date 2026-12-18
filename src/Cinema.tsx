import { useEffect, useState } from "react";
import { getBackend } from "./backend";
import { Ticket } from "lucide-react";
import { filmId, nearestVenues, bookingLink } from "./ticketLogic";
import { TicketLocation, Wallet, useIphoneCheckout, type TicketPosition } from "./TicketTools";
import { QRCodeSVG } from "qrcode.react";
import { AppleWallet } from "./AppleWallet";
import { PhoneButton } from "./PhoneTickets";
import { useStore } from "./store";
import type { ChatMessage } from "./chatLogic";

type Show = { time: string; date: string; format: string; path: string };
type Result = { title: string; target: string };

export function Cinema({ message, last }: { message: ChatMessage; last: boolean }) {
  const allowed = useStore(s => s.settings.tool_permissions?.web !== false);
  // Alte Gespräche dürfen weder den Standort noch neue Suchanfragen auslösen.
  const legacy = /^Wähle dein Kino für (Dune Part Three|Avengers Doomsday)\./.exec(message.text);
  const saved = (message.turn ?? -1) < 0 && /^(Kinotickets|Tickets) für (.{1,125})\. Für die Suche in deiner Nähe /.exec(message.text);
  const request = message.ticket ?? (legacy ? { query: legacy[1], cinema: true }
    : saved ? { query: saved[2], cinema: saved[1] === "Kinotickets" } : null);
  if (!request) return null;
  if (!allowed) return <p>Für die Ticketsuche ist „Web &amp; Wetter“ im Datenschutz deaktiviert.</p>;
  return <Booking key={message.id} title={request.query} movie={request.cinema} active={last && !!message.ticket} />;
}

function Booking({ title, movie, active }: { title: string; movie: boolean; active: boolean }) {
  const [location, locate] = useState<TicketPosition>();
  const [cinema, choose] = useState("");
  const [film, select] = useState(filmId(title));
  const [results, setResults] = useState<Result[]>([]);
  const [shows, show] = useState<Show[]>([]);
  const [date, day] = useState("");
  const [status, report] = useState("");
  const [iphone, preferPhone] = useIphoneCheckout();
  const [handoff, setHandoff] = useState<{ href: string; host: string; label: string }>();
  useEffect(() => setHandoff(undefined), [iphone, cinema, film, date, location]);
  const venues = nearestVenues(location?.point);
  const city = location?.city ?? "";
  const terms = (movie ? "Kino " : "") + title;
  const search = "https://duckduckgo.com/?q=" + encodeURIComponent(terms + " " + city + " Tickets");

  function setVenue(id: string) {
    choose(id); select(filmId(title)); show([]); setResults([]); report("");
  }

  useEffect(() => {
    if (!cinema && !city) return;
    let current = true;
    async function run() {
      report(cinema ? "Spielplan wird geladen …" : "Suche nach Ticketangeboten …");
      const { invoke } = await import("@tauri-apps/api/core");
      if (!current) return;
      if (!cinema || !film) {
        const list = await invoke<Result[]>("ticket_search", { cinema: cinema || null, query: cinema ? title : terms, city: cinema ? "" : city });
        if (!current) return;
        setResults(list);
        report(list.length ? "" : "Keine Treffer. Versuche ein anderes Kino oder die Websuche.");
        if (cinema) {
          const match = list.find(r => r.title.toLowerCase() === title.toLowerCase()) ?? (list.length === 1 ? list[0] : null);
          if (match) select(match.target);
        }
        return;
      }
      const list = await invoke<Show[]>("cinema_schedule", { cinema, film });
      if (!current) return;
      show(list);
      day(list[0]?.date ?? "");
      report(list.length ? "" : "Keine kommenden Vorstellungen gefunden. Wähle ein anderes Kino oder prüfe das Programm direkt.");
    }
    void run().catch(() => { if (current) report("Der Dienst ist gerade nicht verfügbar. Öffne die Suche direkt im Browser."); });
    return () => { current = false; };
  }, [cinema, film, title, terms, city, location]);

  async function open(url: string) {
    try { await (await getBackend()).openUrl(url); }
    catch { report("Der Browser konnte nicht geöffnet werden."); }
  }

  function book(url: string, label: string) {
    if (!iphone) return void open(url);
    const link = bookingLink(url);
    setHandoff(link ? { ...link, label } : undefined);
    report(link ? "" : "Kein geeigneter QR-Link. Öffne den Treffer stattdessen im PC-Browser.");
  }

  const storageId = film || (movie ? "film-" : "event-") + encodeURIComponent(title.toLowerCase());
  return <section className="cinema-card" aria-label="Tickets in der Nähe">
    <strong><Ticket size={20} /> {title}</strong>
    <TicketLocation active={active} value={location} onLocate={position => {
      locate(position);
      const nearest = nearestVenues(position.point)[0];
      setVenue(movie && nearest.km <= 80 ? nearest.id : "");
    }} />
    {movie && <div>
      <select aria-label="Kino auswählen" value={cinema} onChange={e => setVenue(e.target.value)}>
        <option value="">{city ? "Alle Kinos · Websuche" : "Hollywood Megaplex wählen"}</option>
        {venues.map(v => <option key={v.id} value={v.id}>{v.name}{Number.isFinite(v.km) ? " · " + v.km.toLocaleString("de-AT", { maximumFractionDigits: 1 }) + " km" : ""}</option>)}
      </select>
      {cinema && !!results.length && <select aria-label="Film auswählen" value={film} onChange={e => { show([]); select(e.target.value); }}>
        <option value="">Film auswählen</option>
        {results.map(r => <option key={r.target} value={r.target}>{r.title}</option>)}
      </select>}
      {!!shows.length && <select aria-label="Datum" value={date} onChange={e => day(e.target.value)}>
        {[...new Set(shows.map(s => s.date))].map(d => <option key={d}>{d}</option>)}
      </select>}
    </div>}
    {cinema && location?.point && <small>Luftlinie · Die Vorauswahl berücksichtigt fünf Megaplex-Kinos. Weitere Kinos findest du über „Alle Kinos“.</small>}
    <label><input type="checkbox" checked={iphone} onChange={e => preferPhone(e.target.checked)} /> Auf dem iPhone buchen · Apple Pay, falls verfügbar</label>
    {!!shows.length && <div>{shows.filter(s => s.date === date).map(s =>
      <button key={s.path} type="button" onClick={() => book("https://www.megaplex.at" + s.path, [venues.find(v => v.id === cinema)?.name, date, s.time, s.format].join(" · "))}>{s.time} · {s.format} {iphone ? "QR" : "↗"}</button>)}</div>}
    {iphone && handoff && <section className="ticket-handoff" aria-live="polite">
      <strong>{handoff.label}</strong>
      <QRCodeSVG value={handoff.href} size={240} marginSize={4} level="M" title={"Buchungslink zu " + handoff.host} />
      <strong>{handoff.host}</strong>
      <p>Mit der iPhone-Kamera öffnen und den Anbieter prüfen. Wähle an der Kasse Apple Pay, falls angeboten. Der QR-Code öffnet nur die Seite.</p>
      <button type="button" onClick={() => void open(handoff.href)}>Am PC öffnen ↗</button>
      <button type="button" onClick={() => setHandoff(undefined)}>Schließen</button>
    </section>}
    {!cinema && !!results.length && <><small>Webtreffer für {city} · Verfügbarkeit und Preis beim Anbieter prüfen</small>
      {results.map(r => <button className="ticket-hit" key={r.target} type="button" onClick={() => book(r.target, r.title)}>
        {r.title} {iphone ? "· QR" : "↗"} <small>{new URL(r.target).hostname}</small>
      </button>)}</>}
    {status && <small role="status">{status}</small>}
    <div>
      {movie && film && <button type="button" onClick={() => void open("https://www.megaplex.at/film/" + (cinema ? cinema + "/" : "") + film)}>Filmprogramm ↗</button>}
      {city && <button type="button" onClick={() => void open(search)}>Websuche für {city} ↗</button>}
    </div>
    <small>Sitzplätze, Buchung und Zahlung bestätigst du beim Anbieter.</small>
    <Wallet />
    <TicketFile key={storageId} film={storageId} />
  </section>;
}

// Eine vom Nutzer gewählte Originaldatei pro Film, getrennt von Verlauf und KI-Anhängen.
function TicketFile({ film }: { film: string }) {
  const key = "/cinema/" + film;
  const [ticket, attach] = useState<{ url: string; name: string; blob: Blob }>();
  const [error, report] = useState("");
  const [busy, setBusy] = useState(true);
  useEffect(() => {
    let active = true;
    const refresh = async () => {
      try {
        const saved = await (await caches.open("james-tickets")).match(key);
        const name = decodeURIComponent(saved?.headers.get("X-Name") ?? "");
        const blob = await saved?.blob();
        if (active) attach(blob && name ? { url: URL.createObjectURL(blob), name, blob } : undefined);
      } catch { if (active) report("Der lokale Ticketspeicher ist nicht verfügbar."); }
      finally { if (active) setBusy(false); }
    };
    void refresh();
    window.addEventListener(key, refresh);
    return () => { active = false; window.removeEventListener(key, refresh); };
  }, [key]);
  useEffect(() => () => { if (ticket) URL.revokeObjectURL(ticket.url); }, [ticket]);

  async function save(file?: File) {
    report("");
    if (file && (!/\.(pdf|pkpass|jpe?g|png|gif|webp|heic)$/i.test(file.name) || !file.size || file.size > 20 * 1024 ** 2)) {
      report("Bitte PDF, Wallet-Pass oder Bild bis 20 MB auswählen.");
      return;
    }
    setBusy(true);
    try {
      const cache = await caches.open("james-tickets");
      if (file) await cache.put(key, new Response(file, { headers: {
        "X-Name": encodeURIComponent(file.name), "X-Saved": String(Date.now()), "Content-Type": "application/octet-stream",
      } }));
      else await cache.delete(key);
      window.dispatchEvent(new Event(key));
    } catch { report("Die Ticketdatei konnte nicht aktualisiert werden."); setBusy(false); }
  }
  return <>
    <AppleWallet key={ticket?.url ?? "empty"} saved={ticket && /\.pkpass$/i.test(ticket.name) ? ticket.blob : undefined} />
    <details open={!!ticket || undefined}>
    <summary>{ticket ? "Mein Ticket · " + ticket.name : "Ticket nach dem Kauf speichern"}</summary>
    {ticket ? <div>
      <PhoneButton saved={{ ...ticket, key }} />
      <a href={ticket.url} download={ticket.name}>Ticket herunterladen</a>
      <button type="button" disabled={busy} onClick={() => void save()}>Aus James entfernen</button>
    </div> : <>
      <p>Wähle die Originaldatei vom Anbieter. Die Kopie bleibt lokal in James, auch wenn du den Chat löschst. Die Datei geht nicht an die KI.</p>
      <input type="file" disabled={busy} aria-label="Originalticket lokal speichern" accept=".pdf,.pkpass,.jpg,.jpeg,.png,.gif,.webp,.heic" onChange={e => {
        const file = e.target.files?.[0];
        if (file) void save(file);
        e.target.value = "";
      }} />
    </>}
    {error && <small role="alert">{error}</small>}
    </details>
  </>;
}
