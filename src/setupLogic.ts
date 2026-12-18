export type SetupDraft = {
  provider?: string;
  models?: Record<string, string>;
  mic_enabled?: boolean;
  transcription_model?: string;
  tts_engine?: string;
};

type KeyBackend = {
  checkApiKey(provider: string, value: string): Promise<void>;
  setSecret(key: string, value: string): Promise<boolean>;
};

/** A saved model name can outlive the model installed on the computer. */
export function localModelAvailable(model: string | undefined, scan?: { status: string; models: string[] }): boolean {
  return !!model && scan?.status === "ready" && scan.models.includes(model);
}

/** Never replace a working stored key with one the provider rejected. */
export async function verifyAndSaveKey(backend: KeyBackend, provider: string, input: string): Promise<void> {
  const value = input.trim();
  if (!value) throw new Error("Bitte zuerst einen API-Schlüssel eingeben.");
  await backend.checkApiKey(provider, value);
  await backend.setSecret(`${provider}_api_key`, value);
}

export function setupProblems(draft: SetupDraft, connected: Record<string, boolean>, keys: Record<string, string>, includeVoice = true): string[] {
  const problems: string[] = [];
  const provider = draft.provider ?? "";
  const hasKey = (name: string) => !!connected[name] || !!keys[name]?.trim();
  if (!["mock", "local", "ollama", "lmstudio", "chatgpt", "openai", "anthropic", "gemini"].includes(provider)) problems.push("Bitte einen KI-Anbieter auswählen.");
  else if (provider !== "mock") {
    if (provider !== "local" && provider !== "ollama" && provider !== "lmstudio" && !hasKey(provider)) problems.push(provider === "chatgpt" ? "Bitte zuerst mit ChatGPT anmelden." : "Bitte den API-Schlüssel für den gewählten Anbieter hinterlegen.");
    else if (!draft.models?.[provider]?.trim()) problems.push(provider === "chatgpt" ? "Bitte die ChatGPT-Modelle erneut laden." : "Bitte ein Modell für den gewählten Anbieter auswählen.");
  }
  if (includeVoice && draft.mic_enabled && draft.transcription_model !== "local" && !hasKey("openai")) problems.push("Für die Spracherkennung fehlt ein OpenAI API-Schlüssel.");
  // Eine kostenpflichtige Online-Stimme nur mit Schlüssel speichern. Sonst wartet sie still und
  // springt an, sobald später aus anderem Grund ein Schlüssel hinterlegt wird.
  if (includeVoice && draft.tts_engine === "openai" && !hasKey("openai")) problems.push("Für die OpenAI-Stimme fehlt ein OpenAI API-Schlüssel. Wähle sonst eine Stimme auf diesem PC.");
  if (includeVoice && draft.tts_engine === "google" && !hasKey("gemini")) problems.push("Für die Google-Stimme fehlt ein Gemini API-Schlüssel. Wähle sonst eine Stimme auf diesem PC.");
  return problems;
}
