import { test } from "node:test";
import assert from "node:assert/strict";
import { miniArgument, marker, pinFromClick, mergePreview, actionLabel } from "../src/miniLogic.ts";
import { appCommand } from "../src/voiceLogic.ts";
import { matchingComposerCommands } from "../src/composerCommands.ts";

test("Mini commands stay local and require an explicit prefix", () => {
  for (const name of ["mini", "freefall", "skydive", "Skydive Mini", "skydive-mini"]) {
    assert.equal(miniArgument("/" + name + " Meine Aufgabe\nZweiter Schritt"), "Meine Aufgabe\nZweiter Schritt");
    assert.equal(miniArgument("/" + name), "");
  }
  for (const other of ["/minimal", "/mini/folder", "/skydive2", "Teste /mini", "/freefall.exe"]) assert.equal(miniArgument(other), null);
  assert.equal(appCommand("Öffne James Mini"), "mini");
  assert.equal(appCommand("Öffne Freefall"), "mini");
  for (const alias of ["sky", "freefall"]) {
    assert.equal(matchingComposerCommands(alias, true)[0].action, "mini");
    assert.deepEqual(matchingComposerCommands(alias, false), []);
  }
});

test("Mini maps pins through scaled previews to pixel centres", () => {
  const frame = { width: 100, height: 50 };
  const rect = { width: 55.25, height: 27.625, left: 21, top: 10 };
  for (let x = 0; x < frame.width; x++) {
    const point = { x, y: x % 50 };
    const position = marker({ frame }, point);
    assert.deepEqual(pinFromClick(frame, rect, rect.left + rect.width * parseFloat(position.left) / 100,
      rect.top + rect.height * parseFloat(position.top) / 100), point);
  }
  assert.equal(pinFromClick(frame, rect, 20, 10), null);
  assert.equal(pinFromClick(frame, rect, 21, 37.625), null);
  assert.equal(pinFromClick(frame, { ...rect, width: 0 }, 26, 15), null);
  assert.deepEqual(marker({ frame, action: { x: 12, y: 12 } }), { left: "12.5%", top: "25%" });
  assert.equal(marker({ frame, action: { x: 100, y: 1 } }), null);
  assert.equal(marker({ frame, action: { type: "type", text: "x" } }), null);
  assert.equal(actionLabel({ type: "scroll", scroll_y: -2 }), "2× nach oben scrollen");
  assert.equal(actionLabel({ type: "scroll", scroll_y: 1 }), "1× nach unten scrollen");
});

test("Live updates retain only pixels from the same window and always rotate approval tickets", () => {
  const old = { frame: { width: 40, height: 30, target: { id: "one" }, image: "pixels" }, ticket: "one" };
  const next = { frame: { ...old.frame, image: "" }, ticket: "two", changed: false };
  const merged = mergePreview(old, next, "one");
  assert.equal(merged.frame.image, "pixels");
  assert.equal(merged.ticket, "two");
  assert.equal(next.frame.image, "");
  assert.equal(mergePreview(old, { ...next, ticket: null }, "one").ticket, null);
  assert.throws(() => mergePreview(null, next, "one"));
  assert.throws(() => mergePreview(old, next, "other"));
  assert.throws(() => mergePreview(old, { ...next, changed: true }, "one"));
  assert.throws(() => mergePreview(old, { ...next, frame: { ...next.frame, width: 39 } }, "one"));
  assert.throws(() => mergePreview(old, { ...next, frame: { ...next.frame, target: { id: "two" } } }, "two"));
});

test("A label stays readable inside its guide outline, clicks and manual pins keep the exact point", () => {
  const spot = { x: 49, y: 29, width: 40, height: 12, source: "control" };
  const view = { phase: "guide", action: { type: "move", x: 49, y: 29 }, frame: { width: 100, height: 60 }, spots: [spot] };
  const point = { left: "49.5%", top: (100 * 29.5 / 60) + "%" };
  assert.deepEqual(marker(view), { ...point, width: "40%", height: "20%" });
  assert.deepEqual(marker(view, spot), point);
  assert.deepEqual(marker({ ...view, phase: "approval" }), point);
  assert.deepEqual(marker({ ...view, spots: [{ ...spot, source: "pin" }] }), point);
  assert.deepEqual(marker({ ...view, spots: [{ ...spot, width: 101 }] }), point);
  assert.deepEqual(marker({ ...view, spots: [{ ...spot, y: 34 }] }), point);
});
