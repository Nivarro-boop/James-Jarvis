import { useEffect, useRef, useState } from "react";
import { getBackend } from "./backend";
import { isSpeaking, stopVoice } from "./voiceOutput";
import { useStore } from "./store";
import { CaptureEpoch, interpretWake, isSilent, type VoicePhase } from "./voiceLogic";

type Mode = "off" | "once" | "wake";

function encode(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
    reader.onerror = () => reject(new Error("Aufnahme konnte nicht gelesen werden."));
    reader.readAsDataURL(blob);
  });
}

export function VoiceControl() {
  const [mode, setMode] = useState<Mode>("off");
  const [phase, setPhaseState] = useState<VoicePhase>("idle");
  const [level, setLevel] = useState(0);
  const audioContext = useRef<AudioContext | null>(null);
  const meterFrame = useRef(0);
  const busy = useStore(s => !s.ready || s.submitting || s.state === "thinking");
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const current = useRef<Mode>("off");
  const epoch = useRef(new CaptureEpoch());
  const recorder = useRef<MediaRecorder | null>(null);
  const stream = useRef<MediaStream | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const armedUntil = useRef(0);
  // Loudest level of the current recording, and whether the meter delivers data at all.
  const peak = useRef(0);
  const meterWorks = useRef(false);
  const micEnabled = useStore(s => !!s.settings.mic_enabled);
  const micToggle = useStore(s => s.micToggle);
  const firstToggle = useRef(true);
  const wakeEnabled = useStore(s => !!s.settings.wake_word);

  // The store copy lets orb and status line follow the recording.
  function setPhase(next: VoicePhase) { setPhaseState(next); useStore.setState({ voice: next }); }

  function release() {
    cancelAnimationFrame(meterFrame.current);
    if (audioContext.current) void audioContext.current.close().catch(() => {});
    audioContext.current = null;
    useStore.setState({ micLevel: 0, voice: "idle" });
    epoch.current.cancel();
    current.current = "off";
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    if (recorder.current && recorder.current.state !== "inactive") recorder.current.stop();
    stream.current?.getTracks().forEach(t => t.stop());
    stream.current = null;
    recorder.current = null;
    armedUntil.current = 0;
    meterWorks.current = false;
  }
  function stop() { release(); setMode("off"); setPhaseState("idle"); setLevel(0); setStatus(""); }
  useEffect(() => {
    const onVisibility = () => { if (document.hidden && current.current !== "off") stop(); };
    document.addEventListener("visibilitychange", onVisibility);
    return () => { document.removeEventListener("visibilitychange", onVisibility); release(); };
  }, []);
  useEffect(() => { if (!micEnabled || (mode === "wake" && !wakeEnabled)) stop(); }, [micEnabled, wakeEnabled]);

  async function begin(nextMode: Exclude<Mode, "off">) {
    if (current.current !== "off") { stop(); return; }
    setError("");
    if (busy) { setError("Bitte warte auf die laufende Antwort."); return; }
    if (!useStore.getState().secrets.openai) { setError("Bitte unter Einstellungen → Sprache einen OpenAI API-Schlüssel hinterlegen."); return; }
    stopVoice();
    if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") { setError("Mikrofonaufnahme wird in diesem Fenster nicht unterstützt."); return; }
    const id = epoch.current.start();
    const active = () => epoch.current.isCurrent(id) && current.current !== "off";
    current.current = nextMode; setMode(nextMode); setPhase("opening"); setStatus("Mikrofon wird geöffnet …");
    try {
      const input = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } });
      if (!active()) { input.getTracks().forEach(t => t.stop()); return; }
      stream.current = input;
      input.getAudioTracks().forEach(track => { track.onended = () => { if (active()) { stop(); setError("Das Mikrofon wurde getrennt. Bitte erneut starten."); } }; });
      // Metering is optional: a missing AudioContext must not prevent recording.
      try {
        const context = new AudioContext();
        audioContext.current = context;
        const analyser = context.createAnalyser();
        analyser.fftSize = 1024;
        context.createMediaStreamSource(input).connect(analyser);
        void context.resume().catch(() => {});
        const samples = new Float32Array(analyser.fftSize);
        let previous = 0;
        const measure = (now: number) => {
          if (!active()) return;
          if (now - previous > 80) {
            analyser.getFloatTimeDomainData(samples);
            const rms = Math.sqrt(samples.reduce((sum, sample) => sum + sample * sample, 0) / samples.length);
            const recording = recorder.current?.state === "recording";
            if (rms > 0) meterWorks.current = true;
            if (recording) peak.current = Math.max(peak.current, rms);
            const value = recording ? Math.min(1, rms * 5) : 0;
            setLevel(value); useStore.setState({ micLevel: value }); previous = now;
          }
          meterFrame.current = requestAnimationFrame(measure);
        };
        meterFrame.current = requestAnimationFrame(measure);
      } catch { /* Recording can still work without a visual meter. */ }
      const cycle = () => {
        if (!active() || !stream.current) return;
        if (current.current === "wake" && (useStore.getState().state === "thinking" || isSpeaking())) {
          setPhase("idle"); setStatus("Warte auf Antwort …"); timer.current = setTimeout(cycle, 1000); return;
        }
        const recording = new MediaRecorder(stream.current);
        recorder.current = recording;
        peak.current = 0;
        const chunks: Blob[] = [];
        recording.ondataavailable = e => { if (e.data.size) chunks.push(e.data); };
        recording.onerror = () => { if (active()) { setError("Die Mikrofonaufnahme ist fehlgeschlagen."); stop(); } };
        recording.onstop = async () => {
          if (!active()) return;
          if (timer.current) clearTimeout(timer.current);
          timer.current = null;
          // Wake-word mode: a recording without speech is discarded here and never uploaded.
          if (nextMode === "wake" && isSilent(peak.current, meterWorks.current)) {
            if (Date.now() >= armedUntil.current) armedUntil.current = 0;
            setStatus(armedUntil.current ? "Wake-Word erkannt – bitte sprechen" : "Wake-Word aktiv – erkannte Sprache wird an OpenAI gesendet");
            cycle();
            return;
          }
          setPhase("transcribing");
          setStatus("Aufnahme wird transkribiert …");
          try {
            const blob = new Blob(chunks, { type: recording.mimeType || "audio/webm" });
            if (!blob.size) throw new Error("Keine Audiodaten aufgenommen.");
            const backend = await getBackend();
            const data = await encode(blob);
            if (!active()) return;
            const text = (await backend.transcribeAudio(data, blob.type)).trim();
            if (!active()) return;
            if (nextMode === "once") {
              stop();
              if (text) {
                try { await useStore.getState().send(text); } catch (e) { setError(String(e)); }
              } else setError("Keine Sprache erkannt. Bitte erneut versuchen.");
            } else {
              const result = interpretWake(text, armedUntil.current, Date.now());
              armedUntil.current = result.armedUntil;
              if (result.command) await useStore.getState().send(result.command);
              if (!active()) return;
              setPhase("idle");
              setStatus(armedUntil.current ? "Wake-Word erkannt – bitte sprechen" : "Wake-Word aktiv");
              timer.current = setTimeout(cycle, 500);
            }
          } catch (e) { if (active()) { setError(String(e)); stop(); } }
        };
        recording.start();
        setPhase("recording");
        if (nextMode === "once") setStatus("Aufnahme läuft …");
        else if (!armedUntil.current) setStatus("Wake-Word aktiv – erkannte Sprache wird an OpenAI gesendet");
        timer.current = setTimeout(() => { if (active() && recording.state !== "inactive") recording.stop(); }, nextMode === "wake" ? 6000 : 15000);
      };
      cycle();
    } catch (e) { if (active()) { setError(`Mikrofon: ${String(e)}`); stop(); } }
  }
  function finishRecording() {
    if (recorder.current?.state === "recording") recorder.current.stop();
    else stop();
  }
  // Orb or space bar: start a recording, or end the running one.
  useEffect(() => {
    if (firstToggle.current) { firstToggle.current = false; return; }
    if (mode === "once") finishRecording();
    else if (mode === "off") void begin("once");
  }, [micToggle]);
  if (!micEnabled) return null;
  return <div className="voice-area">
    <div className="voice-buttons">
      <button type="button" onClick={() => mode === "once" ? finishRecording() : void begin("once")} disabled={mode === "wake" || (mode === "off" && busy) || phase === "opening" || phase === "transcribing"} aria-label={mode === "once" ? "Aufnahme beenden" : "Mikrofonaufnahme starten"}>{mode === "once" ? "■ Aufnahme beenden" : "🎙 Sprechen"}</button>
      {wakeEnabled && <button type="button" onClick={() => mode === "wake" ? stop() : void begin("wake")} disabled={mode === "once" || (mode === "off" && busy)}>{mode === "wake" ? "Wake-Word stoppen" : "Wake-Word starten"}</button>}
      {mode !== "off" && <button type="button" onClick={stop}>Abbrechen</button>}
    </div>
    {mode !== "off" && <meter className="mic-meter" min={0} max={1} value={level} aria-label="Mikrofonpegel" />}
    {(status || error) && <small role={error ? "alert" : "status"}>{error || status}</small>}
  </div>;
}
