export const permissionGroups = [
  { key: "auto", label: "Selbstständig arbeiten (ohne Rückfragen)", description: "James führt Aktionen aus, ohne jedes Mal zu fragen: Webseiten lesen, Links und Flugsuchen öffnen, Fenster steuern, Notizen und Kalender lesen und Ähnliches. Löschen, Überschreiben, E-Mails senden, Termine anlegen, Herunterfahren, PowerShell und verbundene Apps brauchen weiterhin deinen Klick. Auch im James-Browser fragt James vor jedem Klick und jeder Eingabe. Bezahlen erledigt James nie." },
  { key: "quick", label: "Ungefährliches ohne Rückfrage", description: "Lautstärke, Helligkeit, Medientasten, Apps, Links und Dateien öffnen, PC sperren, Merken, Notizen, Aufgaben und Lernkarten anlegen laufen sofort. Löschen, Überschreiben, Senden, Herunterfahren und PowerShell brauchen immer einen Klick; alles andere geht auch mit einem gesprochenen „Ja“." },
  { key: "web", label: "Web & Wetter", description: "Im Hintergrund suchen (DuckDuckGo), Wikipedia und Wetter abrufen. Webseiten lesen und Browserlinks öffnen nur nach Rückfrage. Im eigenen Fenster „James-Browser“ klickt und tippt James nach Rückfrage, etwa beim Buchen. Zahlungsdaten und Passwörter gibt er nie ein, bei der Zahlung übernimmst du." },
  { key: "pc", label: "PC", description: "Apps öffnen, Fenster steuern, Lautstärke, Helligkeit, Energie, Dateien im Benutzerordner lesen, schreiben, verschieben und in den Papierkorb legen, Bildschirm ansehen (das Foto geht an den KI-Anbieter). Was nicht ungefährlich ist, mit Rückfrage." },
  { key: "music", label: "Musik", description: "Musiksuche und Medientasten." },
  { key: "notes", label: "Notizen, Aufgaben & Lernkarten", description: "Lokale Einträge lesen und ändern. Gelesene Daten gehen an den KI-Anbieter – mit Rückfrage. Lernkarten abfragen und bewerten geht ohne Rückfrage." },
  { key: "business", label: "Business", description: "Bezahlte GitHub-Aufträge mit Webzugriff suchen, Angebote vergleichen und Auszahlungswege anzeigen. Einnahmen lokal erfassen und nach Rückfrage lesen." },
  { key: "memory", label: "Gedächtnis", description: "James merkt sich Fakten über dich. Die Einträge gehen mit jeder Anfrage an den KI-Anbieter." },
  { key: "google_read", label: "Google Workspace lesen", description: "Gmail, Kalender, Drive, Docs, Aufgaben, Kontakte, Chat und Classroom. Im Selbstständig-Modus liest James ohne Rückfrage, sonst fragt er im Chat vor jeder Abfrage. Die Ergebnisse gehen an den KI-Anbieter. Die separat aktivierte Ticketzustellung prüft Gmail automatisch und lokal ohne KI." },
  { key: "google_write", label: "In Google Workspace schreiben", description: "Standardmäßig gesperrt. E-Mails senden, Kalendertermine mit oder ohne Meet, Aufgaben und neue Docs, Sheets, Slides oder Forms anlegen. Jede Aktion im Chat braucht eine eigene Freigabe. Aktivierst du zusätzlich die automatische Ticketzustellung, sendet James erkannte Tickets ohne Rückfrage an die bestätigte Adresse." },
  { key: "connectors", label: "Verbundene Apps", description: "Werkzeuge der Apps unter Verbindungen. Jeder Aufruf mit Rückfrage; die Ergebnisse gehen an den KI-Anbieter." },
  { key: "shell", label: "PowerShell-Befehle", description: "Standardmäßig gesperrt. James darf beliebige PowerShell-Befehle mit deinen Benutzerrechten ausführen, wenn kein eigenes Werkzeug passt. Jeder Befehl erscheint vorher zur Freigabe; ein falscher Befehl kann Dateien löschen. Braucht zusätzlich das Recht „PC“." },
] as const;

export type ToolPermissions = Record<typeof permissionGroups[number]["key"], boolean>;
export const defaultPermissions: ToolPermissions = { auto: true, quick: true, web: true, pc: true, music: true, notes: true, business: true, memory: true, google_read: true, google_write: false, connectors: true, shell: false };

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
  // Der Selbstständig-Modus ändert nur Rückfragen, nicht Werkzeuge oder Daten: kein neues Gespräch.
  return permissionGroups.some(({ key }) => key !== "auto" && oldPermissions[key] !== newPermissions[key]);
}
