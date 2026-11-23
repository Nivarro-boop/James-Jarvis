// Text für den Hinweis, wenn James nach einer Selbstprüfung etwas dazugelernt hat.

/** „Neue Fähigkeit: „Wetterbericht“ · Gemerkt: Mag kurze Antworten.“ */
export function learnedText(facts: unknown, skills: unknown): string {
  const parts: string[] = [];
  if (Array.isArray(skills)) for (const s of skills) {
    if (s && typeof s.name === "string") parts.push(`${s.created ? "Neue Fähigkeit" : "Fähigkeit verbessert"}: „${s.name}“`);
  }
  if (Array.isArray(facts)) for (const f of facts) if (typeof f === "string" && f) parts.push(`Gemerkt: ${f}`);
  return parts.join(" · ");
}
