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

test("measured GPU energy counts as measured, the rest is estimated", async () => {
  const { totalEnergyWh, measurement, averageGpuWatts, emptyTotals } = await import("../src/usageLogic.ts");
  // 339 458 mJ in 5055 ms: what a real RTX 3050 measured for one answer (about 67 W).
  const measured = { ...emptyTotals(), ms: 5055, gpu_mj: 339_458, gpu_ms: 5055 };
  assert.ok(Math.abs(totalEnergyWh(measured, 300) - 339_458 / 3_600_000) < 1e-12);
  assert.equal(measurement(measured), "measured");
  assert.equal(Math.round(averageGpuWatts(measured)), 67);
  // Half measured: the other 3600 s are estimated with the given power.
  const partly = { ...emptyTotals(), ms: 3_600_000 + 1000, gpu_mj: 3_600_000, gpu_ms: 1000 };
  assert.ok(Math.abs(totalEnergyWh(partly, 100) - 101) < 1e-9);
  assert.equal(measurement(partly), "partly");
  assert.equal(measurement({ ...emptyTotals(), ms: 10 }), "estimated");
  assert.equal(measurement(emptyTotals()), "none");
  assert.equal(averageGpuWatts(emptyTotals()), null);
});

test("typed power values are clamped before saving", async () => {
  const { clampWatts, clampPrice } = await import("../src/usageLogic.ts");
  assert.equal(clampWatts(""), 120);
  assert.equal(clampWatts(2), 5);
  assert.equal(clampWatts(99999), 3000);
  assert.equal(clampWatts("149.6"), 150);
  assert.equal(clampPrice(""), 0.3);
  assert.equal(clampPrice(0), 0);
  assert.equal(clampPrice(-1), 0.3);
  assert.equal(clampPrice(12), 5);
  assert.equal(clampPrice(0.2849), 0.285);
});

test("summaries keep measured energy of the last answer", async () => {
  const { normalizeSummary } = await import("../src/usageLogic.ts");
  const summary = normalizeSummary({ total: { gpu_mj: 500, gpu_ms: 20 }, last: { completion_tokens: 3, ms: 20, gpu_mj: 500 } });
  assert.equal(summary.total.gpu_mj, 500);
  assert.equal(summary.last.gpu_mj, 500);
  assert.equal(normalizeSummary({ last: { ms: 5, gpu_mj: null } }).last.gpu_mj, null);
});
