import test from "node:test";
import assert from "node:assert/strict";
import {
  explainPrompt, explainReport, mistakeDeck, normalizeExplain, normalizeSession, quizMistakes, weakText,
} from "../src/learnLogic.ts";
import { isOnlineProvider, keyProvider, onlineState } from "../src/cloudProviders.ts";
import { findComposerCommand } from "../src/composerCommands.ts";
import { appCommand } from "../src/voiceLogic.ts";

const questions = [
  { question: "2 + 2?", options: ["3", "4"], answer: 1, explanation: "zwei plus zwei" },
  { question: "Hauptstadt  von\nÖsterreich?", options: ["Wien", "Graz"], answer: 0 },
  { question: "Farbe des Himmels?", options: ["blau", "grün"], answer: 0 },
];

test("quiz mistakes become flashcards with the right answer on the back", () => {
  const cards = quizMistakes(questions, [0, 1, undefined]);
  assert.deepEqual(cards, [
    { front: "2 + 2?", back: "4 – zwei plus zwei" },
    { front: "Hauptstadt von Österreich?", back: "Wien" },
  ]);
  assert.deepEqual(quizMistakes(questions, [1, 0, 0]), []);
});

test("mistake deck and weak text read naturally", () => {
  assert.equal(mistakeDeck("  Bruch   rechnen "), "Bruch rechnen");
  assert.equal(mistakeDeck("   "), "Schwächen");
  assert.equal(weakText(0), "Keine Schwächen");
  assert.equal(weakText(1), "1 Schwäche");
  assert.equal(weakText(4), "4 Schwächen");
});

test("sessions keep the weak mode and default to due", () => {
  assert.equal(normalizeSession({ mode: "weak" }).mode, "weak");
  assert.equal(normalizeSession({ mode: "other" }).mode, "due");
  assert.equal(normalizeSession(null).stats.weak, 0);
});

test("explain lessons drop broken steps and questions", () => {
  const lesson = normalizeExplain({
    topic: "Photosynthese",
    steps: [{ title: "Licht", text: "Pflanzen nutzen Licht." }, { title: "leer", text: "  " }, { text: "ohne Titel" }],
    questions: [questions[0], { question: "kaputt", options: ["a"], answer: 3 }],
  });
  assert.equal(lesson.topic, "Photosynthese");
  assert.deepEqual(lesson.steps, [{ title: "Licht", text: "Pflanzen nutzen Licht." }]);
  assert.equal(lesson.questions.length, 1);
  assert.equal(normalizeExplain({}).topic, "Thema");
});

test("explain prompt and report talk to James in plain German", () => {
  assert.match(explainPrompt("  Brüche \n kürzen "), /explain_topic\): Brüche kürzen\./);
  assert.match(explainReport("Mathe", questions, [1, 0, 0]), /Was sollte ich als Nächstes üben\?/);
  const report = explainReport("Mathe", questions, [0, 0, 1]);
  assert.match(report, /2 von 3 Fragen falsch/);
  assert.match(report, /- 2 \+ 2\? \(richtig: 4\)\n/);
});

test("learn opens from the composer and by voice", () => {
  assert.equal(findComposerCommand("/learn").action, "learn");
  assert.equal(appCommand("Lernen"), "learn");
  assert.equal(appCommand("Meine Schwächen."), "learn");
});

test("online providers and key providers are known", () => {
  assert.equal(keyProvider("openai").maker, "OpenAI");
  assert.equal(keyProvider("gemini").maker, "Google");
  assert.equal(keyProvider("ollama"), undefined);
  assert.ok(isOnlineProvider("chatgpt"));
  assert.ok(!isOnlineProvider("local"));
  assert.equal(onlineState(true, true), "In Verwendung");
  assert.equal(onlineState(true, false), "Verbunden");
  assert.equal(onlineState(false, false), "Nicht verbunden");
});
