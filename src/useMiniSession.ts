import { useCallback, useEffect, useRef, useState } from "react";
import { getBackend } from "./backend";
import { mergePreview, type MiniPoint, type MiniTask, type MiniView, type MiniWindow } from "./miniLogic";

const progress = {
  approve: "Prüfe das Fenster und sende den Schritt …",
  navigate: "Navigiere im Fenster …",
  point: "Zeige das Ziel im Fenster …",
  next: "Prüfe das aktuelle Bild …",
  plan: "Erkenne Ziele auf diesem PC …",
  pick: "Markiere die Auswahl …",
  refresh: "",
};

type Run = {
  id: string;
  target: string;
  view: MiniView | null;
  pending?: MiniTask["kind"];
  queued?: { task: Extract<MiniTask, { kind: "plan" }>; highlight: boolean };
};

export function useMiniSession(pc: boolean) {
  const [windows, setWindows] = useState<MiniWindow[]>([]);
  const [target, setTarget] = useState("practice");
  const [view, setView] = useState<MiniView | null>(null);
  const [pin, setPin] = useState<MiniPoint | null>(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [live, setLive] = useState(false);
  const active = useRef<Run | null>(null);
  const seq = useRef(0);

  const list = useCallback(async () => {
    const n = ++seq.current;
    try {
      const result = pc ? await (await getBackend()).miniWindows() : [];
      if (n === seq.current) setWindows(result);
    } catch (e) { if (n === seq.current) setError(String(e)); }
  }, [pc]);

  const release = useCallback(() => {
    const old = active.current;
    active.current = null;
    if (old) void getBackend().then(b => b.miniCancel(old.id)).catch(() => {});
  }, []);

  const stop = useCallback((message = "") => {
    release();
    setView(null);
    setPin(null);
    setBusy("");
    setError(message);
    setLive(false);
  }, [release]);

  const open = useCallback(async (windowId: string) => {
    stop();
    setTarget(windowId);
    if (!windowId) return;
    const run: Run = { id: crypto.randomUUID(), target: windowId, view: null };
    active.current = run;
    setBusy("Lade Vorschau …");
    try {
      const b = await getBackend();
      if (active.current !== run) return;
      const next = await b.miniPreview(run.id, windowId);
      if (active.current !== run) return;
      run.view = mergePreview(null, next, windowId);
      setView(run.view);
      setBusy("");
    } catch (e) { if (active.current === run) stop(String(e)); }
  }, [stop]);

  const send = useCallback(async function dispatch(task: MiniTask, highlight = false): Promise<void> {
    const run = active.current;
    if (!run?.view?.ticket) return;
    if (run.pending) {
      // Ein Start mitten im Live-Abruf wartet auf dessen neues Einmalticket.
      if (run.pending === "refresh" && task.kind === "plan" && !run.queued) {
        run.queued = { task, highlight };
        setLive(false);
        setBusy(progress.plan);
      }
      return;
    }
    const ticket = run.view.ticket;
    run.pending = task.kind;
    if (task.kind !== "refresh") {
      setLive(false);
      setPin(null);
      setBusy(progress[task.kind]);
    }
    setError("");
    try {
      const b = await getBackend();
      if (active.current !== run) return;
      const next = await b.miniStep(run.id, ticket, task);
      if (active.current !== run) return;
      run.view = mergePreview(run.view, next, run.target);
      run.pending = undefined;
      if (next.changed) setPin(null);
      setView(run.view);
      // Freihändig nur zeigen. Weder ein Modell noch ein Diktat kann damit Eingaben bestätigen.
      if (highlight && task.kind === "plan" && task.mode === "guide" && next.phase === "guide"
        && next.action && "x" in next.action && run.target !== "practice" && document.hasFocus()) {
        return dispatch({ kind: "point" });
      }
      if (run.queued) {
        const queued = run.queued;
        run.queued = undefined;
        if (!queued.task.pin || !next.changed) return dispatch(queued.task, queued.highlight);
        setError("Das Fenster hat sich geändert. Markiere das Ziel erneut.");
      }
      setBusy("");
    } catch (e) { if (active.current === run) stop(String(e)); }
  }, [stop]);

  useEffect(() => {
    void list();
    void open("practice");
    return () => { seq.current++; release(); };
  }, [list, open, release]);

  useEffect(() => {
    if (!live || !view || view.phase !== "preview" || pin || busy) return;
    const timer = window.setTimeout(() => {
      if (!document.hidden) void send({ kind: "refresh" });
    }, 1400);
    return () => clearTimeout(timer);
  }, [live, view, pin, busy, send]);

  useEffect(() => {
    if (!view?.ticket) return;
    const run = active.current;
    // Rust hat unabhängig davon eine harte Frist von fünf Minuten.
    const expiry = setTimeout(() => {
      if (active.current === run && run?.view?.ticket) stop("Sitzung beendet. Lade bei Bedarf ein neues Bild.");
    }, 300000);
    return () => clearTimeout(expiry);
  }, [target, !!view?.ticket, stop]);

  return { windows, target, view, busy, error, pin, live, list, open, send, stop, setLive, setPin };
}
