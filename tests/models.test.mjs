import test from "node:test";
import assert from "node:assert/strict";
import { FEATURED, asMemoryMode, compressOptions, compressible, featuredPick, fitLabel, memoryNeed, memorySaving, standardModel, formatBytes, formatCount, hasSpace, isTight, modelFit, ramNeeded, recommendedVariant, shortName, taskLabel, authorOf } from "../src/modelsLogic.ts";

const GB = 1024 ** 3;
const gamingPc = { vram: 8 * GB, ram: 32 * GB, disk_free: 200 * GB };
const laptop = { vram: 0, ram: 16 * GB, disk_free: 50 * GB };

test("fit depends on graphics memory first, then working memory", () => {
  assert.equal(modelFit(4.7 * GB, gamingPc), "gpu");
  assert.equal(modelFit(9 * GB, gamingPc), "mixed");
  assert.equal(modelFit(40 * GB, gamingPc), "too_big");
  assert.equal(modelFit(4 * GB, laptop), "cpu");
  assert.equal(modelFit(12 * GB, laptop), "too_big");
  assert.equal(modelFit(4 * GB, null), "unknown");
  assert.equal(modelFit(4 * GB, { vram: 0, ram: 0, disk_free: 0 }), "unknown");
  assert.equal(modelFit(0, gamingPc), "unknown");
});

// RTX 3050 mit 6 GB und 16 GB Arbeitsspeicher, wie der PC, auf dem James entsteht.
const midPc = { vram: 6 * GB, ram: 15.9 * GB, disk_free: 33 * GB };
const byModel = Object.fromEntries(FEATURED.map(m => [m.model, m]));

test("GPT-OSS 20B runs on 6 GB graphics plus 16 GB memory, 120B does not", () => {
  const small = byModel["gpt-oss:20b"], large = byModel["gpt-oss:120b"];
  assert.equal(modelFit(small.size, midPc), "mixed");
  assert.equal(isTight(small.size, midPc), true);
  assert.equal(fitLabel("mixed", !!small.active), "Läuft flüssig");
  assert.equal(modelFit(large.size, midPc), "too_big");
  assert.equal(ramNeeded(large.size, midPc), 96);
  assert.equal(ramNeeded(small.size, midPc), null);
  assert.equal(featuredPick(FEATURED, midPc)?.model, "gpt-oss:20b");
});

test("Qwen 3.5 4B is the standard, 2B where 4B does not fit", () => {
  assert.equal(standardModel(midPc), "qwen3.5:4b");
  assert.equal(standardModel(null), "qwen3.5:4b");
  assert.equal(standardModel({ vram: 0, ram: 8 * GB, disk_free: 50 * GB }), "qwen3.5:2b");
  assert.ok(byModel["qwen3.5:2b"].size < byModel["qwen3.5:4b"].size);
});

test("featured pick prefers the strongest model that runs smoothly", () => {
  const workstation = { vram: 24 * GB, ram: 128 * GB, disk_free: 1000 * GB };
  assert.equal(modelFit(byModel["gpt-oss:120b"].size, workstation), "mixed");
  assert.equal(featuredPick(FEATURED, workstation)?.strength, 10);
  assert.equal(featuredPick(FEATURED, { vram: 0, ram: 12 * GB, disk_free: 50 * GB })?.model, "qwen3.5:4b");
  assert.equal(featuredPick(FEATURED, { vram: 0, ram: 4 * GB, disk_free: 50 * GB }), null);
  assert.equal(featuredPick(FEATURED, null), null);
  assert.equal(fitLabel("mixed"), "Läuft, etwas langsamer");
  assert.equal(fitLabel("cpu", true), "Läuft ordentlich");
  for (const m of FEATURED) assert.match(m.model, /^[a-z0-9.-]+:[a-z0-9.-]+$/);
});

