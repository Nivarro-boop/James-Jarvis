export const permissionGroups = [
  { key: "web", label: "Web & Wetter", description: "Im Hintergrund suchen (DuckDuckGo), Wikipedia und Wetter abrufen. Webseiten lesen und Browserlinks öffnen nur nach Rückfrage." },
  { key: "pc", label: "PC", description: "Systemstatus lesen und erlaubte Windows-Apps öffnen – mit Rückfrage." },
  { key: "music", label: "Musik", description: "Musiksuche und Medientasten – mit Rückfrage." },
  { key: "notes", label: "Notizen & Aufgaben", description: "Lokale Einträge lesen und ändern. Gelesene Daten gehen an den KI-Anbieter – mit Rückfrage." },
  { key: "business", label: "Business", description: "Einnahmen lokal erfassen und lesen. Gelesene Daten gehen an den KI-Anbieter – mit Rückfrage." },
  { key: "memory", label: "Gedächtnis", description: "Jarvis merkt sich Fakten über dich – jedes Speichern mit Rückfrage. Die Einträge gehen mit jeder Anfrage an den KI-Anbieter." },
  { key: "google_read", label: "Gmail & Kalender lesen", description: "Gmail, Kalender, Drive und Docs, Google-Aufgaben und Kontakte lesen – jede Abfrage mit Rückfrage; die Ergebnisse gehen an den KI-Anbieter." },
  { key: "google_write", label: "E-Mails senden, Termine & Aufgaben erstellen", description: "Standardmäßig gesperrt. Auch nach Aktivierung ist für jede Aktion (Mail, Termin, Google-Aufgabe) eine eigene Freigabe nötig." },
] as const;

export type ToolPermissions = Record<typeof permissionGroups[number]["key"], boolean>;
export const defaultPermissions: ToolPermissions = { web: true, pc: true, music: true, notes: true, business: true, memory: true, google_read: true, google_write: false };

export function permissionsFrom(value: Partial<ToolPermissions> | undefined): ToolPermissions {
  return Object.fromEntries(permissionGroups.map(({ key }) => [key, typeof value?.[key] === "boolean" ? value[key] : defaultPermissions[key]])) as ToolPermissions;
}

export function contextChanged(before: any, after: any): boolean {
  return before.provider !== after.provider || JSON.stringify(before.models) !== JSON.stringify(after.models)
    || permissionGroups.some(({ key }) => permissionsFrom(before.tool_permissions)[key] !== permissionsFrom(after.tool_permissions)[key]);
}
