import test from "node:test";
import assert from "node:assert/strict";
import { localPlan } from "../src/modelsLogic.ts";
import { phraseSpeed, voiceTone } from "../src/jamesModel.ts";
import { deutscheAussprache } from "../src/deutschText.ts";

test("Modellplanung reserviert Platz für Windows und Vulkan", () => {
  const gb = 1024 ** 3;
  const pc = { ram: 16 * gb, vram: 6 * gb, disk_free: 0 };
  assert.equal(localPlan(1280835840, pc).ram, 0);
  const large = localPlan(5680522464, pc);
  assert.ok(large.fits && large.ram > 0 && large.gpu < pc.vram);
  assert.equal(localPlan(4.1 * gb, pc).mode, "extra");
  assert.equal(localPlan(24 * gb, pc).fits, false);
  assert.equal(localPlan(gb, { ...pc, vram: 0 }).gpu, 0);
  assert.equal(localPlan(0, pc), null);
});

test("Stimme hält Pausen still, filtert Gleichspannung und betont Fragen", () => {
  const dc = new Float32Array(2400).fill(0.2);
  assert.ok(Math.abs(voiceTone(dc, 24000).at(-1)) < 0.0001);
  assert.ok(voiceTone(new Float32Array(500), 24000).every(x => x === 0));
  assert.ok(phraseSpeed("Kommst du?", 1) < phraseSpeed("Kommst du.", 1));
  assert.equal(phraseSpeed("Ja?", 0.7), 0.7);
  assert.match(deutscheAussprache("Avengers Doomsday"), /Duhmsdej/);
});
