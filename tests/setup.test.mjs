import test from "node:test";
import assert from "node:assert/strict";
import { localModelAvailable, setupProblems, verifyAndSaveKey } from "../src/setupLogic.ts";
import { speakText } from "../src/speech.ts";
import { contextChanged } from "../src/security.ts";

test("chat context survives reordered settings but follows a changed model server", () => {
  const first = { provider: "lmstudio", models: { lmstudio: "local", openai: "cloud" } };
  const reordered = { ...first, models: { openai: "cloud", lmstudio: "local" }, lmstudio_port: 1235 };
  assert.equal(contextChanged(first, reordered), false);
  assert.equal(contextChanged(first, { ...reordered, lmstudio_port: 8080 }), true);
  assert.equal(contextChanged(first, { ...reordered, models: { ...first.models, lmstudio: "other" } }), true);
  assert.equal(contextChanged(first, { ...reordered, tool_permissions: { memory: false } }), true);
});

test("local Ollama requires a model but no cloud credentials", () => {
  const draft = { provider: "ollama", models: { ollama: "qwen2.5:7b" } };
  assert.deepEqual(setupProblems(draft, {}, {}), []);
  assert.equal(setupProblems({ ...draft, models: {} }, {}, {}).length, 1);
});

test("local setup requires the selected model in a completed scan", () => {
  assert.equal(localModelAvailable("qwen"), false);
  for (const status of ["loading", "downloading", "error", "download-error"]) {
    assert.equal(localModelAvailable("qwen", { status, models: ["qwen"] }), false);
  }
  assert.equal(localModelAvailable("qwen", { status: "ready", models: ["different"] }), false);
  assert.equal(localModelAvailable("qwen", { status: "ready", models: ["qwen"] }), true);
});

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
  assert.deepEqual(setupProblems(draft, { chatgpt: true }, {}, false), []);
  assert.deepEqual(setupProblems(draft, { chatgpt: true, openai: true }, {}), []);
  assert.equal(setupProblems({ provider: "unknown" }, {}, {}).length, 1);
});

test("onboarding asks for the next useful ChatGPT action", () => {
  const draft = { provider: "chatgpt", models: { chatgpt: "" } };
  assert.deepEqual(setupProblems(draft, {}, {}), ["Bitte zuerst mit ChatGPT anmelden."]);
  assert.deepEqual(setupProblems(draft, { chatgpt: true }, {}), ["Bitte die ChatGPT-Modelle erneut laden."]);
});

