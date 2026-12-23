import test from "node:test";
import assert from "node:assert/strict";
import { buchstabiert, deutscheAussprache, jahreszahl, ordinalzahl, zahlwort } from "../src/deutschText.ts";
import { spokenForm, speechText } from "../src/speech.ts";

const say = text => deutscheAussprache(spokenForm(speechText(text)));

test("German numbers are spelled out as spoken", () => {
  assert.equal(zahlwort(0), "null");
  assert.equal(zahlwort(1), "eins");
  assert.equal(zahlwort(21), "einundzwanzig");
  assert.equal(zahlwort(101), "hunderteins");
  assert.equal(zahlwort(1001), "tausendeins");
  assert.equal(zahlwort(2026), "zweitausendsechsundzwanzig");
  assert.equal(zahlwort(101000), "hunderteintausend");
  assert.equal(zahlwort(2500000), "zwei Millionen fünfhunderttausend");
  assert.equal(zahlwort(-7), "minus sieben");
  assert.equal(jahreszahl(1999), "neunzehnhundertneunundneunzig");
  assert.equal(jahreszahl(2026), "zweitausendsechsundzwanzig");
  assert.deepEqual([1, 3, 6, 7, 8, 16, 20, 21].map(n => ordinalzahl(n)),
    ["erste", "dritte", "sechste", "siebte", "achte", "sechzehnte", "zwanzigste", "einundzwanzigste"]);
  assert.equal(ordinalzahl(6, "en"), "sechsten");
});

test("dates, times, years, decimals and phone numbers read naturally", () => {
  assert.equal(say("Am 6. Dezember 2026 um 14:30 Uhr."), "Am sechsten Dezember zweitausend sechsundzwanzig um vierzehn Uhr dreißig.");
  assert.equal(say("Seit 1999 sind es 3,5 Grad."), "Seit neunzehnhundert neunundneunzig sind es drei Komma fünf Grad.");
  assert.equal(say("Das kostet 1500 Euro."), "Das kostet tausend fünfhundert Euro.");
  assert.equal(say("Ruf 0664 1234567 an."), "Ruf null sechs sechs vier eins zwei drei vier fünf sechs sieben an.");
  assert.equal(say("Termin 2026-01-15."), "Termin fünfzehnter Januar zweitausend sechsundzwanzig.");
  assert.equal(say("Der 3. Platz, 5-10 Leute, -3 Grad."), "Der dritte Platz, fünf bis zehn Leute, minus drei Grad.");
  assert.equal(say("Ich habe 1 Erinnerung und 1 Termin um 1 Uhr."), "Ich habe eine Erinnerung und ein Termin um ein Uhr.");
  assert.equal(say("Es gibt 10 000 Nutzer."), "Es gibt zehntausend Nutzer.");
});

test("abbreviations, English words and acronyms sound German", () => {
  assert.equal(say("Hey, ich bin James."), "Hej, ich bin James.");
  assert.equal(say("Schick z. B. eine E-Mail mit dem PDF usw."), "Schick zum Beispiel eine I-Mejl mit dem Pe-De-Eff und so weiter.");
  assert.equal(say("Das Update für ChatGPT ist online."), "Das Apdejt für Tschätt Ge Pe Te ist onlein.");
  assert.equal(say("Die ABC-Liste und XYZ."), "Die A-Be-Zeh-Liste und Ix-Üpsilon-Zett.");
  assert.equal(buchstabiert("öbb"), "Ö-Be-Be");
  // Wörter, die nur so aussehen, bleiben stehen.
  assert.equal(say("Jameson mailt Updates."), "Jameson mailt Apdejts.");
  assert.equal(say("Rot (oder blau) und A/B."), "Rot, oder blau, und A oder B.");
});

