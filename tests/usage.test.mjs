import test from "node:test";
import assert from "node:assert/strict";
import {
  costEuro, energyWh, formatDuration, formatEnergy, formatEuro, formatTokens, normalizeSummary, powerPrice, powerWatts, tokensPerSecond,
} from "../src/usageLogic.ts";

test("energy follows power times compute time", () => {
  // One hour at 120 W is 120 Wh; 30 seconds at 120 W is 1 Wh.
  assert.equal(energyWh(3_600_000, 120), 120);
  assert.equal(energyWh(30_000, 120), 1);
  assert.equal(energyWh(-5, 120), 0);
  assert.equal(costEuro(1000, 0.3), 0.3);
});

test("invalid power settings fall back to defaults", () => {
  assert.equal(powerWatts({ power_watts: 300 }), 300);
  assert.equal(powerWatts({ power_watts: 0 }), 120);
  assert.equal(powerWatts({}), 120);
  assert.equal(powerPrice({ power_price: 0.25 }), 0.25);
  assert.equal(powerPrice({ power_price: -1 }), 0.3);
});

test("numbers read naturally in German", () => {
  assert.equal(formatTokens(950), "950");
  assert.equal(formatTokens(12_400), "12 Tsd.");
  assert.equal(formatTokens(2_500_000), "2,5 Mio.");
  assert.equal(formatDuration(42_000), "42 s");
  assert.equal(formatDuration(125_000), "2 min 5 s");
  assert.equal(formatDuration(3_900_000), "1 h 5 min");
  assert.equal(formatEnergy(0.05), "0,05 Wh");
  assert.equal(formatEnergy(3.24), "3,2 Wh");
  assert.equal(formatEnergy(1500), "1,50 kWh");
  assert.equal(formatEuro(0.004), "unter 1 Cent");
  assert.equal(formatEuro(0.42), "42 Cent");
  assert.equal(formatEuro(3.5), "3,50 €");
});

test("speed of the last answer needs time and tokens", () => {
  assert.equal(tokensPerSecond({ prompt_tokens: 10, completion_tokens: 50, ms: 2000, estimated: false }), 25);
  assert.equal(tokensPerSecond({ prompt_tokens: 10, completion_tokens: 0, ms: 2000, estimated: false }), null);
  assert.equal(tokensPerSecond(null), null);
});

test("summaries from the core are cleaned up", () => {
  assert.equal(normalizeSummary(null), null);
  const summary = normalizeSummary({ today: { requests: 2, ms: "1500", prompt_tokens: -3 }, total: { since: "2026-11-01" }, last: null });
  assert.equal(summary.today.requests, 2);
  assert.equal(summary.today.ms, 1500);
  assert.equal(summary.today.prompt_tokens, 0);
  assert.equal(summary.month.requests, 0);
  assert.equal(summary.total.since, "2026-11-01");
  assert.equal(summary.last, null);
});
