import test from "node:test";
import assert from "node:assert/strict";
import { validEvent } from "../src/telemetryEvents.ts";

test("only fixed areas with simple names may be counted", () => {
  assert.ok(validEvent("open:models"));
  assert.ok(validEvent("learn:explain_done"));
  assert.ok(!validEvent("chat:hallo"));
  assert.ok(!validEvent("open:Models"));
  assert.ok(!validEvent("open:mein name"));
  assert.ok(!validEvent("open:" + "x".repeat(41)));
  assert.ok(!validEvent("open:"));
});
