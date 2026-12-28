import { useEffect, useRef, useState } from "react";
import type { Confirm } from "./types";
import { Mic } from "lucide-react";
import { setAutoMode, useStore } from "./store";
import { Button } from "@/components/ui/button";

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
  const answer = async (approved: boolean, always = false) => {
    if (working) return;
    setWorking(true);
    try {
      await useStore.getState().answerConfirm(request.id, approved);
      // Ab der nächsten Aktion: Selbstständig-Modus. Folgenreiches fragt James weiterhin.
      if (always) await setAutoMode(true);
    }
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
      {canPause && <Button disabled={working} onClick={() => void useStore.getState().cancel()}>Auftrag pausieren</Button>}
      {request.voice && canSpeak && !listening && <Button className="confirm-mic" disabled={working} onClick={() => useStore.getState().toggleMic()}><Mic />Antwort sprechen</Button>}
      <Button autoFocus disabled={working} onClick={() => void answer(false)}>Ablehnen</Button>
      {request.voice && <Button disabled={working} onClick={() => void answer(true, true)} title="Selbstständig-Modus: James fragt danach nur noch bei Löschen, Senden, Herunterfahren, PowerShell, verbundenen Apps und vor Klicks und Eingaben im James-Browser. Ausschalten unter Einstellungen → Erweitert.">Nicht mehr fragen</Button>}
      <Button className="primary" disabled={working} onClick={() => void answer(true)}>Einmal erlauben</Button>
    </div>
  </dialog>;
}
