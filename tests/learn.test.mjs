import test from "node:test";
import assert from "node:assert/strict";
import {
  accuracy, clockText, duePhrase, normalizeQuiz, normalizeSession, quizReport, quizScore, quizVerdict, requeue, schedule,
  streakText, timerPhase, timerPlan,
} from "../src/learnLogic.ts";

test("schedule matches the native plan", () => {
  // Same sequence as the card tests in src-tauri/src/db/cards.rs.
  let card = { ease: 2.5, interval: 0, reps: 0, lapses: 0, due: 100 };
  card = schedule(card, "good", 100);
  assert.deepEqual([card.interval, card.due], [1, 101]);
  card = schedule(card, "good", 101);
  assert.equal(card.interval, 3);
  card = schedule(card, "good", 104);
  assert.equal(card.interval, 8);
  card = schedule(card, "again", 112);
  assert.deepEqual([card.interval, card.reps, card.lapses, card.due], [0, 0, 1, 112]);
  assert.ok(Math.abs(card.ease - 2.3) < 1e-9);
  assert.equal(schedule({ ease: 2.5, interval: 0, reps: 0, lapses: 0, due: 0 }, "easy", 0).interval, 4);
  const easy = schedule({ ease: 2.5, interval: 0, reps: 0, lapses: 0, due: 0 }, "easy", 0);
  assert.equal(schedule(easy, "good", easy.due).interval, 11);
  const hard = schedule({ ease: 1.35, interval: 10, reps: 3, lapses: 0, due: 0 }, "hard", 0);
  assert.deepEqual([hard.interval, hard.ease], [12, 1.3]);
  assert.equal(schedule({ ease: 3, interval: 3000, reps: 9, lapses: 0, due: 0 }, "easy", 0).interval, 3650);
});

test("review queue and phrases", () => {
  assert.deepEqual(requeue([1, 2, 3], "again"), [2, 3, 1]);
  assert.deepEqual(requeue([1, 2, 3], "good"), [2, 3]);
  assert.deepEqual(requeue([], "good"), []);
  assert.equal(duePhrase(0), "heute");
  assert.equal(duePhrase(1), "morgen");
  assert.equal(duePhrase(6), "in 6 Tagen");
  assert.equal(streakText(0), "Noch keine Lernserie");
  assert.equal(streakText(1), "1 Tag in Folge");
  assert.equal(streakText(12), "12 Tage in Folge");
});

test("sessions tolerate missing or broken panel data", () => {
  const session = normalizeSession({ cards: [{ id: 1, front: "a", back: "b" }, { id: "x" }, null], stats: { due: 1 } });
  assert.equal(session.cards.length, 1);
  assert.equal(session.stats.due, 1);
  assert.deepEqual(session.stats.decks, []);
  assert.equal(normalizeSession(undefined).deck, "");
  assert.equal(accuracy({ ...session.stats, reviewed_today: 4, correct_today: 3 }), 75);
  assert.equal(accuracy(session.stats), null);
});

test("quiz scoring and the report to James", () => {
  const { topic, questions } = normalizeQuiz({
    topic: "Hauptstädte",
    questions: [
      { question: "Österreich?", options: ["Graz", "Wien"], answer: 1 },
      { question: "Frankreich?", options: ["Paris", "Lyon"], answer: 0 },
      { question: "kaputt", options: ["nur eine"], answer: 0 },
      { question: "außerhalb", options: ["a", "b"], answer: 2 },
    ],
  });
  assert.equal(questions.length, 2);
  assert.equal(quizScore(questions, [1, 1]), 1);
  assert.equal(quizVerdict(2, 2), "Perfekt – alles richtig!");
  assert.equal(quizVerdict(1, 2), "Solide Basis – ein paar Lücken.");
  assert.equal(quizVerdict(0, 3), "Das Thema braucht noch Übung.");
  const report = quizReport(topic, questions, [1, 1]);
  assert.match(report, /^Quiz „Hauptstädte“: 1 von 2 richtig\./);
  assert.match(report, /Frankreich\? \(meine Antwort: Lyon, richtig: Paris\)/);
  assert.doesNotMatch(report, /Österreich/);
  assert.match(quizReport(topic, questions, [1, 0]), /2 von 2 richtig\. Was ist der nächste Schritt\?/);
  assert.match(quizReport(topic, questions, [undefined, 0]), /meine Antwort: keine/);
});

test("timer phases alternate focus and break without a final break", () => {
  const plan = timerPlan({ minutes: 25, break_minutes: 5, rounds: 2 });
  assert.deepEqual(timerPhase(plan, 0), { kind: "focus", round: 1, remaining: 1500, length: 1500 });
  assert.deepEqual(timerPhase(plan, 1500), { kind: "break", round: 1, remaining: 300, length: 300 });
  assert.equal(timerPhase(plan, 1800).kind, "focus");
  assert.equal(timerPhase(plan, 1800).round, 2);
  assert.equal(timerPhase(plan, 3300).kind, "done");
  assert.deepEqual(timerPlan({ minutes: 999, rounds: "x" }), { minutes: 180, breakMinutes: 5, rounds: 1 });
  assert.equal(timerPhase(timerPlan({ minutes: 1, break_minutes: 0, rounds: 2 }), 60).kind, "focus");
  assert.equal(clockText(1500), "25:00");
  assert.equal(clockText(59.2), "1:00");
  assert.equal(clockText(3725), "1:02:05");
});

test("learned notice names new skills, improvements and facts", async () => {
  const { learnedText } = await import("../src/learnedText.ts");
  assert.equal(learnedText(["Mag kurze Antworten."], [{ name: "Wetter", created: true }, { name: "Plan", created: false }]),
    "Neue Fähigkeit: „Wetter“ · Fähigkeit verbessert: „Plan“ · Gemerkt: Mag kurze Antworten.");
  assert.equal(learnedText(null, [{ bad: 1 }, null]), "");
});
