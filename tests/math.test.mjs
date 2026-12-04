import test from "node:test";
import assert from "node:assert/strict";
import { plainMath, speechText } from "../src/speech.ts";

test("LaTeX formulas become readable text", () => {
  const qwen = "$$ \\text{Geschwindigkeit} = \\frac{\\text{Strecke}}{\\text{Zeit}} = \\frac{120\\,\\text{km}}{1,5\\,\\text{h}} = 80\\,\\text{km/h} $$";
  assert.equal(plainMath(qwen), "Geschwindigkeit = Strecke / Zeit = 120 km / 1,5 h = 80 km/h");
  assert.equal(plainMath("Fläche: \\(r^{2} \\cdot \\pi\\)"), "Fläche: r^2 · π");
  assert.equal(plainMath("\\[ \\sqrt{16} \\approx 4 \\]"), "√(16) ≈ 4");
  assert.equal(plainMath("Es sind $x^{2}$ Teile"), "Es sind x^2 Teile");
});

test("money, code and plain text stay untouched", () => {
  assert.equal(plainMath("Das kostet 5 $ und 10 $."), "Das kostet 5 $ und 10 $.");
  assert.equal(plainMath("Kurs: 1 $ = 0,92 € und 100 $ = 92 €"), "Kurs: 1 $ = 0,92 € und 100 $ = 92 €");
  assert.equal(plainMath("Preis: $5 = 4,60 € und $10 = 9,20 €"), "Preis: $5 = 4,60 € und $10 = 9,20 €");
  assert.equal(plainMath("Temperatur $20^{\\circ}C$"), "Temperatur 20°C");
  const code = "```latex\n$$ \\frac{a}{b} $$\n```";
  assert.equal(plainMath(code), code);
  assert.equal(plainMath("`\\frac{a}{b}`"), "`\\frac{a}{b}`");
  assert.equal(plainMath("Hallo"), "Hallo");
});

test("spoken answers never read LaTeX commands", () => {
  const spoken = speechText("Rechnung: $$\\frac{120}{1,5} = 80$$ km/h");
  assert.ok(!spoken.includes("\\") && !spoken.includes("$"), spoken);
});
