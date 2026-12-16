import { useEffect, useRef, useState } from "react";
import { LOCAL_TRANSCRIPTION, canListen } from "./localStt";
import { transcribeLocally } from "./voiceHost";
import { DEFAULT_ENDURANCE, spokenEndurance } from "./enduranceLogic";
import { getBackend } from "./backend";
import { isSpeaking, stopVoice } from "./voiceOutput";
import { readAnswer, runAppCommand, useStore } from "./store";
import { WAKE_WINDOW_MS, safeDuringPlayback, CaptureEpoch, DoubleClap, SpeechActivity, appCommand, confirmAnswer, interpretWake, type CaptureMode, type VoicePhase } from "./voiceLogic";

/** Nach einer gesprochenen Antwort darf man so lange ohne „Hey James“ weitersprechen. */
const FOLLOW_UP_MS = 8000;
/** Während James antwortet, zählen nur kurze Befehle wie „Stopp“; längere Aufnahmen sind meist sein eigenes Echo. */
const COMMAND_MAX_MS = 2500;

function encode(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
    reader.onerror = () => reject(new Error("Aufnahme konnte nicht gelesen werden."));
    reader.readAsDataURL(blob);
  });
}

function microphoneError(error: unknown): string {
  if (error instanceof DOMException) {
    if (error.name === "NotAllowedError") return "Mikrofonzugriff verweigert. Erlaube den Zugriff in den Windows-Datenschutzeinstellungen und versuche es erneut.";
    if (error.name === "NotFoundError") return "Kein Mikrofon gefunden. Schließe ein Mikrofon an und versuche es erneut.";
    if (error.name === "NotReadableError") return "Das Mikrofon ist momentan nicht verfügbar. Prüfe das Eingabegerät und andere laufende Apps.";
  }
  return `Mikrofon: ${String(error)}`;
}

