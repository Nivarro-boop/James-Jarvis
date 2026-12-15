import { test } from "node:test";
import assert from "node:assert/strict";
import { findComposerCommand } from "../src/composerCommands.ts";
import { appCommand } from "../src/voiceLogic.ts";
import { calendarDraft, countdown, localStart, signingDraft, walletForm, phaseMessage } from "../src/walletLogic.ts";

test("local commands open Wallet and Google, free-form card details stay a model request", () => {
  assert.equal(findComposerCommand("/wallet").action, "wallet");
  assert.equal(appCommand("Öffne Apple Wallet"), "wallet");
  assert.equal(appCommand("Wallet Pass erstellen"), "wallet");
  assert.equal(appCommand("Google Workspace verbinden"), "connections");
  assert.equal(appCommand("Erstelle einen Wallet Pass für die Lerngruppe"), null);
});

test("calendar instants preserve their timezone and hidden input stays out of an info card", () => {
  const start = "2027-03-16T17:05:00+05:30";
  const draft = calendarDraft({ title: "Lernrunde", location: "Bücherei", start: { dateTime: start }, meet: "private" });
  const form = walletForm(draft);
  assert.equal(form.kind, "event");
  assert.equal(form.start, localStart(start));
  assert.equal(signingDraft(form).start, "2027-03-16T11:35:00.000Z");
  const precise = "2027-03-16T17:05:33+05:30";
  assert.equal(signingDraft(form, precise).start, "2027-03-16T11:35:33.000Z");
  const info = signingDraft({ ...form, kind: "info", title: "  Meine Karte  ", issuer: "wrong", url: "not-an-input" });
  assert.deepEqual(info, { kind: "info", title: "Meine Karte", detail: "", start: "", location: "", note: "" });
});

test("all-day calendar cards keep the calendar date without inventing a time", () => {
  const draft = calendarDraft({ title: "Projekttag", start: { date: "2027-04-04" }, location: "Köln" });
  assert.equal(draft.kind, "info");
  assert.equal(draft.detail, "Ganztägig · 04.04.2027");
  assert.equal(draft.note, "Köln");
  assert.equal(signingDraft(walletForm(draft)).start, "");
});

test("invalid or empty data cannot start a signature", () => {
  const info = walletForm({ title: "Entwurf" });
  assert.throws(() => signingDraft({ ...info, title: "  " }), /Titel/);
  assert.throws(() => signingDraft({ ...info, note: "x".repeat(601) }), /600/);
  for (const start of ["", "not a date", "2026-02-30T09:00", "2026-01-05T25:00"]) {
    assert.throws(() => signingDraft({ ...info, kind: "event", start }), /Beginn/);
  }
  assert.equal(walletForm({ title: 99, kind: "other", start: "invalid" }).title, "");
});

test("transfer timers and feedback distinguish retrieval from adding a pass to an iPhone", () => {
  assert.equal(countdown(180), "3:00");
  assert.equal(countdown(0.1), "0:01");
  assert.equal(countdown(-2), "0:00");
  assert.match(phaseMessage.downloaded, /abgerufen/);
  assert.doesNotMatch(phaseMessage.downloaded, /hinzugefügt/i);
  assert.match(phaseMessage.expired, /abgelaufen/);
});
