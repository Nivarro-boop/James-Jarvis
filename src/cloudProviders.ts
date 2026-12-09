// Online-Modelle: ChatGPT-Konto und API-Schlüssel. Gemeinsam für Einstellungen und das Modelle-Fenster.

/** Anbieter mit API-Schlüssel, die das Modelle-Fenster anbietet. */
export type KeyProvider = "openai" | "gemini";

export interface KeyProviderInfo {
  id: KeyProvider;
  name: string;
  maker: string;
  /** Standardmodell, wenn noch keines gewählt ist. */
  model: string;
  keyPage: string;
  placeholder: string;
  about: string;
}

export const KEY_PROVIDERS: readonly KeyProviderInfo[] = [
  {
    id: "openai", name: "OpenAI API", maker: "OpenAI", model: "gpt-6-luna",
    keyPage: "https://platform.openai.com/api-keys", placeholder: "sk-…",
    about: "GPT-Modelle mit eigenem API-Schlüssel. Abgerechnet wird nach Verbrauch bei OpenAI.",
  },
  {
    id: "gemini", name: "Google Gemini API", maker: "Google", model: "gemini-2.5-flash",
    keyPage: "https://aistudio.google.com/app/apikey", placeholder: "AIza…",
    about: "Gemini-Modelle mit einem Schlüssel aus Google AI Studio. Es gibt ein kostenloses Kontingent.",
  },
];

export function keyProvider(id: string): KeyProviderInfo | undefined {
  return KEY_PROVIDERS.find(p => p.id === id);
}

/** Läuft das gewählte Modell online (Konto oder API-Schlüssel)? */
export function isOnlineProvider(provider: string): boolean {
  return provider === "chatgpt" || provider === "openai" || provider === "gemini" || provider === "anthropic";
}

/** Text für den Zustand einer Online-Verbindung. */
export function onlineState(connected: boolean, active: boolean): string {
  if (active) return "In Verwendung";
  return connected ? "Verbunden" : "Nicht verbunden";
}