export function VoiceControl({ suspended, menuOpen }: { suspended: boolean; menuOpen: boolean }) {
  const mode = useStore(s => s.captureMode);
  const [phase, setPhaseState] = useState<VoicePhase>("idle");
  const [level, setLevel] = useState(0);
  const audioContext = useRef<AudioContext | null>(null);
  const meterFrame = useRef(0);
  const busy = useStore(s => !s.ready || s.submitting || s.state === "thinking");
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const current = useRef<CaptureMode>("off");
  const epoch = useRef(new CaptureEpoch());
  const recorder = useRef<MediaRecorder | null>(null);
  const stream = useRef<MediaStream | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const armedUntil = useRef(0);
  /** true = der Nutzer hat „Hey James“ selbst beendet; dann startet es bis zum nächsten Start der App nicht von allein. */
  const wakeStoppedByUser = useRef(false);
  /** true = „Hey James“ lief, als das Fenster verborgen wurde; es läuft weiter, sobald das Fenster wieder sichtbar ist. */
  const resumeWake = useRef(false);
  /** Erkennung der Aufnahmen im „Hey James“-Modus, nacheinander, während schon weiter aufgenommen wird. */
  const wakeQueue = useRef<Promise<void>>(Promise.resolve());
  const wakePending = useRef(0);
  const micEnabled = useStore(s => !!s.settings.mic_enabled);
  const recognitionAvailable = useStore(s => canListen(s.settings, s.secrets));
  const localStt = useStore(s => s.settings.transcription_model === LOCAL_TRANSCRIPTION);
  const conversationVersion = useStore(s => s.conversationVersion);
  const micToggle = useStore(s => s.micToggle);
  const lastMicToggle = useRef(micToggle);
  const clapEnabled = useStore(s => !!s.settings.clap_activation);
  const combined = useStore(s => !!s.settings.clap_with_wake) && localStt && clapEnabled;
  const wakeEnabled = useStore(s => !!s.settings.wake_word);
  const pauseMs = useStore(s => s.settings.speech_pause_ms ?? 1300);

  // The store copy lets orb and status line follow the recording.
  function setPhase(next: VoicePhase) { setPhaseState(next); useStore.setState({ voice: next }); }

  function releaseInput() {
    cancelAnimationFrame(meterFrame.current);
    if (audioContext.current) void audioContext.current.close().catch(() => {});
    audioContext.current = null;
    if (recorder.current && recorder.current.state !== "inactive") recorder.current.stop();
    stream.current?.getTracks().forEach(t => t.stop());
    stream.current = null;
    recorder.current = null;
    useStore.setState({ micLevel: 0 });
  }
  function release() {
    epoch.current.cancel();
    current.current = "off";
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    releaseInput();
    useStore.setState({ voice: "idle", captureMode: "off" });
    armedUntil.current = 0;
  }
  function stop() { release(); setPhaseState("idle"); setLevel(0); setStatus(""); }
  useEffect(() => {
    const onVisibility = () => {
      if (document.hidden && current.current !== "off") {
        resumeWake.current = current.current === "wake";
        stop();
      } else if (!document.hidden && resumeWake.current) {
        resumeWake.current = false;
        void beginRef.current("wake");
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => { document.removeEventListener("visibilitychange", onVisibility); release(); };
  }, []);
  useEffect(() => {
    if (suspended || !recognitionAvailable || (mode === "wake" && !wakeEnabled) || (mode === "clap" && !clapEnabled)) stop();
  }, [suspended, recognitionAvailable, mode, wakeEnabled, clapEnabled]);
  useEffect(() => { stop(); setError(""); }, [conversationVersion]);
  useEffect(() => {
    const cancelCapture = (event: KeyboardEvent) => {
      if (event.key === "Escape" && current.current !== "off" && !document.querySelector('[role="dialog"]')) {
        event.preventDefault();
        stop();
      }
    };
    window.addEventListener("keydown", cancelCapture);
    return () => window.removeEventListener("keydown", cancelCapture);
  }, []);
  const responsePending = () => {
    const { submitting, state } = useStore.getState();
    return submitting || state === "thinking" || isSpeaking();
  };
  const confirmPending = () => useStore.getState().confirms.length > 0;

  /**
   * Erledigt einen erkannten Satz und liefert den Text für die Statuszeile.
   * Offene Freigabe: „ja“ oder „nein“. Sonst ein App-Befehl wie „Stopp“ oder „Einstellungen“, sonst eine Frage an James.
   * `echo` = James sprach während der Aufnahme; dann zählt keine Freigabe, weil es seine eigene Stimme sein kann.
   */
  async function handleSpoken(said: string, echo = false): Promise<string> {
    const store = useStore.getState();
    const pending = store.confirms[0];
    if (echo && !safeDuringPlayback(said)) return "";
    if (pending && !echo) {
      const answer = confirmAnswer(said);
      if (answer === null) return "Sag „ja“ oder „nein“.";
      if (answer && !pending.voice) {
        readAnswer("Das bestätigst du bitte mit einem Klick.");
        return "Bitte per Klick bestätigen";
      }
      await store.answerConfirm(pending.id, answer);
      return answer ? "Freigegeben" : "Abgelehnt";
    }
    const command = appCommand(said);
    if (command === "listen_off") { wakeStoppedByUser.current = true; stop(); return ""; }
    if (command) { runAppCommand(command); return "Erledigt"; }
    // Während einer Antwort oder Freigabe geht nichts Neues an James.
    if (pending || responsePending()) return "";
    const task = spokenEndurance(said);
    await store.send(task ?? said, [], task ? DEFAULT_ENDURANCE : undefined);
    return task ? "Ausdauer gestartet" : "Verstanden";
  }

  // Nach einer gesprochenen Antwort kurz ohne „Hey James“ weiterreden.
  const speakingNow = useStore(s => s.speaking);
  const wasSpeaking = useRef(false);
  useEffect(() => {
    if (wasSpeaking.current && !speakingNow && current.current === "wake") {
      armedUntil.current = Date.now() + FOLLOW_UP_MS;
      setStatus("Ich höre – einfach weitersprechen");
    }
    wasSpeaking.current = speakingNow;
  }, [speakingNow]);

  async function begin(nextMode: Exclude<CaptureMode, "off">) {
    if (current.current !== "off") { stop(); return; }
    if (suspended || !micEnabled) return;
    setError("");
    if (busy && !confirmPending()) { setError("Bitte warte auf die laufende Antwort."); return; }
    if (!canListen(useStore.getState().settings, useStore.getState().secrets)) { setError("Bitte unter Einstellungen → Sprache die Erkennung „Auf diesem PC“ wählen oder einen OpenAI API-Schlüssel hinterlegen."); return; }
    stopVoice();
    if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") { setError("Mikrofonaufnahme wird in diesem Fenster nicht unterstützt."); return; }
    const id = epoch.current.start();
    const active = () => epoch.current.isCurrent(id) && current.current !== "off";
    current.current = nextMode; useStore.setState({ captureMode: nextMode }); setPhase("opening"); setStatus("Mikrofon wird geöffnet …");
    try {
      const clapInWake = nextMode === "wake" && combined;
      const detectClaps = nextMode === "clap" || clapInWake;
      const input = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, autoGainControl: !detectClaps, noiseSuppression: !detectClaps } });
      if (!active()) { input.getTracks().forEach(t => t.stop()); return; }
      stream.current = input;
      input.getAudioTracks().forEach(track => { track.onended = () => { if (active()) { stop(); setError("Das Mikrofon wurde getrennt. Bitte erneut starten."); } }; });
      let waitingForClap = false;
      let restartAfterClap = false;
      let claps = new DoubleClap();
      let speech = new SpeechActivity();
      /** James sprach während der laufenden Aufnahme. */
      let echo = false;
      // Metering is optional: a missing AudioContext must not prevent recording.
      try {
        const context = new AudioContext();
        audioContext.current = context;
        const analyser = context.createAnalyser();
        analyser.fftSize = 1024;
        context.createMediaStreamSource(input).connect(analyser);
        // Without a user gesture resume() can stay pending; recording must not wait for it.
        await Promise.race([context.resume().catch(() => {}), new Promise(resolve => setTimeout(resolve, 500))]);
        if (!active()) return;
        const samples = new Float32Array(analyser.fftSize);
        let previous = 0;
        const measure = (now: number) => {
          if (!active()) return;
          analyser.getFloatTimeDomainData(samples);
          if (waitingForClap || clapInWake) {
            const blocked = responsePending() || confirmPending() ||
              (clapInWake && (speech.detected || recorder.current?.state !== "recording" || Date.now() < armedUntil.current));
            if (blocked) claps = new DoubleClap();
            else if (claps.sample(samples.reduce((max, v) => Math.max(max, Math.abs(v)), 0), now)) {
              if (clapInWake) {
                // Impulse und alles davor verwerfen. Erst die nächste Aufnahme ist der Auftrag.
                restartAfterClap = true;
                recorder.current?.stop();
              } else {
                waitingForClap = false;
                cycle();
              }
            }
          }
          if (now - previous > 80) {
            const rms = Math.sqrt(samples.reduce((sum, sample) => sum + sample * sample, 0) / samples.length);
            const recording = recorder.current?.state === "recording";
            if (recording && context.state === "running") {
              speech.observe(rms, now);
              if (speech.detected && isSpeaking()) echo = true;
              if (speech.finished(now, pauseMs)) recorder.current?.stop();
            }
            const value = recording ? Math.min(1, rms * 5) : 0;
            setLevel(value); useStore.setState({ micLevel: value }); previous = now;
          }
          meterFrame.current = requestAnimationFrame(measure);
        };
        meterFrame.current = requestAnimationFrame(measure);
      } catch {
        if (!active()) return;
        if (detectClaps) throw new Error("Klatscherkennung benötigt einen aktiven Mikrofonpegel.");
      }
      const cycle = () => {
        try { startRecording(); }
        catch (e) { if (active()) { stop(); setError(`Mikrofonaufnahme: ${String(e)}`); } }
      };
      const startRecording = () => {
        if (!active() || !stream.current) return;
        // „Hey James“ hört auch während einer Antwort zu: für „Stopp“ und für Freigaben.
        if (current.current === "wake" && useStore.getState().submitting) {
          setPhase("idle"); setStatus("Warte auf Antwort …"); timer.current = setTimeout(cycle, 500); return;
        }
        const recording = new MediaRecorder(stream.current);
        recorder.current = recording;
        speech = new SpeechActivity();
        echo = false;
        const captureStart = Date.now();
        const meterStart = performance.now();
        const chunks: Blob[] = [];
        recording.ondataavailable = e => { if (e.data.size) chunks.push(e.data); };
        recording.onerror = () => { if (active()) { setError("Die Mikrofonaufnahme ist fehlgeschlagen."); stop(); } };
        recording.onstop = async () => {
          if (!active()) return;
          if (timer.current) clearTimeout(timer.current);
          timer.current = null;
          if (restartAfterClap) {
            restartAfterClap = false;
            if (!responsePending() && !confirmPending()) {
              armedUntil.current = Date.now() + WAKE_WINDOW_MS;
              setStatus("Klatschen erkannt · jetzt sprechen");
            }
            cycle();
            return;
          }
          if (nextMode === "once") {
            if (speech.measuredSilence(performance.now() - meterStart)) {
              stop();
              setError("Kein Mikrofonsignal erkannt. Prüfe das Mikrofon und sprich erneut.");
              return;
            }
            releaseInput();
            setLevel(0);
          }
          const standby = () => {
            waitingForClap = true;
            claps = new DoubleClap();
            setPhase("idle");
            setStatus("Bereit · zweimal kurz klatschen");
          };
          if (nextMode === "clap" && (!speech.detected || (responsePending() && !confirmPending()))) { standby(); return; }
          // Wake-word mode: a recording without speech is discarded here and never uploaded.
          // During an answer only short commands count; a long recording is most likely James himself.
          const heardEcho = echo || isSpeaking();
          if (nextMode === "wake" && (speech.detected === false || (responsePending() && speech.spokenMs > COMMAND_MAX_MS))) {
            if (Date.now() >= armedUntil.current) armedUntil.current = 0;
            setStatus(armedUntil.current ? "„Hey James“ erkannt – bitte sprechen" : (localStt ? "Sag „Hey James“ …" : "Sag „Hey James“ … (Erkennung bei OpenAI)"));
            cycle();
            return;
          }
          if (nextMode === "wake") {
            // Sofort weiter zuhören: Während diese Aufnahme erkannt wird, läuft schon die nächste.
            // Sonst gingen Worte verloren, die genau in der Erkennungszeit fallen.
            const blob = new Blob(chunks, { type: recording.mimeType || "audio/webm" });
            cycle();
            if (!blob.size || wakePending.current >= 3) return;
            wakePending.current++;
            wakeQueue.current = wakeQueue.current.then(async () => {
              if (!active()) return;
              const text = await recognize(blob);
              if (!active()) return;
              if (heardEcho) {
                if (safeDuringPlayback(text)) await handleSpoken(text, true);
                return;
              }
              const result = interpretWake(text, armedUntil.current, Date.now(), captureStart);
              armedUntil.current = result.armedUntil;
              // Offene Freigabe oder laufende Antwort: „ja“, „nein“ und „Stopp“ zählen auch ohne „Hey James“.
              const said = result.command || (confirmPending() || responsePending() ? text : "");
              const outcome = said ? await handleSpoken(said, heardEcho) : "";
              if (!active()) return;
              if (outcome) setStatus(outcome);
              else setStatus(armedUntil.current ? "„Hey James“ erkannt – bitte sprechen" : "Sag „Hey James“ …");
            }).catch(e => { if (active()) setError(String(e)); }).finally(() => { wakePending.current--; });
            return;
          }
          setPhase("transcribing");
          setStatus("Aufnahme wird transkribiert …");
          try {
            const blob = new Blob(chunks, { type: recording.mimeType || "audio/webm" });
            if (!blob.size) throw new Error("Keine Audiodaten aufgenommen.");
            const text = await recognize(blob);
            if (!active()) return;
            if (nextMode === "clap") {
              if (text) await handleSpoken(text, heardEcho);
              if (active()) standby();
            } else if (nextMode === "once") {
              stop();
              if (text) {
                try {
                  const outcome = await handleSpoken(text, heardEcho);
                  if (outcome && outcome !== "Verstanden") setStatus(outcome);
                } catch (e) { setError(String(e)); }
              } else setError("Keine Sprache erkannt. Bitte erneut versuchen.");
            }
          } catch (e) {
            if (!active()) return;
            setError(String(e));
            // Clap mode keeps listening; one failed request must not end it.
            if (nextMode === "clap") standby();
            else stop();
          }
        };
        recording.start();
        setPhase("recording");
        if (nextMode === "clap") setStatus("Klatschen erkannt · jetzt sprechen");
        else if (nextMode === "once") setStatus("Ich höre zu … eine Sprechpause oder ein Klick beendet die Aufnahme.");
        else if (!armedUntil.current) setStatus((localStt ? "Sag „Hey James“ …" : "Sag „Hey James“ … (Erkennung bei OpenAI)"));
        const stopRecording = () => { if (active() && recording.state === "recording") recording.stop(); };
        const firstWindow = nextMode === "wake" ? 6000 : 15000;
        timer.current = setTimeout(() => {
          // A command may extend past the listening window. Finish at the
          // next speech pause, with a hard limit for continuous background noise.
          if (speech.detected) timer.current = setTimeout(stopRecording, 45000 - firstWindow);
          else stopRecording();
        }, firstWindow);
      };
      if (nextMode === "clap") { waitingForClap = true; setPhase("idle"); setStatus("Bereit · zweimal kurz klatschen"); }
      else cycle();
    } catch (e) {
      // Ohne Mikrofon nicht endlos neu starten; „Hey James“ lässt sich unter „Sprachoptionen“ erneut starten.
      if (nextMode === "wake") wakeStoppedByUser.current = true;
      if (active()) { stop(); setError(microphoneError(e)); }
    }
  }
  function finishRecording() {
    if (recorder.current?.state === "recording") recorder.current.stop();
    else stop();
  }
  async function recognize(blob: Blob): Promise<string> {
    if (useStore.getState().settings.transcription_model === LOCAL_TRANSCRIPTION) return (await transcribeLocally(blob)).trim();
    const backend = await getBackend();
    return (await backend.transcribeAudio(await encode(blob), blob.type)).trim();
  }
  // Effekte und Ereignisse rufen immer die neueste Fassung auf, mit aktuellem Zustand.
  const beginRef = useRef(begin);
  beginRef.current = begin;

  // Orb or space bar: start a recording, or end the running one. While „Hey James“ listens,
  // the key starts a direct recording; „Hey James“ resumes afterwards.
  useEffect(() => {
    if (lastMicToggle.current === micToggle) return;
    lastMicToggle.current = micToggle;
    if (current.current === "once") finishRecording();
    else if (current.current === "off") void begin("once");
    else if (current.current === "wake") { stop(); void beginRef.current("once"); }
    else stop();
  }, [micToggle]);

  // „Hey James“ startet von selbst, wenn es eingeschaltet ist und die Erkennung auf diesem PC läuft.
  // Mit Erkennung bei OpenAI bleibt der Start ausdrücklich, weil dann Aufnahmen den PC verlassen.
  const autoWake = wakeEnabled && micEnabled && recognitionAvailable && localStt;
  useEffect(() => {
    if (!autoWake || suspended || busy || mode !== "off" || wakeStoppedByUser.current || document.hidden) return;
    const timer = setTimeout(() => { if (current.current === "off") void beginRef.current("wake"); }, 900);
    return () => clearTimeout(timer);
  }, [autoWake, suspended, busy, mode]);

  const toggleWake = () => {
    if (mode === "wake") { wakeStoppedByUser.current = true; stop(); }
    else { wakeStoppedByUser.current = false; void begin("wake"); }
  };
  const showMenu = menuOpen && !suspended;
  // Beim Hintergrund-Zuhören keine Zeile unter der Eingabe: Das Eingabefeld sagt schon „Sag ‚Hey James‘ …“.
  const quietStatus = status.startsWith("Sag „Hey James“") ? "" : status;
  const showMeter = phase === "recording" && mode === "once";
  if (!showMenu && mode !== "once" && !error && !quietStatus) return null;
  return <div className="voice-area">
    {showMenu && <div className="voice-buttons">
      {recognitionAvailable && wakeEnabled && <button type="button" className="chip" aria-pressed={mode === "wake"} onClick={toggleWake}
        disabled={mode === "clap" || mode === "once" || (mode === "off" && busy)}>{mode === "wake" ? "Hey James beenden" : "„Hey James“ starten"}</button>}
      {mode === "wake" && combined && <small>Doppelklatschen aktiv</small>}
      {recognitionAvailable && clapEnabled && !(mode === "wake" && combined) && <button type="button" className="chip" aria-pressed={mode === "clap"} onClick={() => mode === "clap" ? stop() : void begin("clap")}
        disabled={(mode !== "off" && mode !== "clap") || (mode === "off" && busy)}>{mode === "clap" ? "Klatschmodus beenden" : "Doppelklatschen starten"}</button>}
    </div>}
    {mode === "once" && <button type="button" className="chip" onClick={stop}>Aufnahme verwerfen</button>}
    {showMeter && <meter className="mic-meter" min={0} max={1} value={level} aria-label="Mikrofonpegel" />}
    {(quietStatus || error) && <small role={error ? "alert" : "status"}>{error || quietStatus}</small>}
  </div>;
}
