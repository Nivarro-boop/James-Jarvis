import qrcode from "qrcode-generator";

/** Kein Abruf und kein externer QR-Dienst. URL.href kodiert auch Unicode als ASCII. */
export function makeLinkCode(input: string) {
  const raw = input.trim();
  if (!/^https:\/\/[^/\\\s]/i.test(raw) || /[\s\\\x00-\x1f\x7f]/.test(raw)) {
    throw new Error("Füge einen vollständigen HTTPS-Link ohne Leerzeichen ein.");
  }
  let url: URL;
  try { url = new URL(raw); }
  catch { throw new Error("Prüfe die Linkadresse."); }
  if (url.username || url.password) throw new Error("Links mit Zugangsdaten sind nicht erlaubt.");
  if (url.href.length > 2000) throw new Error("Der Link ist zu lang. Verwende einen kürzeren Original-Link.");
  const code = qrcode(0, "M");
  code.addData(url.href, "Byte");
  code.make();
  return { host: url.host, image: code.createDataURL(4, 16) };
}
