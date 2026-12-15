import type { AppCommand } from "./voiceLogic";

export type ComposerCommand = {
  name: string;
  description: string;
  action: AppCommand | "help";
  desktopOnly?: boolean;
};

const COMMANDS: readonly ComposerCommand[] = [
  { name: "help", description: "Befehle anzeigen", action: "help" },
  { name: "new", description: "Neues Gespräch beginnen", action: "new_chat" },
  { name: "stop", description: "Antwort oder Sprachausgabe stoppen", action: "stop" },
  { name: "jobs", description: "Aufträge und Freigaben öffnen", action: "jobs", desktopOnly: true },
  { name: "history", description: "Gespeicherte Gespräche öffnen", action: "history" },
  { name: "status", description: "Verbrauch und Kosten öffnen", action: "usage" },
  { name: "model", description: "KI-Anbieter und Modell öffnen", action: "settings" },
  { name: "models", description: "Modelle von Hugging Face laden", action: "models" },
  { name: "memory", description: "Gedächtnis ansehen und bearbeiten", action: "memory" },
  { name: "learn", description: "Lernen: erklären lassen, Quiz, Lernkarten, Schwächen", action: "learn" },
  { name: "wallet", description: "Pass für Apple Wallet mit QR-Code erstellen", action: "wallet" },
  { name: "google", description: "Google Workspace und Verbindungen öffnen", action: "connections" },
  { name: "account", description: "Konto und Abgleich öffnen", action: "account" },
  { name: "repeat", description: "Letzte Antwort vorlesen", action: "repeat" },
];

/** Nur eine eigene Zeile ohne Argumente kann ein App-Befehl sein. */
export function commandQuery(text: string): string | null {
  if (/[\r\n]/.test(text)) return null;
  return /^[\t ]*\/([a-z]*)[\t ]*$/i.exec(text)?.[1].toLowerCase() ?? null;
}

export function findComposerCommand(text: string): ComposerCommand | undefined {
  const query = commandQuery(text);
  return COMMANDS.find(command => command.name === query);
}

export function matchingComposerCommands(query: string, desktop: boolean): ComposerCommand[] {
  return COMMANDS.filter(command => (!command.desktopOnly || desktop) && command.name.startsWith(query));
}
