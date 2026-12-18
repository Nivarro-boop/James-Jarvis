import { Boxes, Brain, CircleUserRound, GraduationCap, Settings2 } from "lucide-react";
import { getBackend } from "./backend";
import { PhoneButton } from "./PhoneTickets";
import type { SettingsSection } from "./Settings";
import { useStore } from "./store";
import { Button } from "@/components/ui/button";

export function BrandMark() {
  return <img className="brand-mark" src="/james.svg" alt="" draggable={false} />;
}

/** Öffnet die Money Engine mit ihrem aktuellen Stand (Menü „Mehr“ und Sprachbefehl). */
export function openMoneyEngine(): void {
  void getBackend()
    .then(b => b.moneyEngine({ action: "status" }))
    .then(status => { useStore.setState({ moneyEngine: status }); useStore.getState().openPanel("money_engine", "Money Engine", status); })
    .catch(e => useStore.setState({ error: String(e) }));
}

type Props = {
  live: boolean;
  onSettings: (section: SettingsSection) => void;
  onModels: () => void;
  onMemory: () => void;
  onLearn: () => void;
};

/** Schmale Leiste: Lernen, Modelle, Gedächtnis, Konto und Einstellungen. Neues Gespräch: Knopf im Gespräch oder Strg+N. Verlauf und Money Engine liegen im Menü „Mehr“. */
export function Navigation({ live, onSettings, onModels, onMemory, onLearn }: Props) {
  const ready = useStore(s => s.ready && !!s.settings.setup_done);
  return <aside className="sidebar rail">
    <div className="wordmark" data-tauri-drag-region title="James"><BrandMark /></div>
    <div className="navigation" />
    <nav className="navigation sidebar-bottom" aria-label="Hauptnavigation">
      {ready && !live && <PhoneButton />}
      <Button onClick={onLearn} disabled={!ready || live} title="Lernen: erklären lassen, Quiz, Lernkarten und Schwächen" aria-label="Lernen"><GraduationCap /></Button>
      <Button onClick={onModels} disabled={!ready || live} title="Modelle: auf diesem PC, ChatGPT oder API-Schlüssel" aria-label="Modelle"><Boxes /></Button>
      <Button onClick={onMemory} disabled={!ready || live} title="Gedächtnis: was James über dich weiß" aria-label="Gedächtnis"><Brain /></Button>
      <Button onClick={() => onSettings("account")} disabled={!ready || live} title="Konto und Abgleich" aria-label="Konto"><CircleUserRound /></Button>
      <Button onClick={() => onSettings("general")} title="Einstellungen (Strg+,)" aria-label="Einstellungen"><Settings2 /></Button>
    </nav>
  </aside>;
}
