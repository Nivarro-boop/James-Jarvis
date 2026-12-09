import assert from "node:assert/strict";
import test from "node:test";
import { budgetSeconds, durationText, earningIntent, moneyCents, previewBudget } from "../src/earnings.ts";
import { readPlannerDrafts, researchKey, writePlannerDraft } from "../src/plannerDrafts.ts";

test("drafts keep partial inputs and original sources across runs and reloads", () => {
  const entries = new Map();
  const storage = {
    get length() { return entries.size; },
    key: i => [...entries.keys()][i],
    getItem: key => entries.get(key) ?? null,
    setItem: (key, value) => entries.set(key, value),
  };
  const first = researchKey({ started: 12000, generation: 1 });
  const second = researchKey({ started: 12000, generation: 2 });
  const manual = researchKey({ started: null });
  const draft = { minutes: "45,5", currency: "CHF", jobs: [{
    id: 1, title: "Mein Titel", minutes: "12,", payout: "", cost: "0",
    hit: { title: "Original", reward: "50 CHF", url: "https://github.com/example/project/issues/1" },
  }] };
  const empty = { minutes: "30", currency: "EUR", jobs: [] };
  writePlannerDraft(storage, first, draft);
  writePlannerDraft(storage, second, empty);
  writePlannerDraft(storage, manual, empty);
  assert.equal(entries.size, 3);
  assert.deepEqual(readPlannerDrafts(storage), {
    drafts: { [first]: draft, [second]: empty, [manual]: empty }, unreadable: false,
  });
  entries.set([...entries.keys()][1], "broken JSON");
  writePlannerDraft(storage, manual, { ...empty, jobs: [null] });
  assert.deepEqual(readPlannerDrafts(storage), { drafts: { [first]: draft }, unreadable: true });
});

test("custom time budgets accept fractional local units and reject invalid values", () => {
  assert.equal(budgetSeconds("1,5", 3600), 5400);
  assert.equal(budgetSeconds("0.5", 604800), 302400);
  assert.equal(budgetSeconds("1", 1), 1);
  for (const value of ["", "0", "-5", "1e9", "∞", "1:00", "1,5,0", "9999999999999999999"]) {
    assert.equal(budgetSeconds(value, 60), null);
  }
});

test("the countdown keeps seconds and crosses day boundaries", () => {
  assert.equal(durationText(0), "0 Sek.");
  assert.equal(durationText(90061), "1 T 1 Std. 1 Min. 1 Sek.");
  assert.equal(durationText(5400), "1 Std. 30 Min.");
});

test("browser preview accepts a budget in the chat command", () => {
  assert.equal(previewBudget("Verdiene in 1 Stunde und 45 Minuten so viel Geld wie möglich"), 6300);
  assert.equal(previewBudget("Verdiene 2,5 Tage lang Geld"), 216000);
  assert.equal(previewBudget("Verdiene Geld"), null);
  assert.equal(previewBudget("Verdiene Geld für -5 Minuten"), null);
});

test("two-hour search and withdrawal requests open their respective workflows", () => {
  const request = "Hol in 2h so viel Geld wie möglich ran";
  assert.equal(earningIntent(request), "research");
  assert.equal(previewBudget(request), 7200);
  assert.equal(earningIntent("Geld ran holen für 90 min"), "research");
  for (const text of ["Zahl mein Geld aus", "Wie kann ich Geld auszahlen?", "Mein verdientes Geld auszahlen"]) {
    assert.equal(earningIntent(text), "payout");
  }
  assert.equal(earningIntent("Wieviel Geld kostet das?"), null);
});

test("planner converts entered decimal amounts to exact minor units", () => {
  assert.equal(moneyCents("0,29"), 29);
  assert.equal(moneyCents(" 34.5 "), 3450);
  assert.equal(moneyCents("0"), 0);
  for (const invalid of ["", "1.234", "-2", "1e6", "1 000", "10000000000.01"]) {
    assert.equal(moneyCents(invalid), null);
  }
});

