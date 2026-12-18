import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { getBackend } from "./backend";
import { AppleWallet } from "./AppleWallet";
import { coordinates, manualPlace, nearestPlace, places, walletLink, type Point } from "./ticketLogic";

const AUTO = "james.ticket.location";
const WALLET = "james.ticket.wallet";
export function useIphoneCheckout() {
  return usePreference("james.ticket.iphone");
}
function usePreference(key: string) {
  const enabled = useSyncExternalStore(onChange => {
    window.addEventListener(key, onChange);
    return () => window.removeEventListener(key, onChange);
  }, () => localStorage.getItem(key) === "yes");
  return [enabled, (value: boolean) => {
    if (value) localStorage.setItem(key, "yes");
    else localStorage.removeItem(key);
    window.dispatchEvent(new Event(key));
  }] as const;
}

export function Wallet({ settings = false }: { settings?: boolean }) {
  const [enabled, change] = usePreference(WALLET);
  const [iphone, preferPhone] = useIphoneCheckout();
  const [link, setLink] = useState("");
  const [error, report] = useState("");
  const [auto, toggle] = usePreference(AUTO);
  async function open(url: string) {
    report("");
    try { await (await getBackend()).openUrl(url); setLink(""); }
    catch { report("Google Wallet konnte nicht geöffnet werden."); }
  }
  const target = walletLink(link);
  return <>
    {settings && <div className="setting-card"><h4>Tickets in der Nähe</h4>
      <label className="check"><input type="checkbox" checked={auto} onChange={e => toggle(e.target.checked)} /> Bei jeder neuen Ticketsuche den Gerätestandort anfragen</label>
      <p>James berechnet Entfernungen lokal. Die Suche sendet Titel und Kino an Megaplex oder Suchbegriff und Ort an DuckDuckGo. Koordinaten werden nicht gespeichert.</p>
    </div>}
    {settings && <div className="setting-card"><h4>Apple Pay beim Anbieter</h4>
      <label className="check"><input type="checkbox" checked={iphone} onChange={e => preferPhone(e.target.checked)} /> Buchungslinks als QR-Code fürs iPhone anzeigen</label>
      <p>Scanne den Link mit der Kamera. Wenn der Anbieter Apple Pay anbietet, kannst du dort den Betrag prüfen und die Zahlung bestätigen. James speichert keine Zahlungsdaten.</p>
    </div>}
    {settings && <AppleWallet />}
    <details className="ticket-wallet" open={settings || enabled || undefined}>
      <summary>Google Wallet</summary>
      <label className="check"><input type="checkbox" checked={enabled} onChange={e => change(e.target.checked)} /> Bei Tickets immer anzeigen</label>
      <p>Dein Konto wählst du bei Google. James kann keine Karten auslesen oder Zahlungen auslösen.</p>
      <button type="button" onClick={() => void open("https://wallet.google.com/")}>Meine Wallet öffnen ↗</button>
      {!settings && <>
        <label>„Zu Google Wallet hinzufügen“-Link vom Anbieter
          <input type="password" autoComplete="off" placeholder="https://pay.google.com/gp/v/save/…" value={link}
            onChange={e => { setLink(e.target.value); report(""); }} />
        </label>
        <button type="button" disabled={!target} onClick={() => target && void open(target)}>Bei Google hinzufügen ↗</button>
        {link && !target && <small>Bitte den vollständigen Google-Speicherlink aus der Buchungsbestätigung einfügen.</small>}
      </>}
      {error && <small role="alert">{error}</small>}
    </details>
  </>;
}

type Location = { city: string; point?: Point; accuracy?: number; precise?: boolean };
let cached: ReturnType<typeof places> | undefined;
async function towns() {
  return cached ??= places((await import("./places-at.txt?raw")).default);
}

export function TicketLocation({ active, value, onLocate }: {
  active: boolean; value?: Location; onLocate: (location: Location) => void;
}) {
  const [auto, toggle] = usePreference(AUTO);
  const [input, setInput] = useState("");
  const [notice, report] = useState("");
  const [pending, setPending] = useState(false);
  const generation = useRef(0);
  async function locate(manual?: string) {
    const id = ++generation.current;
    setPending(true); report("");
    try {
      const data = await towns();
      if (id !== generation.current) return;
      if (manual !== undefined) {
        const point = coordinates(manual);
        if (point) {
          const town = nearestPlace(point, data);
          if (town) {
            setInput("");
            onLocate({ point, city: town.city, precise: true });
          } else report("Außerhalb des österreichischen Ortsverzeichnisses. Gib bitte den Ortsnamen ein.");
          return;
        }
        const match = manualPlace(manual, data);
        if (!match) {
          if (/^[\p{L} .'-]{2,80}$/u.test(manual.trim())) onLocate({ city: manual.trim() });
          else report("Bitte einen Ort oder eine eindeutige österreichische PLZ eingeben.");
        } else onLocate({ city: match.city, point: match });
        return;
      }
      const pos = await new Promise<GeolocationPosition>((resolve, reject) =>
        navigator.geolocation.getCurrentPosition(resolve, reject, { enableHighAccuracy: true, maximumAge: 0, timeout: 12000 }));
      if (id !== generation.current) return;
      const point = { lat: pos.coords.latitude, lon: pos.coords.longitude };
      const town = nearestPlace(point, data);
      if (!town || pos.coords.accuracy > 10000) {
        report("Kein zuverlässiger Ort in Österreich gefunden. Bitte den Ort eingeben.");
        return;
      }
      onLocate({ point, city: town.city, accuracy: Math.ceil(pos.coords.accuracy) });
    } catch {
      if (id === generation.current) report("Standort nicht verfügbar. Prüfe die Windows-Standortfreigabe oder gib den Ort ein.");
    } finally { if (id === generation.current) setPending(false); }
  }
  useEffect(() => {
    if (active && auto) void locate();
    else setPending(false);
    return () => { generation.current++; };
  }, [active, auto]);
  return <>
    <div>
      <button type="button" disabled={pending} onClick={() => void locate()}>{pending ? "Standort wird ermittelt …" : "Standort verwenden"}</button>
      <input type="text" autoComplete="off" aria-label="Ort, PLZ oder Koordinaten" placeholder="Ort, PLZ oder Koordinaten" value={input} maxLength={80}
        onChange={e => setInput(e.target.value)} onKeyDown={e => { if (e.key === "Enter") { e.preventDefault(); void locate(input); } }} />
      <button type="button" disabled={!input.trim()} onClick={() => void locate(input)}>Suchen</button>
    </div>
    <label><input type="checkbox" checked={auto} onChange={e => toggle(e.target.checked)} /> Standort bei neuen Ticketsuchen automatisch anfragen</label>
    <small>Entfernungen berechnet James lokal. Nur Suchbegriff und Ort oder Kino gehen an DuckDuckGo bzw. Megaplex. Koordinaten z. B. 48.2085, 16.3721</small>
    {notice && <small role="status">{notice}</small>}
    {value && <strong>{value.city} · {value.accuracy !== undefined ? "Gerätestandort ± " + value.accuracy + " m" : value.precise ? "eingegebene Koordinaten" : value.point ? "ungefähre Ortsmitte" : "Ortssuche"}</strong>}
    <small>Ortsdaten aus GeoNames.org · Österreich, bearbeitet · CC BY 4.0</small>
  </>;
}
export type TicketPosition = Location;
