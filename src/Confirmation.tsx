import { useEffect, useRef, useState } from "react";
import type { Confirm } from "./types";
import { Mic } from "lucide-react";
import { useStore } from "./store";

export function Confirmation({ request }: { request: Confirm }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [working, setWorking] = useState(false);
  const listening = useStore(s => s.captureMode !== "off");
  const canPause = useStore(s => !!s.endurance && s.settings.save_history !== false);
  const canSpeak = useStore(s => !!s.settings.mic_enabled);
  useEffect(() => {
    // Keep the element: React clears the ref before this cleanup runs, and an
    // open modal dialog would block the focus from returning to the page.
    const element = dialog.current;
    const previous = document.activeElement as HTMLElement | null;
    if (element && !element.open) element.showModal();
    return () => {
      if (element?.open) element.close();
      if (previous?.isConnected) previous.focus();
    };
  }, []);
  const answer = async (approved: boolean) => {
    if (working) return;
    setWorking(true);
    try { await useStore.getState().answerConfirm(request.id, approved); }
    finally { setWorking(false); }
  };
  return <dialog ref={dialog} className="confirmation-dialog" aria-labelledby="confirmation-title" onCancel={e => { e.preventDefault(); void answer(false); }}>
    <span className="eyebrow">DEINE FREIGABE</span>
    <h2 id="confirmation-title">{request.title}</h2>
    <p>Prüfe die Angaben. Freigaben gelten nur für diese Aktion und laufen nach zwei Minuten ab.</p>
    <pre className="confirm-details">{request.detail}</pre>
    <p className="confirm-voice">{request.voice
      ? (listening ? "Ich höre zu: Sag „Ja“ oder „Nein“." : "Du kannst auch „Ja“ oder „Nein“ sagen.")
      : "Diese Aktion bestätigst du aus Sicherheitsgründen per Klick."}</p>
    <div className="confirm-btns">
      {request.voice && canSpeak && !listening && <button type="button" className="confirm-mic" disabled={working} onClick={() => useStore.getState().toggleMic()}><Mic />Antwort sprechen</button>}
      {canPause && <button type="button" disabled={working} onClick={() => void useStore.getState().cancel()}>Auftrag pausieren</button>}
      <button autoFocus disabled={working} onClick={() => void answer(false)}>Ablehnen</button>
      <button className="primary" disabled={working} onClick={() => void answer(true)}>Einmal erlauben</button>
    </div>
  </dialog>;
}
