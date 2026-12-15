export type WalletDraft = {
  kind: "info" | "event";
  title: string;
  detail: string;
  start: string;
  location: string;
  note: string;
};
export type WalletIssuer = { id: string; pass_type: string; team: string; organization: string };
export type WalletOptions = { issuers: WalletIssuer[]; networks: { name: string; ip: string }[] };
export type WalletShare = { id: string; url: string; expires_in: number };
export type WalletPhase = "preparing" | "active" | "downloaded" | "expired" | "cancelled" | "failed";
export type CalendarEntry = {
  title?: string; location?: string; start?: {dateTime?: string; date?: string}; meet?: string;
};

const two = (n: number) => String(n).padStart(2, "0");
const stringField = (s: unknown) => typeof s === "string" ? s : "";

/** datetime-local uses the PC's civil time. Preserve the instant from a calendar offset. */
export function localStart(iso: string): string {
  const d = new Date(iso);
  if (!Number.isFinite(d.getTime())) return "";
  return [d.getFullYear(), two(d.getMonth() + 1), two(d.getDate())].join("-") + "T" + two(d.getHours()) + ":" + two(d.getMinutes());
}

export function walletForm(input: Partial<WalletDraft> | undefined): WalletDraft {
  return {
    kind: input?.kind === "event" ? "event" : "info",
    title: stringField(input?.title),
    detail: stringField(input?.detail),
    start: localStart(stringField(input?.start)),
    location: stringField(input?.location),
    note: stringField(input?.note),
  };
}

export function calendarDraft(event: CalendarEntry): Partial<WalletDraft> {
  const start = stringField(event.start?.dateTime);
  const day = stringField(event.start?.date);
  const title = stringField(event.title).trim() || "Termin";
  const location = stringField(event.location);
  // An all-day date has no time or offset. Never invent a start at midnight.
  if (!start && /^\d{4}-\d\d-\d\d$/.test(day)) {
    return { kind: "info", title, detail: "Ganztägig · " + day.split("-").reverse().join("."), note: location };
  }
  return { kind: "event", title, location, start };
}

export function signingDraft(form: WalletDraft, originalStart?: string): WalletDraft {
  const event = form.kind === "event";
  const fields: WalletDraft = {
    kind: event ? "event" : "info",
    title: form.title.trim(),
    detail: form.detail.trim(),
    location: event ? form.location.trim() : "",
    start: "",
    note: form.note.trim(),
  };
  if (!fields.title || fields.title.length > 60) throw new Error("Bitte gib einen Titel mit bis zu 60 Zeichen ein.");
  if (fields.detail.length > 100 || fields.location.length > 100 || fields.note.length > 600) {
    throw new Error("Kürze die Zusatzinfo oder den Ort auf 100 Zeichen und die Notiz auf 600 Zeichen.");
  }
  if (event) {
    if (!form.start || localStart(form.start) !== form.start) {
      throw new Error("Wähle einen gültigen Beginn in deiner lokalen Zeitzone.");
    }
    // A repeated local time at the end of DST can represent two instants.
    // Keep an unedited calendar event's exact instant and seconds.
    const source = originalStart && localStart(originalStart) === form.start ? originalStart : form.start;
    fields.start = new Date(source).toISOString();
  }
  return fields;
}

export function countdown(seconds: number) {
  const total = Math.max(0, Math.ceil(seconds));
  return Math.floor(total / 60) + ":" + two(total % 60);
}

export const phaseMessage: Record<Exclude<WalletPhase, "active" | "preparing">, string> = {
  downloaded: "Pass abgerufen. Bestätige auf dem iPhone „Hinzufügen“, falls du das noch nicht getan hast.",
  expired: "Der QR-Code ist abgelaufen. Du kannst einen neuen erstellen.",
  cancelled: "Die Übertragung wurde beendet. Der QR-Code ist ungültig.",
  failed: "Die Übertragung wurde unterbrochen. Prüfe dein WLAN und versuche es erneut.",
};