test("a replacement key is checked before it can overwrite the stored key", async () => {
  const calls = [];
  const backend = {
    checkApiKey: async (provider, value) => { calls.push(["check", provider, value]); if (value === "bad") throw new Error("rejected"); },
    setSecret: async (name, value) => { calls.push(["save", name, value]); return true; },
  };
  await assert.rejects(verifyAndSaveKey(backend, "openai", "  bad  "), /rejected/);
  assert.deepEqual(calls, [["check", "openai", "bad"]]);
  calls.length = 0;
  await verifyAndSaveKey(backend, "openai", "  good  ");
  assert.deepEqual(calls, [["check", "openai", "good"], ["save", "openai_api_key", "good"]]);
  calls.length = 0;
  await assert.rejects(verifyAndSaveKey(backend, "openai", "  "), /eingeben/);
  assert.deepEqual(calls, []);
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

test("greeting follows the time of day and uses the name when there is one", async () => {
  const { greeting } = await import("../src/chatLogic.ts");
  assert.equal(greeting(7, "Fabio"), "Guten Morgen, Fabio.");
  assert.equal(greeting(14, " "), "Guten Tag.");
  assert.equal(greeting(20), "Guten Abend.");
  assert.equal(greeting(2, "Fabio"), "Hallo, Fabio.");
});

test("earlier questions come back newest first without direct repeats", async () => {
  const { sentTexts } = await import("../src/chatLogic.ts");
  const messages = [
    { id: 1, role: "user", text: "A" },
    { id: 2, role: "assistant", text: "x", turn: 1 },
    { id: 3, role: "user", text: "B" },
    { id: 4, role: "user", text: "B" },
  ];
  assert.deepEqual(sentTexts(messages), ["B", "A"]);
});

test("walking through earlier questions restores the unsent draft", async () => {
  const { movePromptHistory } = await import("../src/chatLogic.ts");
  const questions = ["Letzte Frage\nmit zweiter Zeile", "Ältere Frage"];
  const draft = "Mein ungesendeter Entwurf";
  const initial = { position: -1, draft: "" };
  assert.equal(movePromptHistory(questions, initial, draft, -1), null);
  const newest = movePromptHistory(questions, initial, draft, 1);
  assert.deepEqual(newest, { position: 0, draft, text: questions[0] });
  const oldest = movePromptHistory(questions, newest, newest.text, 1);
  assert.deepEqual(oldest, { position: 1, draft, text: questions[1] });
  assert.equal(movePromptHistory(questions, oldest, oldest.text, 1), null);
  assert.deepEqual(movePromptHistory(questions, newest, newest.text, -1), { position: -1, draft, text: draft });
});

test("demo calculator handles decimal commas and rejects division by zero", async () => {
  const { simpleCalc } = await import("../src/chatLogic.ts");
  assert.deepEqual(simpleCalc("Rechne 12 * 3,5"), { expr: "12 * 3,5", result: "42" });
  assert.equal(simpleCalc("was ist 7 x 6")?.result, "42");
  assert.equal(simpleCalc("1 / 0"), null);
  assert.equal(simpleCalc("Hallo"), null);
});

test("demo calculator follows operator precedence, brackets and German numbers", async () => {
  const { simpleCalc } = await import("../src/chatLogic.ts");
  assert.deepEqual(simpleCalc("Was ist 12,5 * 4 + 3?"), { expr: "12,5 * 4 + 3", result: "53" });
  assert.deepEqual(simpleCalc("(2 + 3) * 4"), { expr: "(2 + 3) * 4", result: "20" });
  assert.deepEqual(simpleCalc("Rechne 10 - -2"), { expr: "10 - -2", result: "12" });
  assert.equal(simpleCalc("2 ^ 10")?.result, "1024");
  assert.equal(simpleCalc("2.500 / 2")?.result, "1250");
  assert.equal(simpleCalc("1 / 3")?.result, "0,333333");
  assert.equal(simpleCalc("12 : 4")?.expr, "12 / 4");
  assert.equal(simpleCalc("Kostet es (siehe 3 + 4) viel?")?.result, "7");
  assert.equal(simpleCalc("Treffen um 9:30"), null);
  assert.equal(simpleCalc("Es hat -3 Grad"), null);
  assert.equal(simpleCalc("0 / 0"), null);
});

test("conversation text labels both sides and skips empty lines", async () => {
  const { conversationText } = await import("../src/chatLogic.ts");
  const messages = [
    { id: 1, role: "user", text: "Hallo" },
    { id: 2, role: "assistant", text: "  ", turn: 1 },
    { id: 3, role: "assistant", text: "Guten Tag", turn: 2 },
  ];
  assert.equal(conversationText(messages), "Du: Hallo\n\nJames: Guten Tag");
  assert.equal(conversationText([]), "");
});

test("automatic voice prefers a natural German voice over old system voices", async () => {
  const { pickVoice, sortVoices } = await import("../src/speech.ts");
  const voices = [
    { voiceURI: "hedda", name: "Microsoft Hedda - German (Germany)", lang: "de-DE" },
    { voiceURI: "aria", name: "Microsoft Aria Online (Natural) - English", lang: "en-US" },
    { voiceURI: "katja", name: "Microsoft Katja Online (Natural) - German (Germany)", lang: "de-DE" },
  ];
  assert.equal(pickVoice(voices, "").voiceURI, "katja");
  assert.equal(pickVoice(voices, "hedda").voiceURI, "hedda");
  assert.equal(pickVoice(voices.slice(0, 2), "gone").voiceURI, "hedda");
  assert.deepEqual(sortVoices(voices).map(v => v.voiceURI), ["katja", "aria", "hedda"]);
});

test("voice choice follows the wanted gender and falls back when none matches", async () => {
  const { pickVoice, voiceGender } = await import("../src/speech.ts");
  const voices = [
    { voiceURI: "hedda", name: "Microsoft Hedda - German (Germany)", lang: "de-DE" },
    { voiceURI: "stefan", name: "Microsoft Stefan - German (Germany)", lang: "de-DE" },
    { voiceURI: "conrad", name: "Microsoft Conrad Online (Natural) - German (Germany)", lang: "de-DE" },
    { voiceURI: "david", name: "Microsoft David - English (United States)", lang: "en-US" },
  ];
  assert.equal(voiceGender(voices[0].name), "female");
  assert.equal(voiceGender(voices[1].name), "male");
  assert.equal(voiceGender("Unbekannte Stimme"), "");
  assert.equal(pickVoice(voices, "", "male").voiceURI, "conrad");
  assert.equal(pickVoice(voices, "", "female").voiceURI, "hedda");
  assert.equal(pickVoice(voices.slice(1, 2), "", "female").voiceURI, "stefan");
  assert.equal(pickVoice(voices, "hedda", "male").voiceURI, "hedda");
});

test("spoken form writes out abbreviations, units and times", async () => {
  const { spokenForm } = await import("../src/speech.ts");
  assert.equal(spokenForm("In Wien sind es 7 °C, z. B. morgens."), "In Wien sind es 7 Grad Celsius, zum Beispiel morgens.");
  assert.equal(spokenForm("Es ist 10:05 Uhr."), "Es ist 10 Uhr 5.");
  assert.equal(spokenForm("Um 9:00 Uhr"), "Um 9 Uhr");
  assert.equal(spokenForm("Um 11:40:15 Uhr gibt es $50 oder 44 EUR."), "Um 11 Uhr 40 gibt es 50 US-Dollar oder 44 Euro.");
  assert.equal(spokenForm("Wind 12 km/h, Feuchte 72 %"), "Wind 12 Kilometer pro Stunde, Feuchte 72 Prozent");
  assert.equal(spokenForm("Bisher 1.730,50 €"), "Bisher 1730 Euro und 50 Cent");
  assert.equal(spokenForm("Bisher 12.345.678,90 €"), "Bisher 12345678 Euro und 90 Cent");
  assert.equal(spokenForm("3 km, 2,5 kg und 30 cm"), "3 Kilometer, 2,5 Kilogramm und 30 Zentimeter");
  assert.equal(spokenForm("Fertig 🎉 – super"), "Fertig, super");
});

test("a stored conversation becomes visible messages in order", async () => {
  const { messagesFrom, assistantMessage } = await import("../src/chatLogic.ts");
  const messages = messagesFrom([
    { role: "user", text: "Hallo" },
    { role: "assistant", text: "Guten Tag" },
    { role: "user", text: "Wetter?" },
    { role: "assistant", text: "Sonnig." },
  ]);
  assert.deepEqual(messages.map((m) => [m.role, m.text]), [["user", "Hallo"], ["assistant", "Guten Tag"], ["user", "Wetter?"], ["assistant", "Sonnig."]]);
  assert.equal(new Set(messages.map((m) => m.id)).size, 4);
  // Eine neue Antwort (Runde 1) überschreibt keine alte.
  const next = assistantMessage(messages, 1, () => "Neu");
  assert.equal(next.length, 5);
  assert.equal(next[3].text, "Sonnig.");
});

test("only very long links trigger a warning that names the target host", async () => {
  const { linkWarning } = await import("../src/chatLogic.ts");
  assert.equal(linkWarning("https://de.wikipedia.org/wiki/Wien"), null);
  const warning = linkWarning("https://evil.example/c?d=" + "a".repeat(300));
  assert.match(warning, /evil\.example/);
  assert.match(warning, /Trotzdem öffnen/);
});

test("canceling system speech settles queued fallback without duplicate callbacks", async () => {
  const { cancelSystemSpeech, speakText } = await import("../src/speech.ts");
  const oldSpeech = globalThis.speechSynthesis;
  const oldUtterance = globalThis.SpeechSynthesisUtterance;
  let utterance;
  let finished = 0;
  globalThis.SpeechSynthesisUtterance = class {};
  globalThis.speechSynthesis = { cancel: () => {}, getVoices: () => [], speak: value => { utterance = value; } };
  try {
    speakText("Hallo", "", false, undefined, "", () => finished++);
    cancelSystemSpeech();
    assert.equal(finished, 1);
    utterance.onend();
    assert.equal(finished, 1);
  } finally {
    globalThis.speechSynthesis = oldSpeech;
    globalThis.SpeechSynthesisUtterance = oldUtterance;
  }
});

test("paid online voices can only be saved with their key", () => {
  const draft = { provider: "chatgpt", models: { chatgpt: "model" } };
  assert.equal(setupProblems({ ...draft, tts_engine: "openai" }, { chatgpt: true }, {}).length, 1);
  assert.equal(setupProblems({ ...draft, tts_engine: "google" }, { chatgpt: true }, {}).length, 1);
  assert.deepEqual(setupProblems({ ...draft, tts_engine: "openai" }, { chatgpt: true, openai: true }, {}), []);
  assert.deepEqual(setupProblems({ ...draft, tts_engine: "google" }, { chatgpt: true }, { gemini: "key" }), []);
  assert.deepEqual(setupProblems({ ...draft, tts_engine: "james" }, { chatgpt: true }, {}), []);
});
