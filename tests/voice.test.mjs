import test from "node:test";
import assert from "node:assert/strict";
import { CaptureEpoch, interpretWake } from "../src/voiceLogic.ts";

test("stale captures remain invalid after a restart", () => {
  const epoch = new CaptureEpoch();
  const first = epoch.start();
  assert.equal(epoch.isCurrent(first), true);
  epoch.cancel();
  const second = epoch.start();
  assert.equal(epoch.isCurrent(first), false);
  assert.equal(epoch.isCurrent(second), true);
  epoch.cancel();
  assert.equal(epoch.isCurrent(second), false);
});

test("wake word accepts same-utterance or timely follow-up commands", () => {
  assert.deepEqual(interpretWake("Hey Jarvis, wie spät?", 0, 100), { command: "wie spät?", armedUntil: 0 });
  const armed = interpretWake("Jarvis", 0, 100);
  assert.deepEqual(armed, { command: "", armedUntil: 12_100 });
  assert.deepEqual(interpretWake("Wetter in Wien", armed.armedUntil, 200), { command: "Wetter in Wien", armedUntil: 0 });
});

test("unrelated and late speech does not trigger a command", () => {
  assert.deepEqual(interpretWake("Wetter in Wien", 0, 100), { command: "", armedUntil: 0 });
  assert.deepEqual(interpretWake("Wetter in Wien", 12_100, 12_100), { command: "", armedUntil: 0 });
  assert.deepEqual(interpretWake("", 12_100, 200), { command: "", armedUntil: 12_100 });
  assert.deepEqual(interpretWake("jarvisartig", 0, 100), { command: "", armedUntil: 0 });
});

test("silent wake-word recordings stay local, but only with a working meter", async () => {
  const { isSilent, SILENCE_RMS } = await import("../src/voiceLogic.ts");
  assert.equal(isSilent(0.002, true), true);
  assert.equal(isSilent(SILENCE_RMS, true), false);
  assert.equal(isSilent(0.2, true), false);
  assert.equal(isSilent(0, false), false);
});

test("orb and status follow the turn first, then microphone, then voice", async () => {
  const { displayState } = await import("../src/voiceLogic.ts");
  assert.equal(displayState("idle", "idle", false), "idle");
  assert.equal(displayState("idle", "opening", false), "listening");
  assert.equal(displayState("idle", "recording", true), "hearing");
  assert.equal(displayState("idle", "transcribing", false), "transcribing");
  assert.equal(displayState("idle", "idle", true), "speaking");
  assert.equal(displayState("thinking", "recording", true), "thinking");
});
