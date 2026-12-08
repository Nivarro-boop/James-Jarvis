import { Boxes, Brain, CircleUserRound, Plus, Settings2 } from "lucide-react";
import { getBackend } from "./backend";
import type { SettingsSection } from "./Settings";
import { useStore } from "./store";

export function BrandMark() {
  return <span className="brand-mark" aria-hidden="true"><i /><i /><i /></span>;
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
};

/** Schmale Leiste: neues Gespräch, Modelle, Konto und Einstellungen. Verlauf und Money Engine liegen im Menü „Mehr“. */
export function Navigation({ live, onSettings, onModels, onMemory }: Props) {
  const ready = useStore(s => s.ready && !!s.settings.setup_done);
  const blocked = !ready || live;
  return <aside className="sidebar rail">
    <div className="wordmark" data-tauri-drag-region title="James"><BrandMark /></div>
    <nav className="navigation" aria-label="Hauptnavigation">
      <button className="new-chat" type="button" title="Neues Gespräch (Strg+N)" aria-label="Neues Gespräch" disabled={blocked}
        onClick={() => { useStore.getState().focusPanel(null); void useStore.getState().clearHistory(); }}><Plus /></button>
    </nav>
    <div className="navigation sidebar-bottom">
      <button type="button" onClick={onModels} disabled={!ready || live} title="Modelle: lokale KI laden und wechseln" aria-label="Modelle"><Boxes /></button>
      <button type="button" onClick={onMemory} disabled={!ready || live} title="Gedächtnis: was James über dich weiß" aria-label="Gedächtnis"><Brain /></button>
      <button type="button" onClick={() => onSettings("account")} disabled={!ready || live} title="Konto und Abgleich" aria-label="Konto"><CircleUserRound /></button>
      <button type="button" onClick={() => onSettings("general")} title="Einstellungen (Strg+,)" aria-label="Einstellungen"><Settings2 /></button>
    </div>
  </aside>;
}
