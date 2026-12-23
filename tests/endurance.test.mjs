import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_ENDURANCE, DURATIONS, TOKEN_BUDGETS, enduranceArgument, spokenEndurance, elapsedLabel, durationLabel, tokenLabel } from "../src/enduranceLogic.ts";
import { findComposerCommand, matchingComposerCommands } from "../src/composerCommands.ts";

test("Ausdauer ist über das Menü und mit oder ohne Auftrag erreichbar", () => {
  assert.equal(findComposerCommand(" /Ausdauer ").action, "endurance");
  assert.equal(matchingComposerCommands("ausd", true)[0].name, "ausdauer");
  assert.equal(enduranceArgument("/ausdauer"), "");
  assert.equal(enduranceArgument(" /AUSDAUER  Finde 3 Quellen\nund vergleiche sie "), "Finde 3 Quellen\nund vergleiche sie");
  for (const other of ["/ausdauer/test", "/ausdauermodus", "Erkläre /ausdauer", "Ausdauer", "/qr https://example.org"]) {
    assert.equal(enduranceArgument(other), null);
  }
});

test("Nur die ausdrückliche Sprachform aktiviert Ausdauer", () => {
  for (const text of ["Im Ausdauermodus, plane ein Referat", "im Ausdauer-Modus plane ein Referat", "Im Ausdauer Modus: plane ein Referat"]) {
    assert.equal(spokenEndurance(text), "plane ein Referat");
  }
  for (const other of ["Ausdauer", "Was macht James im Ausdauermodus?", "Im Ausdauermodus.", "Im Ausdauermodus   ", "Stopp"]) {
    assert.equal(spokenEndurance(other), null);
  }
});

test("Zeit und geschätzte Tokens bleiben auch bei langen Aufträgen lesbar", () => {
  assert.ok(DURATIONS.includes(DEFAULT_ENDURANCE.minutes));
  assert.ok(TOKEN_BUDGETS.includes(DEFAULT_ENDURANCE.tokens));
  assert.ok(DURATIONS.every(n => n >= 5 && n <= 240));
  assert.ok(TOKEN_BUDGETS.every(n => n >= 50_000 && n <= 2_000_000));
  assert.equal(durationLabel(120), "2 Std.");
  assert.equal(durationLabel(15), "15 Min.");
  assert.equal(elapsedLabel(0), "00:00");
  assert.equal(elapsedLabel(3599.8), "59:59");
  assert.equal(elapsedLabel(7263), "2:01:03");
  assert.equal(tokenLabel(1250000), "1.250.000");
});
