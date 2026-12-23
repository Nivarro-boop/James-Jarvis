import { test } from "node:test";
import assert from "node:assert/strict";
import { commandQuery, findComposerCommand, matchingComposerCommands } from "../src/composerCommands.ts";

test("standalone slash commands map to the existing app actions", () => {
  assert.equal(findComposerCommand("  /STOP ").action, "stop");
  assert.equal(findComposerCommand("/new").action, "new_chat");
  assert.equal(findComposerCommand("/jobs").action, "jobs");
  assert.equal(findComposerCommand("/status").action, "usage");
  assert.equal(findComposerCommand("/models").action, "models");
  assert.equal(findComposerCommand("/memory").action, "memory");
  assert.equal(findComposerCommand("/account").action, "account");
  assert.equal(findComposerCommand("/google").action, "connections");
  assert.deepEqual(matchingComposerCommands("mo", false).map(command => command.name), ["model", "models"]);
});

test("paths, multiline prompts, unknown commands and arguments stay regular messages", () => {
  for (const text of ["/", "/tmp", "/usr/bin", "/new a topic", "/new\nmore", "/stop\n", "explain /status"]) {
    assert.equal(findComposerCommand(text), undefined, text);
  }
  assert.equal(commandQuery("/"), "");
  assert.equal(commandQuery("/ST"), "st");
  assert.deepEqual(matchingComposerCommands("st", true).map(command => command.name), ["stop", "status"]);
});

test("the browser menu omits desktop-only commands", () => {
  assert.deepEqual(matchingComposerCommands("job", false), []);
  assert.deepEqual(matchingComposerCommands("job", true).map(command => command.name), ["jobs"]);
});

test("deutsche Kurzbefehle und QR-Code funktionieren mit Menü und Direkteingabe", () => {
  for (const [name, action] of [["VERLAUF", "history"], ["Gedächtnis", "memory"], ["lernen", "learn"], ["qr", "qr"], ["neu", "new_chat"]]) {
    assert.equal(findComposerCommand("/" + name)?.action, action);
  }
  assert.deepEqual(matchingComposerCommands("ged", true).map(c => c.action), ["memory"]);
  assert.deepEqual(matchingComposerCommands("auft", false), []);
});
