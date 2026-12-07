import test from "node:test";
import assert from "node:assert/strict";
import { emailProblem, lastSyncText, passwordProblem, projectHost, storedSummary } from "../src/accountLogic.ts";

test("stored summary lists only kinds with entries, singular and plural", () => {
  assert.equal(storedSummary({ conversation: 12, memory: 1, note: 0, task: 3, skill: 0 }), "12 Gespräche · 1 Erinnerung · 3 Aufgaben");
  assert.equal(storedSummary({}), "Noch nichts gespeichert");
  assert.equal(storedSummary(null), "Noch nichts gespeichert");
  assert.equal(storedSummary({ skill: 1, note: 2 }), "2 Notizen · 1 Fähigkeit");
});

test("last sync time reads as a short German text", () => {
  const now = 1_800_000_000_000;
  const seconds = now / 1000;
  assert.equal(lastSyncText(0, now), "Noch nie abgeglichen");
  assert.equal(lastSyncText(seconds - 20, now), "Gerade eben abgeglichen");
  assert.equal(lastSyncText(seconds - 5 * 60, now), "Vor 5 Min. abgeglichen");
  assert.equal(lastSyncText(seconds - 3 * 3600, now), "Vor 3 Std. abgeglichen");
  assert.match(lastSyncText(seconds - 3 * 86_400, now), /^Zuletzt am \d{2}\.\d{2}\.\d{4} abgeglichen$/);
});

test("password and email checks match the core rules", () => {
  assert.equal(passwordProblem("kurz"), "Bitte ein Passwort mit mindestens 8 Zeichen wählen.");
  assert.equal(passwordProblem("langesPasswort"), "");
  assert.equal(passwordProblem("langesPasswort", "anderes"), "Die beiden Passwörter stimmen nicht überein.");
  assert.equal(passwordProblem("x".repeat(73)), "Das Passwort darf höchstens 72 Zeichen haben.");
  assert.equal(emailProblem("a@b.at"), "");
  assert.equal(emailProblem("keine-mail"), "Bitte eine gültige E-Mail-Adresse eingeben.");
  assert.equal(projectHost("https://abcdefgh.supabase.co/"), "abcdefgh.supabase.co");
});
