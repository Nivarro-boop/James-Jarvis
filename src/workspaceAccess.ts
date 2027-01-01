export type GoogleAccess =
  | "gmail" | "send" | "calendar" | "events" | "drive" | "files"
  | "tasks" | "add_task" | "contacts" | "chat_spaces" | "chat_messages"
  | "classroom" | "coursework";

export type GoogleStatus = {
  configured: boolean;
  connected: boolean;
  legacy: boolean;
  /** Die Anmeldung nutzt noch einen früheren Google-Zugang. */
  outdated?: boolean;
  requested: GoogleAccess[];
  grants: GoogleAccess[];
};
export type GoogleCheck = { access: GoogleAccess; ok: boolean; message: string };

export type GoogleService = {
  title: string; detail: string; read: GoogleAccess[]; write?: GoogleAccess; action?: string;
};
export const googleServices: GoogleService[] = [
  { title: "Gmail", detail: "Suche und Vorschau", read: ["gmail"], write: "send", action: "Senden" },
  { title: "Kalender & Meet", detail: "Termine und Videolinks", read: ["calendar"], write: "events", action: "Termine anlegen" },
  { title: "Drive", detail: "Docs, Sheets, Slides und Forms", read: ["drive"], write: "files", action: "Dateien erstellen" },
  { title: "Tasks", detail: "Offene Aufgaben", read: ["tasks"], write: "add_task", action: "Aufgaben anlegen" },
  { title: "Kontakte", detail: "Namen, E-Mail und Telefon", read: ["contacts"] },
  { title: "Chat", detail: "Bereiche und Nachrichten", read: ["chat_spaces", "chat_messages"] },
  { title: "Classroom", detail: "Kurse und eigene Aufgaben", read: ["classroom", "coursework"] },
];
export const defaultGoogleAccess: GoogleAccess[] = ["gmail", "calendar", "drive", "tasks", "contacts"];
export const googleReadAccess = googleServices.flatMap(service => service.read);

export function selectGoogleAccess(selection: GoogleAccess[], keys: GoogleAccess[], enabled: boolean) {
  return enabled ? [...new Set([...selection, ...keys])] : selection.filter(key => !keys.includes(key));
}

export function googleRowStatus(service: GoogleService, status: GoogleStatus, results: GoogleCheck[]) {
  if (!status.connected) return null;
  const keys = [...service.read, ...(service.write ? [service.write] : [])];
  const checks = results.filter(result => keys.includes(result.access));
  const failed = checks.find(result => !result.ok);
  if (failed) return { text: failed.message, warning: true };
  if (status.legacy && !checks.length) return null;
  const active = status.legacy ? checks.map(check => check.access) : status.grants;
  const count = keys.filter(key => active.includes(key)).length;
  if (keys.some(key => status.requested.includes(key) && !active.includes(key))) {
    return { text: count ? "Teilweise freigegeben" : "Freigabe fehlt", warning: true };
  }
  if (!count) return null;
  const read = service.read.some(key => active.includes(key));
  const write = service.write && active.includes(service.write);
  const permissions = [read && "Lesen", write && service.action].filter(Boolean).join(" + ");
  return { text: (checks.some(c => c.message === "Erreichbar") ? "Erreichbar · " : "") + permissions, warning: false };
}

export function googleClientError(file: Pick<File, "name" | "size">): string {
  if (!file.name.toLowerCase().endsWith(".json") || !file.size || file.size > 32 * 1024) {
    return "Bitte eine Desktop-Client-JSON bis 32 KB wählen.";
  }
  return "";
}
