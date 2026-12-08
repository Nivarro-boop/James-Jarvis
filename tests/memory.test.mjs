import { test } from "node:test";
import assert from "node:assert/strict";
import { episodeLines } from "../src/memoryLogic.ts";

test("episode summaries split into question and answer", () => {
  const lines = episodeLines("- Du: Was koche ich heute? — James: Gemüsecurry.\n- Du: Abgebrochen — (keine Antwort)\n\n");
  assert.deepEqual(lines, [
    { question: "Was koche ich heute?", answer: "Gemüsecurry." },
    { question: "Abgebrochen", answer: "" },
  ]);
  assert.deepEqual(episodeLines(""), []);
});
