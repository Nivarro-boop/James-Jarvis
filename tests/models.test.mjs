import test from "node:test";
import assert from "node:assert/strict";
import { formatBytes, formatCount, hasSpace, modelFit, recommendedVariant, shortName, taskLabel, authorOf } from "../src/modelsLogic.ts";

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
