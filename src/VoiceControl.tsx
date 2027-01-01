import { useEffect, useRef, useState } from "react";
import { LOCAL_TRANSCRIPTION, canListen } from "./localStt";
import { keepSttLoaded, transcribeLocally, warmStt } from "./voiceHost";
import { DEFAULT_ENDURANCE, spokenEndurance } from "./enduranceLogic";
import { getBackend } from "./backend";
import { isSpeaking, stopVoice } from "./voiceOutput";
import { readAnswer, runAppCommand, useStore } from "./store";
import { CaptureEpoch, DoubleClap, EARLY_RECOGNITION_MS, MIN_WAKE_SPEECH_MS, SpeechActivity, WAKE_WINDOW_MS, appCommand, confirmAnswer, followUpMs, interpretWake, mightBeWake, pauseAfter, safeDuringPlayback, setWakeName, wakeNameOf, WAKE_NAMES, type CaptureMode, type VoicePhase } from "./voiceLogic";

/** Während James antwortet, zählen nur kurze Befehle wie „Stopp“; längere Aufnahmen sind meist sein eigenes Echo. */
const COMMAND_MAX_MS = 2500;
/** Längste Aufnahme. Auch bei Dauerrauschen endet sie spätestens hier und wird erkannt. */
const MAX_RECORDING_MS = 30_000;
/** Beginnt genau am Ende des Zeitfensters jemand zu sprechen, wartet James so lange, statt das erste Wort abzuschneiden. */
const ONSET_GRACE_MS = 300;
/** So oft je Aufnahme rechnet die Erkennung schon in einer Sprechpause; viele Denkpausen kosten sonst nur Rechenzeit. */
const MAX_EARLY_RUNS = 8;
/** So kurz ist meist nur der Ruf selbst: Dann hört James auch genau hin, wenn die leichte Erkennung ihn nicht erkennt. */
const SHORT_CALL_MS = 2500;

