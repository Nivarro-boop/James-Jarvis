// Reine Logik für das Gedächtnis-Fenster, damit sie ohne Oberfläche testbar bleibt.

/** Zeilen einer Gesprächszusammenfassung („- Du: … — James: …“) als Frage und Antwort. */
export function episodeLines(summary: string): { question: string; answer: string }[] {
  return summary.split("\n").map(line => line.replace(/^-\s*/, "").trim()).filter(Boolean).map(line => {
    const [question, answer = ""] = line.split(/\s+—\s+James:\s+/);
    return { question: question.replace(/^Du:\s*/, "").replace(/\s+—\s+\(keine Antwort\)$/, ""), answer };
  });
}
