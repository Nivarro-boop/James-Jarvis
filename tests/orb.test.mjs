import test from "node:test";
import assert from "node:assert/strict";
import { advance, createMotion, orbMode } from "../src/orb/renderer.ts";

test("the James voice and assistant states use the matching Stitch animations", () => {
  for (const state of ["live", "hearing", "listening"]) assert.equal(orbMode(state), "listening");
  for (const state of ["opening", "loading"]) assert.equal(orbMode(state), "loading");
  for (const state of ["thinking", "transcribing"]) assert.equal(orbMode(state), "thinking");
  assert.equal(orbMode("speaking"), "speaking");
  assert.equal(orbMode("ready"), "idle");
  assert.equal(orbMode("unknown"), "idle");
});

test("phase and audio stay continuous through transitions, reduced motion keeps a static color cue", () => {
  const m = createMotion("idle");
  advance(m, "listening", .05, 2, false);
  assert(m.style.primary[1] > 123 && m.style.primary[1] < 211);
  assert(m.energy > 0 && m.energy < 1);
  const energy = m.energy;
  advance(m, "speaking", .05, NaN, false);
  assert(m.energy < energy && m.energy > 0);
  const { phase, angle, orbit } = m;
  advance(m, "thinking", .1, 1, true);
  assert.deepEqual([m.phase, m.angle, m.orbit], [phase, angle, orbit]);
  assert.deepEqual(m.style.primary, [122,98,230]);
  assert.equal(m.energy, 0);
  assert.deepEqual(createMotion("idle").style.primary, [107,123,255]);
});
