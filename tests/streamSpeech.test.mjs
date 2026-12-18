import test from "node:test";
import assert from "node:assert/strict";
import { AnswerNarration, speechPassages } from "../src/speech.ts";

test("streaming and replay omit code inside mixed and longer Markdown fences", () => {
  const answer = [
    "Ich zeige dir jetzt ein Beispiel.",
    "````markdown",
    "```js",
    "Dieser Code darf niemals gesprochen werden.",
    "```",
    "~~~",
    "`````",
    "Das kostet z. B. 19,05 €.",
    "~~~js",
    "Dieser Codeblock bleibt offen.",
  ].join("\n");
  const expected = "Ich zeige dir jetzt ein Beispiel. Das kostet zum Beispiel 19 Euro und 5 Cent.";
  assert.equal(speechPassages(answer).join(" "), expected);
  const narration = new AnswerNarration();
  const heard = [];
  for (let end = 1; end <= answer.length; end++) {
    heard.push(...speechPassages(narration.grow(answer.slice(0, end))));
  }
  heard.push(...speechPassages(narration.finish(answer)));
  assert.equal(heard.join(" "), expected);
});

test("final announcement adds only the unheard suffix, including an unsent final delta", () => {
  const first = "Dieser erste Satz ist jetzt vollständig.";
  const second = "Der zweite Satz kommt zum Schluss.";
  const narration = new AnswerNarration();
  assert.equal(narration.grow(first + " Der zweite"), first);
  assert.equal(narration.finish(first + " " + second).trim(), second);
  assert.equal(narration.finish(first + " " + second), "");
  const padded = new AnswerNarration();
  assert.equal(padded.grow("  " + first + " " + second + " ").trim(), first + " " + second);
  assert.equal(padded.finish(first + " " + second), "");
});

test("a final tool answer can follow an unsaid preamble or have its own error announcement", () => {
  const narration = new AnswerNarration();
  const final = "Das Wetter ist sonnig.";
  assert.equal(narration.grow("Ich schaue nach. " + final), "");
  assert.equal(narration.finish(final), final);
  const failed = new AnswerNarration();
  failed.grow("Ich schaue nach.");
  assert.equal(failed.finish("Die Abfrage ist fehlgeschlagen."), "Die Abfrage ist fehlgeschlagen.");
});

test("stopping before or during speech keeps later deltas and the final announcement silent", () => {
  const first = "Dieser erste Satz ist jetzt vollständig.";
  for (const alreadyStarted of [false, true]) {
    const narration = new AnswerNarration();
    if (alreadyStarted) assert.equal(narration.grow(first + " Danach"), first);
    narration.stop();
    assert.equal(narration.grow(first + " Danach folgt noch ein ganzer Satz. "), "");
    assert.equal(narration.finish("Eine eigene Abschlussmeldung."), "");
  }
  assert.equal(new AnswerNarration().finish("Die nächste Antwort."), "Die nächste Antwort.");
});

test("long answers are only read in part and point to the window", async () => {
  const { AnswerNarration, MORE_ON_SCREEN } = await import("../src/speech.ts");
  const sentence = "Das ist ein ganz normaler Satz mit etwa sechzig Zeichen Länge. ";
  const long = sentence.repeat(12);
  // Streamed: passages stop after the budget, the end only adds the hint.
  const streamed = new AnswerNarration(200);
  let spoken = "";
  for (let i = 1; i <= 12; i++) spoken += streamed.grow(sentence.repeat(i));
  assert.ok(spoken.length >= 200 && spoken.length < 330, String(spoken.length));
  assert.equal(streamed.finish(long), MORE_ON_SCREEN);
  // Not streamed: whole sentences up to the budget, then the hint.
  const whole = new AnswerNarration(200).finish(long);
  assert.ok(whole.endsWith(MORE_ON_SCREEN));
  assert.ok(whole.length < 260 && whole.startsWith("Das ist"), whole);
  // A short answer is read completely and without a hint.
  assert.equal(new AnswerNarration(200).finish("Erledigt, Lautstärke auf 50."), "Erledigt, Lautstärke auf 50.");
});

test("a long first sentence starts speaking at its first clause", () => {
  const narration = new AnswerNarration();
  const start = "Morgen wird es in Graz zuerst sonnig und mild, ";
  assert.equal(narration.grow(start + "am Nachmittag zieh"), start.trimEnd());
  assert.equal(narration.grow(start + "am Nachmittag ziehen Wolken auf. Dann").trim(), "am Nachmittag ziehen Wolken auf.");
  // Kurze Anfänge („Ja, “) warten weiter auf mehr Text.
  assert.equal(new AnswerNarration().grow("Ja, das mache ich gerne für dich"), "");
});
