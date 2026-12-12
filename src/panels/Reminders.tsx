// Offene Erinnerungen mit Live-Countdown und Löschen; fällige Erinnerungen erscheinen als Banner (ReminderAlerts).

import { useEffect, useState } from "react";
import { AlarmClock, BellRing, Repeat, Sparkles, X } from "lucide-react";
import { getBackend } from "../backend";
import { useStore } from "../store";
import { chime } from "../chime";
import { ALARM_MAX_MS, ALARM_REPEAT_MS } from "../alarmLogic";

export interface Reminder { id: number; text: string; due: number }

/** „in 12 min“, „in 2 h 5 min“, „morgen 08:30“ … */
export function untilText(due: number, now: number): string {
  const seconds = Math.max(0, Math.round(due - now));
  if (seconds < 60) return "gleich";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `in ${minutes} min`;
  if (minutes < 24 * 60) return `in ${Math.floor(minutes / 60)} h${minutes % 60 ? ` ${minutes % 60} min` : ""}`;
  const date = new Date(due * 1000);
  return date.toLocaleString("de-AT", { weekday: "short", day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });
}

export function RemindersPanel({ data }: { data: any }) {
  const reminders: Reminder[] = Array.isArray(data?.reminders) ? data.reminders : [];
  const fired = useStore(s => s.firedReminders);
  const [removed, setRemoved] = useState<number[]>([]);
  const [now, setNow] = useState(() => Date.now() / 1000);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now() / 1000), 15_000);
    return () => clearInterval(timer);
  }, []);
  const open = reminders.filter(r => !removed.includes(r.id) && !fired.includes(r.id));
  const cancel = async (id: number) => {
    try {
      await (await getBackend()).cancelReminder(id);
      setRemoved(list => [...list, id]);
    } catch (error) { useStore.setState({ error: String(error) }); }
  };
  if (open.length === 0) return <p className="muted reminder-empty"><BellRing />Keine offenen Erinnerungen.</p>;
  return <ul className="reminder-list">
    {open.map(r => <li key={r.id}>
      <span className="reminder-bell" aria-hidden="true"><BellRing /></span>
      <span className="reminder-text"><strong>{r.text}</strong>
        <small className="muted">{new Date(r.due * 1000).toLocaleTimeString("de-AT", { hour: "2-digit", minute: "2-digit" })} · {untilText(r.due, now)}</small></span>
      <button type="button" className="icon-btn" title="Erinnerung löschen" aria-label={`Erinnerung „${r.text}“ löschen`} onClick={() => void cancel(r.id)}><X /></button>
    </li>)}
  </ul>;
}

/** Fällige Erinnerungen als Banner oben rechts, bis sie weggeklickt werden. */
export function ReminderAlerts() {
  const alerts = useStore(s => s.alerts);
  const dismiss = useStore(s => s.dismissAlert);
  const ringing = alerts.some(a => a.kind === "alarm" && !a.late);
  useEffect(() => {
    if (!ringing) return;
    const started = Date.now();
    const timer = setInterval(() => {
      if (Date.now() - started > ALARM_MAX_MS) { clearInterval(timer); return; }
      chime(true, 4);
    }, ALARM_REPEAT_MS);
    return () => clearInterval(timer);
  }, [ringing]);
  if (alerts.length === 0) return null;
  return <div className="reminder-alerts" role="status" aria-live="assertive">
    {alerts.map(alert => <div key={alert.id} className={`reminder-alert alert-${alert.kind ?? "reminder"}`}>
      <span className={alert.kind === "learned" ? "reminder-bell" : "reminder-bell ringing"} aria-hidden="true">
        {alert.kind === "learned" ? <Sparkles /> : alert.kind === "routine" ? <Repeat /> : alert.kind === "alarm" ? <AlarmClock /> : <BellRing />}</span>
      <span><small>{alert.label ?? (alert.late ? "Verpasste Erinnerung" : "Erinnerung")}</small><strong>{alert.text}</strong></span>
      <button type="button" className="primary" onClick={() => dismiss(alert.id)}>{alert.kind === "alarm" ? "Aus" : alert.kind && alert.kind !== "reminder" ? "OK" : "Erledigt"}</button>
    </div>)}
  </div>;
}
