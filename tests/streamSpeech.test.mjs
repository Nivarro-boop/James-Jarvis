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