/** Erkennung, die schon in der Sprechpause begann. Gilt nur, wenn danach nichts mehr gesagt wurde. */
interface EarlyText {
  spokenUntil: number | null;
  quick: boolean;
  /** null = fehlgeschlagen; dann wird die fertige Aufnahme erkannt. */
  text: Promise<string | null>;
  pauseMs: number | null;
}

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
  const busy = useStore(s => !s.ready || s.submitting || s.state === "thinking");
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const current = useRef<CaptureMode>("off");
  const epoch = useRef(new CaptureEpoch());
  const recorder = useRef<MediaRecorder | null>(null);
  const stream = useRef<MediaStream | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const armedUntil = useRef(0);
  /** Nach manuellem Stopp oder Gerätefehler bleiben beide Freihand-Modi bis zum nächsten manuellen Start oder App-Neustart pausiert. */
  const autoListeningPaused = useRef(false);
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
  const chosenName = useStore(s => wakeNameOf(s.settings.wake_name));
  setWakeName(chosenName);
  const hey = `Hey ${WAKE_NAMES[chosenName]}`;
  // Die laufende Aufnahme liest den Namen über den Verweis, damit ein Wechsel sofort gilt.
  const heyRef = useRef(hey);
  heyRef.current = hey;

  // The store copy lets orb and status line follow the recording.
  function setPhase(next: VoicePhase) { setPhaseState(next); useStore.setState({ voice: next }); }

  function releaseInput() {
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
    useStore.setState({ voice: "idle", captureMode: "off", waitingForName: false });
    armedUntil.current = 0;
  }
  function stop() { release(); setPhaseState("idle"); setLevel(0); setStatus(""); }
  // „Hey James“ und Klatschen hören auch zu, wenn das Fenster verborgen oder minimiert ist:
  // Die Pegelmessung läuft im Audio-Takt, nicht im (dann angehaltenen) Bildtakt.
  useEffect(() => () => release(), []);
  useEffect(() => {
    if (suspended || !recognitionAvailable || (mode === "wake" && !wakeEnabled) || (mode === "clap" && !clapEnabled)) stop();
  }, [suspended, recognitionAvailable, mode, wakeEnabled, clapEnabled]);
  useEffect(() => { stop(); setError(""); }, [conversationVersion]);
  useEffect(() => {
    const cancelCapture = (event: KeyboardEvent) => {
      if (event.key === "Escape" && current.current !== "off" && !document.querySelector('[role="dialog"]')) {
        event.preventDefault();
        if (current.current !== "once") autoListeningPaused.current = true;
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
    if (command === "listen_off") { autoListeningPaused.current = true; stop(); return ""; }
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
      const messages = useStore.getState().messages;
      const last = (role: string) => messages.filter(m => m.role === role).pop()?.text ?? "";
      const open = followUpMs(last("user"), last("assistant"));
      armedUntil.current = open ? Date.now() + open : 0;
      if (open) setStatus("Ich höre – einfach weitersprechen");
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
    // Bei Gerätefehlern erst nach einem manuellen Neustart wieder zuhören.
    const failCapture = (message: string) => {
      if (!active()) return;
      if (nextMode !== "once") autoListeningPaused.current = true;
      stop();
      setError(message);
    };
    current.current = nextMode; useStore.setState({ captureMode: nextMode }); setPhase("opening"); setStatus("Mikrofon wird geöffnet …");
    try {
      const clapInWake = nextMode === "wake" && combined;
      const detectClaps = nextMode === "clap" || clapInWake;
      const input = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, autoGainControl: !detectClaps, noiseSuppression: !detectClaps } });
      if (!active()) { input.getTracks().forEach(t => t.stop()); return; }
      stream.current = input;
      input.getAudioTracks().forEach(track => { track.onended = () => failCapture("Das Mikrofon wurde getrennt. Bitte erneut starten."); });
      let waitingForClap = false;
      let restartAfterClap = false;
      let claps = new DoubleClap();
      let speech = new SpeechActivity();
      /** Grundrauschen der vorigen Aufnahme: Ein Lüfter soll nicht jede Aufnahme zur Erkennung schicken. */
      let noiseFloor: number | undefined;
      /** James sprach während der laufenden Aufnahme. */
      let echo = false;
      let early: EarlyText | null = null;
      let startEarly: (() => void) | null = null;
      /** Beim Warten auf „Hey James“ genügt zuerst die leichte Erkennung. */
      const onlyWaiting = () => nextMode === "wake" && !armedUntil.current && !confirmPending() && !responsePending();
      // Metering is optional: a missing AudioContext must not prevent recording.
      try {
        const context = new AudioContext();
        audioContext.current = context;
        const source = context.createMediaStreamSource(input);
        // Der Prozessor-Knoten gibt den Takt (alle ~20 ms), auch bei verborgenem Fenster; stumm geschaltet.
        const ticker = context.createScriptProcessor(1024, 1, 1);
        const mute = context.createGain();
        mute.gain.value = 0;
        source.connect(ticker);
        ticker.connect(mute);
        mute.connect(context.destination);
        // Without a user gesture resume() can stay pending; recording must not wait for it.
        await Promise.race([context.resume().catch(() => {}), new Promise(resolve => setTimeout(resolve, 500))]);
        if (!active()) return;
        let previous = 0;
        // Den vorhandenen Audioblock direkt auswerten, ohne zweiten Analysezweig.
        ticker.onaudioprocess = event => {
          if (!active()) return;
          const now = performance.now();
          const samples = event.inputBuffer.getChannelData(0);
          const peak = () => {
            let max = 0;
            for (let i = 0; i < samples.length; i++) max = Math.max(max, Math.abs(samples[i]));
            return max;
          };
          if (waitingForClap || clapInWake) {
            const blocked = responsePending() || confirmPending() ||
              (clapInWake && (speech.detected || recorder.current?.state !== "recording" || Date.now() < armedUntil.current));
            if (blocked) claps = new DoubleClap();
            else if (claps.sample(peak(), now)) {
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
            previous = now;
            // Die Zeit zum Weiterreden ist um und nichts mehr unterwegs: sofort nur noch auf den Namen warten.
            if (armedUntil.current && Date.now() >= armedUntil.current && !speech.detected && !wakePending.current) {
              armedUntil.current = 0;
              setStatus(`Sag „${heyRef.current}“ …`);
            }
            const waitingForName = nextMode === "wake" && !armedUntil.current && !confirmPending();
            if (useStore.getState().waitingForName !== waitingForName) useStore.setState({ waitingForName });
            const recording = recorder.current?.state === "recording";
            let sum = 0;
            if (recording) {
              for (let i = 0; i < samples.length; i++) sum += samples[i] * samples[i];
            }
            const rms = Math.sqrt(sum / samples.length);
            if (recording && context.state === "running") {
              speech.observe(rms, now);
              if (speech.detected && isSpeaking()) echo = true;
              if (early && early.spokenUntil !== speech.lastSpeechAt) early = null;
              if (!early && speech.finished(now, EARLY_RECOGNITION_MS)) startEarly?.();
              if (speech.finished(now, early?.pauseMs ?? pauseMs)) recorder.current?.stop();
            }
            // In Zwanzigstel-Stufen: Gleiche Werte lösen kein neues Zeichnen aus.
            const value = recording ? Math.round(Math.min(1, rms * 5) * 20) / 20 : 0;
            if (nextMode === "once") setLevel(value);
            if (useStore.getState().micLevel !== value) useStore.setState({ micLevel: value });
          }
        };
      } catch {
        if (!active()) return;
        if (detectClaps) throw new Error("Klatscherkennung benötigt einen aktiven Mikrofonpegel.");
      }
      const cycle = () => {
        try { startRecording(); }
        catch (e) { failCapture(`Mikrofonaufnahme: ${String(e)}`); }
      };
      const startRecording = () => {
        if (!active() || !stream.current) return;
        // „Hey James“ hört auch während einer Antwort zu: für „Stopp“ und für Freigaben.
        if (current.current === "wake" && useStore.getState().submitting) {
          setPhase("idle"); setStatus("Warte auf Antwort …"); timer.current = setTimeout(cycle, 500); return;
        }
        const recording = new MediaRecorder(stream.current);
        recorder.current = recording;
        // Eigener Verweis: Die nächste Aufnahme ersetzt `speech`, während diese noch erkannt wird.
        const spoken = speech = new SpeechActivity(noiseFloor);
        echo = false;
        const captureStart = Date.now();
        const meterStart = performance.now();
        const chunks: Blob[] = [];
        let partArrived: (() => void) | null = null;
        recording.ondataavailable = e => { if (e.data.size) chunks.push(e.data); partArrived?.(); partArrived = null; };
        early = null;
        let earlyRuns = 0;
        startEarly = () => {
          // Bei OpenAI kostet jede Erkennung Geld; während einer Antwort oder Freigabe ist die Aufnahme oft Echo.
          if (!localStt || earlyRuns >= MAX_EARLY_RUNS || recording.state !== "recording" || responsePending() || confirmPending()) return;
          const quick = onlyWaiting();
          if (quick && speech.spokenMs < MIN_WAKE_SPEECH_MS) return;
          earlyRuns++;
          const part = new Promise<void>(resolve => { partArrived = resolve; });
          recording.requestData();
          const attempt: EarlyText = { spokenUntil: speech.lastSpeechAt, quick, pauseMs: null, text: Promise.resolve(null) };
          attempt.text = part
            .then(() => understand(new Blob(chunks, { type: recording.mimeType || "audio/webm" }), quick, () => active() && attempt.spokenUntil === spoken.lastSpeechAt, spoken.spokenMs <= SHORT_CALL_MS))
            .then(text => { attempt.pauseMs = pauseAfter(text, pauseMs); return text; })
            .catch(() => null);
          early = attempt;
        };
        recording.onerror = () => failCapture("Die Mikrofonaufnahme ist fehlgeschlagen.");
        recording.onstop = async () => {
          if (!active()) return;
          if (timer.current) clearTimeout(timer.current);
          timer.current = null;
          // Jetzt festhalten: Die nächste Aufnahme setzt beides zurück.
          const prepared = early?.spokenUntil === speech.lastSpeechAt ? early : null;
          const hear = async (blob: Blob, quick = false) => {
            const text = prepared && (quick || !prepared.quick) ? await prepared.text : null;
            return text ?? (active() ? await understand(blob, quick, active, spoken.spokenMs <= SHORT_CALL_MS) : "");
          };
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
          if (nextMode === "wake") noiseFloor = speech.noiseFloor;
          // Ohne Anrede, Freigabe oder laufende Antwort zählt nur, was lang genug für „Hey James“ ist.
          const waiting = onlyWaiting();
          if (nextMode === "wake" && (speech.detected === false || (waiting && speech.spokenMs < MIN_WAKE_SPEECH_MS)
            || (responsePending() && speech.spokenMs > COMMAND_MAX_MS))) {
            if (Date.now() >= armedUntil.current && !wakePending.current) armedUntil.current = 0;
            setStatus(armedUntil.current ? `„${heyRef.current}“ erkannt – bitte sprechen` : (localStt ? `Sag „${heyRef.current}“ …` : `Sag „${heyRef.current}“ … (Erkennung bei OpenAI)`));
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
              // Beim Warten erst die leichte Erkennung; klingt es nach „Hey James“, dieselbe Aufnahme genau.
              const quick = waiting && Date.now() >= armedUntil.current;
              const text = await hear(blob, quick);
              if (!active()) return;
              if (heardEcho) {
                if (safeDuringPlayback(text)) await handleSpoken(text, true);
                return;
              }
              // Es zählt, wann du zu sprechen begonnen hast, nicht wann die Aufnahme lief.
              const spokenFrom = captureStart + Math.max(0, (spoken.firstSpeechAt ?? meterStart) - meterStart);
              const result = interpretWake(text, armedUntil.current, Date.now(), spokenFrom);
              armedUntil.current = result.armedUntil;
              // Offene Freigabe oder laufende Antwort: „ja“, „nein“ und „Stopp“ zählen auch ohne „Hey James“.
              const said = result.command || (confirmPending() || responsePending() ? text : "");
              const outcome = said ? await handleSpoken(said, heardEcho) : "";
              if (!active()) return;
              if (outcome) setStatus(outcome);
              else setStatus(armedUntil.current ? `„${heyRef.current}“ erkannt – bitte sprechen`
                : text ? `Gehört: „${text.slice(0, 60)}“ – sag „${heyRef.current}“` : `Sag „${heyRef.current}“ …`);
            }).catch(e => { if (active()) setError(String(e)); }).finally(() => { wakePending.current--; });
            return;
          }
          setPhase("transcribing");
          setStatus("Aufnahme wird transkribiert …");
          try {
            const blob = new Blob(chunks, { type: recording.mimeType || "audio/webm" });
            if (!blob.size) throw new Error("Keine Audiodaten aufgenommen.");
            const text = await hear(blob);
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
        // Beim Warten auf „Hey James“ reicht die leichte Erkennung; ein Auftrag braucht die genaue.
        if (localStt && (nextMode !== "wake" || armedUntil.current)) warmStt();
        setPhase("recording");
        if (nextMode === "clap") setStatus("Klatschen erkannt · jetzt sprechen");
        else if (nextMode === "once") setStatus("Ich höre zu … eine Sprechpause oder ein Klick beendet die Aufnahme.");
        else if (!armedUntil.current) setStatus(previous => previous.startsWith("Gehört:") ? previous : localStt ? `Sag „${heyRef.current}“ …` : `Sag „${heyRef.current}“ … (Erkennung bei OpenAI)`);
        const stopRecording = () => { if (active() && recording.state === "recording") recording.stop(); };
        const firstWindow = nextMode === "wake" ? 6000 : 15000;
        const closeWindow = (mayWait: boolean) => {
          if (mayWait && spoken.maybeStarting) { timer.current = setTimeout(() => closeWindow(false), ONSET_GRACE_MS); return; }
          // A command may extend past the listening window. Finish at the
          // next speech pause, with a hard limit for continuous background noise.
          if (spoken.detected) timer.current = setTimeout(stopRecording, MAX_RECORDING_MS - firstWindow);
          else stopRecording();
        };
        timer.current = setTimeout(() => closeWindow(true), firstWindow);
      };
      if (nextMode === "clap") { waitingForClap = true; setPhase("idle"); setStatus("Bereit · zweimal kurz klatschen"); }
      else cycle();
    } catch (e) {
      failCapture(microphoneError(e));
    }
  }
  function finishRecording() {
    if (recorder.current?.state === "recording") recorder.current.stop();
    else stop();
  }
  /** `quick`: leichtere Erkennung, nur zum Erkennen von „Hey James“. */
  async function recognize(blob: Blob, quick = false): Promise<string> {
    if (useStore.getState().settings.transcription_model === LOCAL_TRANSCRIPTION) return (await transcribeLocally(blob, quick)).trim();
    const backend = await getBackend();
    return (await backend.transcribeAudio(await encode(blob), blob.type)).trim();
  }
  /** Mit `quick` erst die leichte Erkennung; klingt es nach „Hey James“, dieselbe Aufnahme genau. */
  async function understand(blob: Blob, quick: boolean, wanted: () => boolean, short = false): Promise<string> {
    const text = await recognize(blob, quick);
    return quick && text && (short || mightBeWake(text)) && wanted() ? recognize(blob) : text;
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
    else { autoListeningPaused.current = true; stop(); }
  }, [micToggle]);

  // „Hey James“ startet von selbst, wenn es eingeschaltet ist und die Erkennung auf diesem PC läuft.
  // Mit Erkennung bei OpenAI bleibt der Start ausdrücklich, weil dann Aufnahmen den PC verlassen.
  // Ist nur Klatschen eingeschaltet, startet der Klatschmodus von selbst; zusammen mit „Hey James“ zählt Klatschen nur mit der Einstellung dafür.
  const autoMode = micEnabled && recognitionAvailable && localStt ? (wakeEnabled ? "wake" : clapEnabled ? "clap" : null) : null;
  useEffect(() => {
    if (!autoMode || suspended || busy || mode !== "off" || autoListeningPaused.current) return;
    const timer = setTimeout(() => { if (current.current === "off") void beginRef.current(autoMode); }, 900);
    return () => clearTimeout(timer);
  }, [autoMode, suspended, busy, mode]);

  // Beim Zuhören im Hintergrund bleibt die Erkennung geladen, damit „Hey James“ sofort reagiert.
  const listening = localStt && phase !== "opening" && (mode === "wake" || mode === "clap");
  useEffect(() => {
    // Bei ausstehender oder verweigerter Mikrofonfreigabe kein Modell laden.
    if (!listening || !stream.current) return;
    keepSttLoaded(true);
    return () => keepSttLoaded(false);
  }, [listening]);

  const toggleWake = () => {
    if (mode === "wake") { autoListeningPaused.current = true; stop(); }
    else { autoListeningPaused.current = false; void begin("wake"); }
  };
  const showMenu = menuOpen && !suspended;
  // Beim Hintergrund-Zuhören keine Zeile unter der Eingabe: Das Eingabefeld sagt schon „Sag ‚Hey James‘ …“.
  const quietStatus = status.startsWith("Sag „Hey ") ? "" : status;
  const showMeter = phase === "recording" && mode === "once";
  if (!showMenu && mode !== "once" && !error && !quietStatus) return null;
  return <div className="voice-area">
    {showMenu && <div className="voice-buttons">
      {recognitionAvailable && wakeEnabled && <button type="button" className="chip" aria-pressed={mode === "wake"} onClick={toggleWake}
        disabled={mode === "clap" || mode === "once" || (mode === "off" && busy)}>{mode === "wake" ? `${hey} beenden` : `„${hey}“ starten`}</button>}
      {mode === "wake" && combined && <small>Doppelklatschen aktiv</small>}
      {recognitionAvailable && clapEnabled && !(mode === "wake" && combined) && <button type="button" className="chip" aria-pressed={mode === "clap"} onClick={() => { if (mode === "clap") { autoListeningPaused.current = true; stop(); } else { autoListeningPaused.current = false; void begin("clap"); } }}
        disabled={(mode !== "off" && mode !== "clap") || (mode === "off" && busy)}>{mode === "clap" ? "Klatschmodus beenden" : "Doppelklatschen starten"}</button>}
    </div>}
    {mode === "once" && <button type="button" className="chip" onClick={stop}>Aufnahme verwerfen</button>}
    {showMeter && <meter className="mic-meter" min={0} max={1} value={level} aria-label="Mikrofonpegel" />}
    {(quietStatus || error) && <small role={error ? "alert" : "status"}>{error || quietStatus}</small>}
  </div>;
}
