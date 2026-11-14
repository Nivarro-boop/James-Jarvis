export type SetupDraft = {
  provider?: string;
  models?: Record<string, string>;
  mic_enabled?: boolean;
};

export function setupProblems(draft: SetupDraft, connected: Record<string, boolean>, keys: Record<string, string>): string[] {
  const problems: string[] = [];
  const provider = draft.provider ?? "";
  const hasKey = (name: string) => !!connected[name] || !!keys[name]?.trim();
  if (!["mock", "chatgpt", "openai", "anthropic", "gemini"].includes(provider)) problems.push("Bitte einen KI-Anbieter auswählen.");
  else if (provider !== "mock") {
    if (!hasKey(provider)) problems.push(provider === "chatgpt" ? "Bitte mit ChatGPT anmelden." : "Bitte den API-Schlüssel für den gewählten Anbieter hinterlegen.");
    if (!draft.models?.[provider]?.trim()) problems.push("Bitte ein Modell für den gewählten Anbieter auswählen.");
  }
  if (draft.mic_enabled && !hasKey("openai")) problems.push("Für die Spracherkennung fehlt ein OpenAI API-Schlüssel.");
  return problems;
}