test("autopilot status keeps only known fields", async () => {
  const { normalizeAutopilot, AUTOPILOT_IDLE } = await import("../src/earnings.ts");
  assert.deepEqual(normalizeAutopilot(null), AUTOPILOT_IDLE);
  const s = normalizeAutopilot({ state: "running", started: 10, deadline: 20, step: "Arbeitet", submitted: 1, limit: 3,
    results: [{ title: "Typo", url: "https://github.com/a/b/issues/1", reward: "$50", status: "eingereicht", pr: "https://github.com/a/b/pull/2", extra: 1 }, null, "x"] });
  assert.equal(s.state, "running");
  assert.equal(s.results.length, 1);
  assert.deepEqual(s.results[0], { title: "Typo", url: "https://github.com/a/b/issues/1", reward: "$50", status: "eingereicht", detail: "", pr: "https://github.com/a/b/pull/2", pay: "" });
  assert.equal(normalizeAutopilot({ state: "hacked" }).state, "idle");
  assert.equal(normalizeAutopilot({ state: "finished", submitted: "3" }).submitted, 0);
});

test("autopilot phrases open the earning panel", async () => {
  const { earningIntent } = await import("../src/earnings.ts");
  assert.equal(earningIntent("Autopilot 2h"), "research");
});

test("money questions and payment steps", async () => {
  const { moneyQuestion, payStep, normalizeAutopilot } = await import("../src/earnings.ts");
  for (const q of ["Wo ist mein Geld?", "Wie komme ich zu meinem Geld", "wie komm ich an mein Geld", "Geld-Status", "Wann bekomme ich mein Geld?"])
    assert.ok(moneyQuestion(q), q);
  assert.ok(!moneyQuestion("Verdien Geld in 2h"));
  assert.deepEqual(["", "offen", "angenommen", "bezahlt", "abgelehnt"].map(payStep), [0, 0, 1, 2, -1]);
  assert.equal(normalizeAutopilot({ results: [{ status: "eingereicht", pay: "bezahlt" }] }).results[0].pay, "bezahlt");
});

test("autopilot strategy keeps proven repositories", async () => {
  const { normalizeAutopilot } = await import("../src/earnings.ts");
  const s = normalizeAutopilot({ strategy: { works: [{ repo: "good/app", sent: 2, accepted: 1, paid: 1, rejected: 0 }, { repo: "" }, null] } });
  assert.deepEqual(s.works, [{ repo: "good/app", sent: 2, accepted: 1, paid: 1, rejected: 0 }]);
  assert.deepEqual(normalizeAutopilot({}).works, []);
});

test("ledger keeps real amounts only and formats money", async () => {
  const { normalizeLedger, moneyText, LEDGER_EMPTY } = await import("../src/earnings.ts");
  assert.deepEqual(normalizeLedger(null), LEDGER_EMPTY);
  const l = normalizeLedger({ income: { USD: 5000, xx: 3, EUR: -1 }, costs_usd: 35, pool_usd: 2465, self_funded: true, percent: 50,
    entries: [{ time: 1, cents: 5000, kind: "einnahme", currency: "USD", text: "Prämie" }, { cents: 0, currency: "USD" }, { cents: 5, currency: "dollar" }] });
  assert.deepEqual(l.income, { USD: 5000 });
  assert.equal(l.entries.length, 1);
  assert.equal(l.self_funded, true);
  assert.match(moneyText(5000, "USD"), /50,00/);
  assert.match(moneyText(3000, "EUR"), /30,00/);
});

test("money engine amounts", async () => {
  const { centsOf } = await import("../src/earnings.ts");
  assert.equal(centsOf("4,90"), 490);
  assert.equal(centsOf(" 12 € "), 1200);
  assert.equal(centsOf("0"), null);
  assert.equal(centsOf("abc"), null);
});
