import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { coordinates, distance, manualPlace, nearestPlace, nearestVenues, places, walletLink } from "../src/ticketLogic.ts";
import { JAMES_MODELS, jamesLabel, STANDARD_MODEL } from "../src/modelsLogic.ts";
import { bookingLink, phoneName, ticketType, readableSize } from "../src/ticketLogic.ts";

test("Ticketübersicht unterscheidet Originalpässe, PDFs und Bilder", () => {
  assert.equal(ticketType("Flug.PKPASS"), "Apple Wallet");
  assert.equal(ticketType("Show.pdf"), "PDF");
  assert.equal(ticketType("Karte.HEIC"), "Bild");
  assert.equal(ticketType("Karte.pdf.exe"), "");
  assert.equal(readableSize(1024), "1 KB");
  assert.equal(readableSize(18 * 1024 ** 2), "18 MB");
});

test("iPhone verwendet den Einrichtungsnamen", () => {
  assert.equal(phoneName("  Max "), "Max iPhone");
  assert.equal(phoneName(" "), "Mein iPhone");
});

test("iPhone-Übergabe erhält den Buchungslink und verwirft ungeeignete Ziele", () => {
  const href = "https://www.megaplex.at/ticket/58691/299853";
  assert.deepEqual(bookingLink(href), { href, host: "www.megaplex.at" });
  for (const bad of ["http://kino.at", "https://kino.at@evil.test/", "javascript:alert(1)", href + "a".repeat(900)]) {
    assert.equal(bookingLink(bad), null);
  }
});

const towns = places(readFileSync(new URL("../src/places-at.txt", import.meta.url), "utf8"));

test("Standard und Pro haben eindeutige lokale Dateien", () => {
  assert.deepEqual(JAMES_MODELS.map(m => jamesLabel(m.file)), ["Standard · 2B", "Standard · 4B", "Pro · 9B"]);
  assert.equal(STANDARD_MODEL, JAMES_MODELS[0].file);
  for (const model of JAMES_MODELS) assert.equal(model.entry.model, model.file);
});

test("Standort bleibt lokal und bestimmt das nächste Kino", () => {
  const scn = coordinates("48.26842, 16.39848");
  assert.equal(nearestVenues(scn)[0].id, "scn");
  assert.equal(nearestPlace(scn, towns).city, "Wien");
  assert.equal(nearestVenues(coordinates("48.18570; 16.42122"))[0].id, "gasometer");
  assert.equal(nearestVenues(manualPlace("3100 St. Pölten", towns))[0].id, "stpoelten");
  assert.equal(nearestVenues(manualPlace("Innsbruck", towns))[0].id, "metropol");
  assert.equal(nearestVenues(manualPlace("Pasching", towns))[0].id, "linz");
  assert.equal(nearestPlace({ lat: 51, lon: 2 }, towns), undefined);
  assert.equal(coordinates("96, 123"), undefined);
  assert.equal(coordinates("49, 185"), undefined);
  assert.equal(distance(scn, scn), 0);
  assert.equal(manualPlace("nicht vorhanden", towns), undefined);
  assert.ok(towns.every(p => p.lat > 46 && p.lat < 50 && p.lon > 9 && p.lon < 18));
});

test("Wallet akzeptiert nur den signierten Linktyp des Ausstellers", () => {
  const url = "https://pay.google.com/gp/v/save/abc.DEF_12.xy-9";
  assert.equal(walletLink(" " + url), url);
  for (const bad of [url.replace("https", "http"), url.replace(".com", ".com.evil.test"),
    url.replace(".com", ".com@evil.test"), url + "?next=evil", url + "/xx", "javascript:alert(1)", "https://pay.google.com/gp/v/save/not-signed"]) {
    assert.equal(walletLink(bad), null);
  }
});