test("own voice text matches the model's format and is cut into short chunks", async () => {
  const { modelText, textIds, speechChunks, mixProfile } = await import("../src/jamesModel.ts");
  assert.equal(modelText("Hallo  Welt"), "<de>Hallo Welt.</de>");
  assert.equal(modelText("„Grüß dich“ — sagt er!"), "<de>\"Grüß dich\" - sagt er!</de>");
  const indexer = Array.from({ length: 128 }, (_, i) => (i === 0x7e ? -1 : i));
  assert.deepEqual(textIds("a~b", indexer), [97, 98]);
  assert.deepEqual(textIds("a\u{1F600}", indexer), [97]);
  const long = "Eins, " + "wort ".repeat(60) + "ende. Zwei! Drei?";
  const chunks = speechChunks(long, 120);
  assert.ok(chunks.every(c => c.length <= 120));
  assert.ok(chunks.at(-1).endsWith("ende. Zwei! Drei?"));
  assert.equal(chunks.join(" ").replace(/\s+/g, " "), long.replace(/\s+/g, " "));
  // Kurze Sätze werden gemeinsam gesprochen, nach einer Frage beginnt ein neuer Abschnitt.
  assert.deepEqual(speechChunks("Alles klar. Ich mache das. Soll ich? Gut."), ["Alles klar. Ich mache das. Soll ich?", "Gut."]);
  assert.deepEqual(speechChunks("Hallo. Hallo. Hallo.", 12), ["Hallo.", "Hallo.", "Hallo."]);
  const { seededNoise } = await import("../src/jamesModel.ts");
  assert.deepEqual([...seededNoise(6)], [...seededNoise(6)]);
  const many = seededNoise(20000);
  const mean = many.reduce((a, b) => a + b, 0) / many.length;
  const sd = Math.sqrt(many.reduce((a, b) => a + (b - mean) ** 2, 0) / many.length);
  assert.ok(Math.abs(mean) < 0.05 && Math.abs(sd - 1) < 0.05);
  const style = (a, b) => ({ style_ttl: { dims: [1, 1, 2], data: [[[a, a]]] }, style_dp: { dims: [1, 1, 1], data: [[[b]]] } });
  const mixed = mixProfile([{ style: style(1, 10), weight: 3 }, { style: style(3, 20), weight: 1 }]);
  assert.deepEqual([...mixed.ttl], [1.5, 1.5]);
  assert.deepEqual([...mixed.dp], [12.5]);
  assert.deepEqual(mixed.ttlDims, [1, 1, 2]);
});

test("own voice splits long uninterrupted words without partial Unicode characters", async () => {
  const { speechChunks } = await import("../src/jamesModel.ts");
  const longWord = "Donaudampfschifffahrtsgesellschaft".repeat(7);
  const chunks = speechChunks(longWord);
  assert.deepEqual(chunks, [longWord.slice(0, 180), longWord.slice(180)]);
  const unicode = "a".repeat(179) + "𐍈b";
  assert.deepEqual(speechChunks(unicode), [unicode.slice(0, 179), "𐍈b"]);
});

test("own voice keeps German closing quotations and pauses after quoted questions", async () => {
  const { speechChunks } = await import("../src/jamesModel.ts");
  const { pauseAfter } = await import("../src/kokoroText.ts");
  const question = "Sie fragt: „Geht das?“";
  assert.deepEqual(speechChunks(`${question} Danach geht sie.`), [question, "Danach geht sie."]);
  assert.equal(pauseAfter(question), 0.36);
});

test("bei Uhrzeiten entfallen führende Nullen, bei Telefonnummern bleiben sie erhalten", () => {
  assert.equal(say("Um 08:05 Uhr geht es los."), "Um acht Uhr fünf geht es los.");
  assert.equal(say("Von 01:00 bis 09:30."), "Von ein Uhr bis neun Uhr dreißig.");
  assert.equal(say("Start 00:00 Uhr. Ende 07 Uhr."), "Start null Uhr. Ende sieben Uhr.");
  assert.equal(say("Wecker: 06:15."), "Wecker: sechs Uhr fünfzehn.");
  assert.equal(say("Ruf 0800 an."), "Ruf null acht null null an.");
  assert.equal(spokenForm("Endstand 2:1, Code 08:15, um 25:66, 29:05 Uhr."), "Endstand 2:1, Code 08:15, um 25:66, 29:05 Uhr.");
});
