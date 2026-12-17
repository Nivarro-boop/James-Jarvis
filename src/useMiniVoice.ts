import { useCallback, useEffect, useRef, useState } from "react";
import { miniDictation } from "./voiceHost";

type Take = { rec?: MediaRecorder; timer?: number };
type Stage = "starting" | "recording" | "decoding" | "";
export function useMiniVoice(append: (text: string) => void) {
  const [stage, setStage] = useState<Stage>("");
  const [error, setError] = useState("");
  const [reading, setReading] = useState(false);
  const recognizer = useRef<ReturnType<typeof miniDictation> | null>(null);
  const recording = useRef<Take | null>(null);
  const playback = useRef<SpeechSynthesisUtterance | null>(null);

  const quiet = useCallback(() => {
    if (playback.current) {
      playback.current = null;
      speechSynthesis.cancel();
      setReading(false);
    }
  }, []);

  const cancel = useCallback(() => {
    const take = recording.current;
    recording.current = null;
    clearTimeout(take?.timer);
    if (take?.rec) {
      take.rec.onstop = null;
      take.rec.stream.getTracks().forEach(t => t.stop());
    }
    recognizer.current?.close();
    recognizer.current = null;
    quiet();
    setStage("");
    setError("");
  }, [quiet]);

  const finish = useCallback(() => {
    const take = recording.current;
    if (!take) return;
    if (!take.rec) cancel();
    else if (take.rec.state === "recording") take.rec.stop();
  }, [cancel]);

  async function start() {
    if (recording.current) return;
    quiet();
    setStage("starting");
    setError("");
    const take: Take = {};
    recording.current = take;
    let stream: MediaStream | undefined;
    function fail(e: unknown) {
      stream?.getTracks().forEach(t => t.stop());
      if (recording.current !== take) return;
      cancel();
      setError(e instanceof DOMException ? "Kein Mikrofonzugriff. Prüfe die Windows-Berechtigungen." : String(e));
    }
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      if (recording.current !== take) {
        stream.getTracks().forEach(t => t.stop());
        return;
      }
      const rec = take.rec = new MediaRecorder(stream);
      const data: Blob[] = [];
      rec.ondataavailable = e => { if (e.data.size) data.push(e.data); };
      rec.onerror = () => fail("Aufnahme fehlgeschlagen.");
      rec.onstop = async () => {
        clearTimeout(take.timer);
        rec.stream.getTracks().forEach(t => t.stop());
        if (recording.current !== take) return;
        setStage("decoding");
        try {
          const worker = recognizer.current ??= miniDictation();
          const text = await worker.recognize(new Blob(data, { type: rec.mimeType }));
          if (recording.current !== take) return;
          if (!text.trim()) throw new Error("Keine Sprache erkannt.");
          recording.current = null;
          append(text.trim());
          setStage("");
        } catch (e) { fail(e); }
      };
      rec.start();
      setStage("recording");
      take.timer = window.setTimeout(finish, 30000);
    } catch (e) { fail(e); }
  }

  function read(text: string) {
    if (playback.current) return quiet();
    setError("");
    const voice = window.speechSynthesis?.getVoices().find(v => v.localService && /^de(-|$)/i.test(v.lang));
    if (!voice) return setError("Keine deutsche Offline-Stimme in Windows gefunden.");
    const line = new SpeechSynthesisUtterance(text);
    line.voice = voice;
    line.lang = voice.lang;
    line.onend = line.onerror = () => {
      if (playback.current === line) { playback.current = null; setReading(false); }
    };
    playback.current = line;
    setReading(true);
    speechSynthesis.speak(line);
  }

  useEffect(() => {
    window.addEventListener("blur", finish);
    return () => { window.removeEventListener("blur", finish); cancel(); };
  }, [finish, cancel]);

  return { stage, error, start, finish, cancel, read, reading, quiet };
}
