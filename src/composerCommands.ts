import type { AppCommand } from "./voiceLogic";

export type ComposerCommand = {
  name: string;
  description: string;
  action: AppCommand | "help" | "endurance";
  desktopOnly?: boolean;
};

const COMMANDS: readonly ComposerCommand[] = [
  { name: "help", description: "Befehle anzeigen", action: "help" },
  { name: "new", description: "Neues Gespräch beginnen", action: "new_chat" },
  { name: "stop", description: "Antwort oder Sprachausgabe stoppen", action: "stop" },
  { name: "ausdauer", description: "Längeren Auftrag mit Zeit- und Tokenbudget bearbeiten", action: "endurance" },
  { name: "mini", description: "James Mini · Fenster offline erkunden und bedienen", action: "mini", desktopOnly: true },
  { name: "qr", description: "Link als QR-Code aufs Handy holen", action: "qr" },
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
  return /^[\t ]*\/([a-zäöüß]*)[\t ]*$/i.exec(text)?.[1].toLowerCase() ?? null;
}

/** Auch fehlerhafte QR-Eingaben bleiben lokal, damit kein Ticketlink im Chat landet. */
export function qrArgument(text: string): string | null {
  const value = text.trim();
  return /^\/qr(?:\s|$)/i.test(value) ? value.slice(3).trim() : null;
}

const aliases = new Map([
  ["skydive", "mini"], ["freefall", "mini"], ["hilfe", "help"], ["neu", "new"], ["stopp", "stop"], ["verlauf", "history"],
  ["aufträge", "jobs"], ["verbrauch", "status"], ["modell", "model"], ["modelle", "models"],
  ["gedächtnis", "memory"], ["lernen", "learn"], ["konto", "account"], ["vorlesen", "repeat"],
]);

export function findComposerCommand(text: string): ComposerCommand | undefined {
  const query = commandQuery(text);
  if (query === null) return;
  return COMMANDS.find(command => command.name === (aliases.get(query) ?? query));
}

export function matchingComposerCommands(query: string, desktop: boolean): ComposerCommand[] {
  const translated = [...aliases].filter(([alias]) => alias.startsWith(query)).map(([, name]) => name);
  return COMMANDS.filter(command => (!command.desktopOnly || desktop) &&
    (command.name.startsWith(query) || translated.includes(command.name)));
}
