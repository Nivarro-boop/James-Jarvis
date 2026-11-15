import test from "node:test";
import assert from "node:assert/strict";
import { setupProblems } from "../src/setupLogic.ts";
import { speakText } from "../src/speech.ts";

test("demo works without credentials, but cloud microphone needs its own key", () => {
  assert.deepEqual(setupProblems({ provider: "mock" }, {}, {}), []);
  assert.equal(setupProblems({ provider: "mock", mic_enabled: true }, {}, {}).length, 1);
});

test("pending keys count, whitespace keys and missing models do not", () => {
  const draft = { provider: "anthropic", models: { anthropic: "model" }, mic_enabled: true };
  assert.deepEqual(setupProblems(draft, {}, { anthropic: "key", openai: "voice-key" }), []);
  assert.equal(setupProblems(draft, {}, { anthropic: "  " }).length, 2);
  assert.equal(setupProblems({ provider: "openai", models: { openai: " " } }, { openai: true }, {}).length, 1);
});

test("ChatGPT login alone does not authorize microphone transcription", () => {
  const draft = { provider: "chatgpt", models: { chatgpt: "model" }, mic_enabled: true };
  assert.equal(setupProblems(draft, { chatgpt: true }, {}).length, 1);
  assert.deepEqual(setupProblems(draft, { chatgpt: true, openai: true }, {}), []);
  assert.equal(setupProblems({ provider: "unknown" }, {}, {}).length, 1);
});

test("speech uses selected voice and falls back to German when it disappears", () => {
  const oldSpeech = globalThis.speechSynthesis;
  const oldUtterance = globalThis.SpeechSynthesisUtterance;
  const voices = [{ voiceURI: "en", lang: "en-US" }, { voiceURI: "de", lang: "de-AT" }];
  let spoken;
  let cancels = 0;
  globalThis.SpeechSynthesisUtterance = class { constructor(text) { this.text = text; } };
  globalThis.speechSynthesis = { cancel: () => cancels++, getVoices: () => voices, speak: u => { spoken = u; } };
  try {
    speakText("Hello", "en");
    assert.equal(spoken.voice, voices[0]);
    assert.equal(spoken.lang, "en-US");
    speakText("Hallo", "removed");
    assert.equal(spoken.voice, voices[1]);
    assert.equal(spoken.text, "Hallo");
    assert.equal(cancels, 2);
  } finally {
    globalThis.speechSynthesis = oldSpeech;
    globalThis.SpeechSynthesisUtterance = oldUtterance;
  }
});

test("speech drops Markdown marks, link targets and bare addresses", async () => {
  const { speechText } = await import("../src/speech.ts");
  assert.equal(speechText("In Wien sind es **7 Grad**, teils _bewölkt_."), "In Wien sind es 7 Grad, teils bewölkt.");
  assert.equal(speechText("Mehr dazu: [Wien](https://de.wikipedia.org/wiki/Wien)."), "Mehr dazu: Wien.");
  assert.equal(speechText("- Milch\n- Brot"), "Milch\nBrot");
  assert.equal(speechText("Die Datei heißt jarvis_core.rs"), "Die Datei heißt jarvis_core.rs");
  assert.equal(speechText("https://example.com/a"), "");
});

test("nothing is spoken for a text that only consists of marks", async () => {
  const { speakText } = await import("../src/speech.ts");
  const oldSpeech = globalThis.speechSynthesis;
  const oldUtterance = globalThis.SpeechSynthesisUtterance;
  let spoken = 0;
  let ended = 0;
  globalThis.SpeechSynthesisUtterance = class { constructor(text) { this.text = text; } };
  globalThis.speechSynthesis = { cancel: () => {}, getVoices: () => [], speak: u => { spoken++; u.onend(); } };
  try {
    speakText("**", "", false, () => ended++);
    assert.equal(spoken, 0);
    speakText("Hallo", "", false, () => ended++);
    assert.equal(spoken, 1);
    assert.equal(ended, 1);
  } finally {
    globalThis.speechSynthesis = oldSpeech;
    globalThis.SpeechSynthesisUtterance = oldUtterance;
  }
});

test("a streamed answer grows in one line and a new turn starts a new line", async () => {
  const { assistantMessage, appendMessage, MAX_MESSAGES } = await import("../src/chatLogic.ts");
  let messages = [{ id: 900, role: "user", text: "Hallo" }];
  messages = assistantMessage(messages, 1, (old) => old + "Gu");
  messages = assistantMessage(messages, 1, (old) => old + "ten Tag");
  assert.equal(messages.length, 2);
  assert.equal(messages[1].text, "Guten Tag");
  messages = assistantMessage(messages, 1, () => "Guten Tag.");
  assert.equal(messages[1].text, "Guten Tag.");
  messages = assistantMessage(messages, 2, () => "Neu");
  assert.equal(messages.length, 3);
  assert.notEqual(messages[2].id, messages[1].id);
  for (let i = 0; i < MAX_MESSAGES + 5; i++) messages = appendMessage(messages, { role: "user", text: String(i) });
  assert.equal(messages.length, MAX_MESSAGES);
});
