import { useEffect, useRef, useState } from "react";
import { getBackend } from "./backend";
import { stopReading } from "./store";

type LiveSession = {
  peer: RTCPeerConnection;
  channel: RTCDataChannel;
  audio: HTMLAudioElement;
  mic?: MediaStream;
  timer?: ReturnType<typeof setTimeout>;
  closing: boolean;
};

async function gatherIce(peer: RTCPeerConnection): Promise<void> {
  if (peer.iceGatheringState === "complete") return;
  await new Promise<void>((resolve, reject) => {
    const done = (error?: string) => {
      clearTimeout(timer);
      peer.removeEventListener("icegatheringstatechange", change);
      if (error) reject(new Error(error));
      else resolve();
    };
    const change = () => { if (peer.iceGatheringState === "complete") done(); };
    const timer = setTimeout(() => done("Die Audio-Verbindung hat zu lange gebraucht."), 8_000);
    peer.addEventListener("icegatheringstatechange", change);
  });
}

export function LiveVoice({ available, suspended, onActive }: {
  available: boolean;
  suspended: boolean;
  onActive: (active: boolean) => void;
}) {
  const current = useRef<LiveSession | null>(null);
  const [phase, setPhase] = useState<"off" | "connecting" | "live" | "closing">("off");
  const [error, setError] = useState("");
  const [captions, setCaptions] = useState({ user: "", james: "" });
  const [muted, setMuted] = useState(false);
  const [autoplayBlocked, setAutoplayBlocked] = useState(false);

  function release(session: LiveSession, message = "") {
    if (current.current !== session) return;
    current.current = null;
    clearTimeout(session.timer);
    session.mic?.getTracks().forEach(track => track.stop());
    session.audio.pause();
    session.audio.srcObject = null;
    session.channel.close();
    session.peer.close();
    onActive(false);
    setPhase("off");
    if (message) setError(message);
  }

  function end() {
    const session = current.current;
    if (!session || session.closing) return;
    if (session.channel.readyState !== "open") { release(session); return; }
    session.closing = true;
    session.mic?.getTracks().forEach(track => track.stop());
    session.audio.pause();
    clearTimeout(session.timer);
    setPhase("closing");
    try {
      session.channel.send(JSON.stringify({ type: "session.close" }));
      session.timer = setTimeout(() => release(session), 1800);
    } catch { release(session); }
  }

  useEffect(() => {
    const onVisibility = () => { if (document.hidden) end(); };
    const onKey = (event: KeyboardEvent) => { if (event.key === "Escape" && current.current) end(); };
    // Die Eingabeleiste beendet Live über dieses Ereignis („Tippen“ und „Beenden“).
    const onEndRequest = () => { if (current.current) end(); };
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("keydown", onKey);
    window.addEventListener("james:live-end", onEndRequest);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("james:live-end", onEndRequest);
      if (current.current) release(current.current);
    };
  }, []);

  useEffect(() => { if (suspended || !available) end(); }, [suspended, available]);

  async function start() {
    if (current.current || suspended || !available) return;
    setError("");
    setMuted(false);
    setAutoplayBlocked(false);
    if (!navigator.mediaDevices?.getUserMedia || typeof RTCPeerConnection === "undefined") {
      setError("Dieses Fenster unterstützt kein Live-Audio.");
      return;
    }
    let session: LiveSession | undefined;
    try {
      const peer = new RTCPeerConnection();
      let channel: RTCDataChannel;
      try { channel = peer.createDataChannel("oai-events"); }
      catch (e) { peer.close(); throw e; }
      const live: LiveSession = { peer, channel, audio: new Audio(), closing: false };
      session = live;
      current.current = live;
      const connected = () => current.current === live;
      setCaptions({ user: "", james: "" });
      setPhase("connecting");
      onActive(true);
      stopReading();

      peer.ontrack = ({ track, streams }) => {
        if (!connected() || live.closing) return;
        live.audio.srcObject = streams[0] ?? new MediaStream([track]);
        void live.audio.play().catch(() => { if (connected() && !live.closing) setAutoplayBlocked(true); });
      };
      peer.onconnectionstatechange = () => {
        if (peer.connectionState === "failed") release(live, "Die Live-Verbindung wurde unterbrochen.");
      };
      channel.onclose = () => release(live, live.closing ? "" : "Die Live-Verbindung wurde getrennt.");
      channel.onmessage = ({ data }) => {
        if (!connected() || typeof data !== "string" || data.length > 64_000) return;
        let event;
        try { event = JSON.parse(data); } catch { return; }
        if (!event || typeof event !== "object") return;
        if (event.type === "session.closed") {
          release(live, !live.closing && event.reason === "connection_lost" ? "Die Live-Verbindung wurde unterbrochen." : "");
          return;
        }
        if (live.closing) return;
        if (event.type === "session.started") {
          clearTimeout(live.timer);
          setPhase("live");
        } else if (event.type === "error") {
          const message = typeof event.error?.message === "string" ? event.error.message.slice(0, 280) : "";
          setError(message || "Der Live-Dienst meldet einen Fehler.");
        } else if (typeof event.delta === "string") {
          const speaker = event.type === "session.input_transcript.delta" ? "user"
            : event.type === "session.output_transcript.delta" ? "james" : null;
          if (speaker) setCaptions(old => ({ ...old, [speaker]: (old[speaker] + event.delta).slice(-800) }));
        }
      };

      const mic = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } });
      if (!connected() || live.closing) { mic.getTracks().forEach(track => track.stop()); return; }
      live.mic = mic;
      for (const track of mic.getAudioTracks()) {
        track.onended = () => release(live, "Das Mikrofon wurde getrennt.");
        peer.addTrack(track, mic);
      }
      live.timer = setTimeout(() => release(live, "James Live hat zu lange gebraucht. Bitte erneut versuchen."), 30_000);
      await peer.setLocalDescription(await peer.createOffer());
      await gatherIce(peer);
      if (!connected() || live.closing) return;
      const offer = peer.localDescription?.sdp;
      if (!offer) throw new Error("Die Audio-Verbindung konnte nicht vorbereitet werden.");
      const backend = await getBackend();
      if (!connected() || live.closing) return;
      const answer = await backend.startLive(offer);
      if (!connected() || live.closing) return;
      await peer.setRemoteDescription({ type: "answer", sdp: answer });
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      if (session) release(session, message);
      else setError(message);
    }
  }

  return <section className="live-voice" aria-label="James Live">
    <button type="button" className="chip live-toggle" disabled={phase === "closing" || (phase === "off" && (!available || suspended))}
      onClick={() => phase === "off" ? void start() : end()}>
      {phase === "off" ? "James Live starten" : phase === "closing" ? "Live wird beendet …" : "James Live beenden"}
    </button>
    {phase === "off" && !error && <small>GPT-Live-1.1 · Mikrofon an OpenAI · kostenpflichtig über die API</small>}
    {phase === "connecting" && <p role="status">Live-Verbindung wird aufgebaut …</p>}
    {phase === "live" && <>
      <button type="button" className="chip" onClick={() => {
        const stream = current.current?.mic;
        if (!stream) return;
        for (const track of stream.getAudioTracks()) track.enabled = muted;
        setMuted(!muted);
      }}>{muted ? "Mikrofon einschalten" : "Stummschalten"}</button>
      <p role="status">{muted ? "Live · Mikrofon stumm. Die Sitzung läuft weiter." : "Live · Du kannst James jederzeit unterbrechen."}</p>
    </>}
    {autoplayBlocked && phase === "live" && <button type="button" className="chip" onClick={() => {
      void current.current?.audio.play().then(() => setAutoplayBlocked(false)).catch(() => setError("Audioausgabe konnte nicht gestartet werden."));
    }}>Live-Audio abspielen</button>}
    {error && <p role="alert">{error}</p>}
    {(captions.user || captions.james) && <details><summary>Live-Transkript</summary>
      {captions.user && <p><strong>Du</strong> {captions.user}</p>}
      {captions.james && <p><strong>James</strong> {captions.james}</p>}
    </details>}
  </section>;
}
