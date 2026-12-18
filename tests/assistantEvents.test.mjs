import assert from "node:assert/strict";
import test from "node:test";
import { batchAssistantDeltas } from "../src/assistantEvents.ts";

const delta = (turn, text) => ({ type: "assistant_delta", turn, text });

test("a burst of streamed text triggers a single update", t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const updates = [];
  const events = batchAssistantDeltas(event => updates.push(event));

  for (let i = 0; i < 100; i++) events.push(delta(1, "Ä"));
  assert.deepEqual(updates, []);
  t.mock.timers.runAll();
  assert.deepEqual(updates, [delta(1, "Ä".repeat(100))]);
});

test("turn changes and final events flush pending text in order", t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const updates = [];
  const events = batchAssistantDeltas(event => updates.push(event));
  const speech = { type: "speak", turn: 2, text: "Fertig" };
  const cleared = { type: "conversation_cleared" };

  events.push(delta(1, "alt"));
  events.push(delta(2, "Fer"));
  events.push(delta(2, "tig"));
  events.push(speech);
  events.push(cleared);
  t.mock.timers.runAll();
  assert.deepEqual(updates, [delta(1, "alt"), delta(2, "Fertig"), speech, cleared]);
});

test("disposing a subscription drops any pending text", t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const updates = [];
  const events = batchAssistantDeltas(event => updates.push(event));

  events.push(delta(1, "alt"));
  events.dispose();
  t.mock.timers.runAll();
  assert.deepEqual(updates, []);
});
