import test from "node:test";
import assert from "node:assert/strict";
import { deckQuiz, parseCards, retryQuiz, shuffled, studyPrompt } from "../src/studyOptions.ts";
import { normalizeQuiz, normalizeSession, quizScore } from "../src/learnLogic.ts";

test("paste accepts table columns and preserves punctuation in the answer", () => {
  assert.deepEqual(parseCards("  la   casa ; das Haus; Gebäude \r\n\n  sí\t ja  "), {
    cards: [{ front: "la casa", back: "das Haus; Gebäude" }, { front: "sí", back: "ja" }],
    error: "",
  });
  assert.equal(parseCards("a;b\n".repeat(20)).cards.length, 20);
  assert.deepEqual(parseCards("\n  "), { cards: [], error: "" });
});

test("a broken row blocks the whole batch and identifies the line", () => {
  for (const bad of ["no delimiter", ";b", "a; ", "a\tb\tc", "a".repeat(301) + ";b", "a;" + "b".repeat(1001)]) {
    const result = parseCards("valid;answer\n\n" + bad);
    assert.deepEqual(result.cards, []);
    assert.match(result.error, /Zeile 3 /);
  }
  assert.match(parseCards("a;b\n".repeat(21)).error, /20 Karten/);
});

test("practice keeps its mode and drops incomplete cards and malformed answers", () => {
  const session = normalizeSession({ mode: "practice", cards: [{ id: 1, front: "Incomplete" }] });
  assert.equal(session.mode, "practice");
  assert.deepEqual(session.cards, []);
  for (const item of [null, 8, "", "   ", {}]) {
    assert.equal(normalizeQuiz({ questions: [{ question: "Test", options: ["a", item], answer: 0 }] }).questions.length, 0);
  }
});

test("deck quiz uses distinct answers from the same deck and skips singletons", () => {
  const cards = ["Wien", " Graz ", "graz", "Innsbruck", "Linz", "Salzburg"].map((back, i) => ({ front: String(i), back, deck: "A" }));
  cards.push({ front: "only", back: "other", deck: "B" });
  const before = structuredClone(cards);
  for (let i = 0; i < 10; i++) {
    const questions = deckQuiz(cards, 5);
    assert.equal(questions.length, 5);
    assert.equal(new Set(questions.map(q => q.question)).size, 5);
    for (const q of questions) {
      assert.equal(q.options.length, 4);
      assert.equal(q.options[q.answer], cards[Number(q.question)].back);
      assert.equal(q.options.includes("other"), false);
      assert.equal(new Set(q.options.map(o => o.trim().toLowerCase())).size, 4);
    }
  }
  assert.deepEqual(deckQuiz(cards.slice(1, 3), 5), []);
  assert.deepEqual(cards, before);
});

test("retry preserves the answer and explanation after shuffling and excludes correct answers", () => {
  const qs = [
    { question: "A", options: ["x", "y"], answer: 1 },
    { question: "B", options: ["b", "c", "d"], answer: 0, explanation: "why" },
  ];
  const again = retryQuiz(qs, [1, 2]);
  assert.equal(again.length, 1);
  assert.equal(again[0].explanation, "why");
  assert.equal(quizScore(again, [again[0].options.indexOf("b")]), 1);
  assert.deepEqual(retryQuiz(qs, [1, 0]), []);
  assert.equal(retryQuiz(qs).length, 2);
  assert.deepEqual(qs[1].options, ["b", "c", "d"]);
  assert.deepEqual(shuffled([]), []);
});

test("learning requests preserve level, count, topic and tool", () => {
  const prompt = studyPrompt("  Algebra\n I  ", "advanced", 15, true);
  assert.match(prompt, /Quiz mit 15 Fragen zu „Algebra I“/);
  assert.match(prompt, /Fortgeschritten/);
  assert.match(studyPrompt("Bio", "basics", 3, false), /explain_topic.*Einstieg/);
});
