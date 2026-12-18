export type Point = { lat: number; lon: number };
export function ticketType(file: string) {
  if (/\.pkpass$/i.test(file)) return "Apple Wallet";
  if (/\.pdf$/i.test(file)) return "PDF";
  if (/\.(png|jpe?g|gif|webp|heic)$/i.test(file)) return "Bild";
  return "";
}

export function readableSize(bytes: number) {
  return bytes < 1048576 ? Math.max(1, Math.ceil(bytes / 1024)) + " KB"
    : (bytes / 1048576).toLocaleString("de-AT", { maximumFractionDigits: 1 }) + " MB";
}
export function phoneName(name?: string) {
  const person = (name ?? "").trim().replace(/\s+/g, " ");
  return person ? Array.from(person).slice(0, 52).join("") + " iPhone" : "Mein iPhone";
}

// QR enthält ausschließlich den öffentlichen HTTPS-Link. Keine Zahlungsanforderung.
export function bookingLink(input: string) {
  try {
    const url = new URL(input);
    if (url.protocol !== "https:" || url.username || url.password || url.port || url.href.length > 900) return null;
    return { href: url.href, host: url.hostname };
  } catch { return null; }
}
export type Place = Point & { city: string; zip: string };
export const venues = [
  { id: "gasometer", name: "Wien · Gasometer", lat: 48.1857, lon: 16.42122 },
  { id: "scn", name: "Wien · SCN", lat: 48.26842, lon: 16.39848 },
  { id: "linz", name: "Pasching · PlusCity", lat: 48.24337, lon: 14.23598 },
  { id: "stpoelten", name: "St. Pölten", lat: 48.21684, lon: 15.65175 },
  { id: "metropol", name: "Innsbruck · Metropol", lat: 47.26927, lon: 11.3902 },
];

export function distance(a: Point, b: Point) {
  const rad = Math.PI / 180;
  const h = Math.sin((b.lat - a.lat) * rad / 2) ** 2 + Math.cos(a.lat * rad) * Math.cos(b.lat * rad) * Math.sin((b.lon - a.lon) * rad / 2) ** 2;
  return 12742 * Math.asin(Math.sqrt(Math.min(1, h)));
}

export function nearestVenues(point?: Point) {
  return venues.map(v => ({ ...v, km: point ? distance(point, v) : Infinity })).sort((a, b) => a.km - b.km);
}

// Auszug AT.zip, Gemeinde, PLZ, repräsentativer Ortspunkt. GeoNames CC BY 4.0.
// https://download.geonames.org/export/zip/AT.zip
export function places(raw: string): Place[] {
  return raw.trim().split(/\r?\n/).map(line => {
    const [city, zip, lat, lon] = line.split("|");
    return { city, zip, lat: Number(lat), lon: Number(lon) };
  });
}

export function nearestPlace(point: Point, towns: Place[]) {
  let nearest: Place | undefined;
  let best = 20;
  for (const town of towns) {
    const km = distance(point, town);
    if (km < best) { best = km; nearest = town; }
  }
  return nearest;
}

export function manualPlace(input: string, towns: Place[]) {
  const normalize = (s: string) => s.trim().toLowerCase().replace(/\bsankt\s+/, "st. ");
  const name = normalize(input);
  const matches = towns.filter(t => t.zip === name || normalize(t.city) === name ||
    normalize(t.zip + " " + t.city) === name);
  if (!matches.length || matches.some(t => distance(t, matches[0]) > 25)) return undefined;
  return matches[0];
}

export function coordinates(input: string): Point | undefined {
  const parts = /^(-?\d{1,2}(?:\.\d+)?)\s*[,;]\s*(-?\d{1,3}(?:\.\d+)?)$/.exec(input.trim());
  if (!parts) return;
  const lat = Number(parts[1]), lon = Number(parts[2]);
  if (Math.abs(lat) <= 90 && Math.abs(lon) <= 180) return { lat, lon };
}

// Nur das dokumentierte Save-Format. Die Signatur prüft Google.
export function walletLink(input: string) {
  const url = input.trim();
  return /^https:\/\/pay\.google\.com\/gp\/v\/save\/[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$/.test(url) ? url : null;
}

export function filmId(query: string) {
  return query === "Dune Part Three" ? "dune-part-three" : query === "Avengers Doomsday" ? "avengers-doomsday" : "";
}