test("saving modes lower the memory a model needs", () => {
  assert.equal(asMemoryMode("extra"), "extra");
  assert.equal(asMemoryMode(undefined), "normal");
  assert.equal(asMemoryMode("riesig"), "normal");
  assert.equal(memorySaving("normal"), 0);
  assert.ok(memorySaving("extra") > memorySaving("spar"));
  assert.ok(memoryNeed(10 * GB, "extra") < memoryNeed(10 * GB, "spar"));
  assert.ok(memoryNeed(10 * GB, "spar") < memoryNeed(10 * GB));
  // Ein Modell knapp über der Grenze passt im Sparmodus doch.
  const edge = { vram: 0, ram: 16 * GB, disk_free: 100 * GB };
  assert.equal(modelFit(8.3 * GB, edge), "too_big");
  assert.equal(modelFit(8.3 * GB, edge, "extra"), "cpu");
});

test("only unpacked models can be compressed", () => {
  assert.equal(compressible("F16"), true);
  assert.equal(compressible("bf16"), true);
  assert.equal(compressible("Q4_K_M"), false);
  assert.equal(compressible("MXFP4"), false);
  const options = compressOptions(16 * GB, "F16");
  assert.deepEqual(options.map(o => o.quant), ["q8_0", "q4_K_M"]);
  assert.ok(options[1].size < options[0].size && options[0].size < 16 * GB);
  assert.equal(Math.round(compressOptions(32 * GB, "F32")[0].size / GB), Math.round(options[0].size / GB));
  assert.deepEqual(compressOptions(4 * GB, "Q4_K_M"), []);
});

test("disk space keeps a reserve; unknown counts as enough", () => {
  assert.equal(hasSpace(5 * GB, 10 * GB), true);
  assert.equal(hasSpace(9 * GB, 10 * GB), false);
  assert.equal(hasSpace(500 * GB, 0), true);
});

test("recommended variant prefers Q4_K_M that runs fast", () => {
  const variants = [
    { quant: "Q8_0", size: 8.5 * GB }, { quant: "Q4_K_M", size: 4.9 * GB },
    { quant: "Q5_K_M", size: 5.7 * GB }, { quant: "Q3_K_M", size: 4 * GB },
  ];
  assert.equal(recommendedVariant(variants, gamingPc)?.quant, "Q4_K_M");
  // Big model: Q4 does not fit the graphics card, but runs mixed.
  const big = variants.map(v => ({ ...v, size: v.size * 3 }));
  assert.equal(recommendedVariant(big, gamingPc)?.quant, "Q4_K_M");
  // Small graphics card: a smaller quant that runs fast wins.
  const small = { vram: 6 * GB, ram: 16 * GB, disk_free: 100 * GB };
  assert.equal(recommendedVariant([{ quant: "Q4_K_M", size: 5 * GB }, { quant: "Q3_K_M", size: 4 * GB }], small)?.quant, "Q3_K_M");
  // Unknown PC: the preferred quant.
  assert.equal(recommendedVariant(variants, null)?.quant, "Q4_K_M");
  // Only unusual quants: the smallest.
  assert.equal(recommendedVariant([{ quant: "F16", size: 16 * GB }, { quant: "BF16", size: 15 * GB }], gamingPc)?.quant, "BF16");
  assert.equal(recommendedVariant([], gamingPc), null);
});

test("sizes and counts read naturally in German", () => {
  assert.equal(formatBytes(3.4 * GB), "3,4 GB");
  assert.equal(formatBytes(850 * 1024 ** 2), "850 MB");
  assert.equal(formatBytes(0), "–");
  assert.equal(formatCount(1_850_000), "1,9 Mio.");
  assert.equal(formatCount(2100), "2,1 Tsd.");
  assert.equal(formatCount(850), "850");
  assert.equal(formatCount(0), "0");
});

test("names are shortened for display", () => {
  assert.equal(shortName("hf.co/Beispiel/Chat-4B-Instruct-GGUF:Q4_K_M"), "Chat-4B-Instruct · Q4_K_M");
  assert.equal(shortName("hf.co/Beispiel/Chat-4B-GGUF"), "Chat-4B");
  assert.equal(shortName("Beispiel/Coder-14B-GGUF"), "Coder-14B");
  assert.equal(shortName("qwen3.5:4b"), "qwen3.5:4b");
  assert.equal(authorOf("Beispiel/Coder-14B-GGUF"), "Beispiel");
  assert.equal(authorOf("qwen3.5:4b"), "");
  assert.equal(taskLabel("image-text-to-text"), "Text und Bilder");
  assert.equal(taskLabel("text-generation"), "Text");
  assert.equal(taskLabel("other"), "");
});
