export const permissionGroups = [
  { key: "web", label: "Web & Wetter", description: "Im Hintergrund suchen (DuckDuckGo), Wikipedia und Wetter abrufen. Webseiten lesen und Browserlinks öffnen nur nach Rückfrage." },
  { key: "pc", label: "PC", description: "Apps öffnen, Fenster steuern, Lautstärke, Helligkeit, Energie, Dateien im Benutzerordner lesen, schreiben, verschieben und in den Papierkorb legen, Bildschirm ansehen (das Foto geht an den KI-Anbieter) – jede Aktion mit Rückfrage." },
  { key: "music", label: "Musik", description: "Musiksuche und Medientasten – mit Rückfrage." },
  { key: "notes", label: "Notizen, Aufgaben & Lernkarten", description: "Lokale Einträge lesen und ändern. Gelesene Daten gehen an den KI-Anbieter – mit Rückfrage. Lernkarten abfragen und bewerten geht ohne Rückfrage." },
  { key: "business", label: "Business", description: "Bezahlte GitHub-Aufträge mit Webzugriff suchen, Angebote vergleichen und Auszahlungswege anzeigen. Einnahmen lokal erfassen und nach Rückfrage lesen." },
  { key: "memory", label: "Gedächtnis", description: "James merkt sich Fakten über dich – jedes Speichern mit Rückfrage. Die Einträge gehen mit jeder Anfrage an den KI-Anbieter." },
  { key: "google_read", label: "Gmail & Kalender lesen", description: "Gmail, Kalender, Drive und Docs, Google-Aufgaben und Kontakte lesen – jede Abfrage mit Rückfrage; die Ergebnisse gehen an den KI-Anbieter." },
  { key: "google_write", label: "E-Mails senden, Termine & Aufgaben erstellen", description: "Standardmäßig gesperrt. Auch nach Aktivierung ist für jede Aktion (Mail, Termin, Google-Aufgabe) eine eigene Freigabe nötig." },
  { key: "connectors", label: "Verbundene Apps", description: "Werkzeuge der Apps unter Verbindungen. Jeder Aufruf mit Rückfrage; die Ergebnisse gehen an den KI-Anbieter." },
  { key: "shell", label: "PowerShell-Befehle", description: "Standardmäßig gesperrt. James darf beliebige PowerShell-Befehle mit deinen Benutzerrechten ausführen, wenn kein eigenes Werkzeug passt. Jeder Befehl erscheint vorher zur Freigabe; ein falscher Befehl kann Dateien löschen. Braucht zusätzlich das Recht „PC“." },
] as const;

export type ToolPermissions = Record<typeof permissionGroups[number]["key"], boolean>;
export const defaultPermissions: ToolPermissions = { web: true, pc: true, music: true, notes: true, business: true, memory: true, google_read: true, google_write: false, connectors: true, shell: false };

export function permissionsFrom(value: Partial<ToolPermissions> | undefined): ToolPermissions {
  return Object.fromEntries(permissionGroups.map(({ key }) => [key, typeof value?.[key] === "boolean" ? value[key] : defaultPermissions[key]])) as ToolPermissions;
}

interface ChatContext {
  provider?: string;
  lmstudio_port?: number;
  models?: Record<string, string>;
  tool_permissions?: Partial<ToolPermissions>;
}

export function contextChanged(before: ChatContext, after: ChatContext): boolean {
  if (before.provider !== after.provider || (before.lmstudio_port ?? 1235) !== (after.lmstudio_port ?? 1235)) return true;
  const oldModels = before.models ?? {};
  const newModels = after.models ?? {};
  if (Object.keys(oldModels).length !== Object.keys(newModels).length
    || Object.entries(oldModels).some(([provider, model]) => newModels[provider] !== model)) return true;
  const oldPermissions = permissionsFrom(before.tool_permissions);
  const newPermissions = permissionsFrom(after.tool_permissions);
  return permissionGroups.some(({ key }) => oldPermissions[key] !== newPermissions[key]);
}
