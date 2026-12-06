import { History, Plus, Settings2, Wallet } from "lucide-react";
import { getBackend } from "./backend";
import type { SettingsSection } from "./Settings";
import { useStore } from "./store";

export function BrandMark() {
  return <span className="brand-mark" aria-hidden="true"><i /><i /><i /></span>;
}

/** Öffnet die Money Engine mit ihrem aktuellen Stand (Seitenleiste und Sprachbefehl). */
export function openMoneyEngine(): void {
  void getBackend()
    .then(b => b.moneyEngine({ action: "status" }))
    .then(status => { useStore.setState({ moneyEngine: status }); useStore.getState().openPanel("money_engine", "Money Engine", status); })
    .catch(e => useStore.setState({ error: String(e) }));
}

type Props = {
  live: boolean;
  historyOpen: boolean;
  onHistory: () => void;
  onSettings: (section: SettingsSection) => void;
};

/** Schmale Leiste: neues Gespräch, Verlauf, Einstellungen. Alles Weitere erreicht man im Gespräch oder in den Einstellungen. */
export function Navigation({ live, historyOpen, onHistory, onSettings }: Props) {
  const ready = useStore(s => s.ready && !!s.settings.setup_done);
  const busy = useStore(s => s.submitting || s.state === "thinking");
  const blocked = !ready || busy || live;
  return <aside className="sidebar rail">
    <div className="wordmark" data-tauri-drag-region title="James"><BrandMark /></div>
    <nav className="navigation" aria-label="Hauptnavigation">
      <button className="new-chat" type="button" title="Neues Gespräch (Strg+N)" aria-label="Neues Gespräch" disabled={blocked}
        onClick={() => { useStore.getState().focusPanel(null); void useStore.getState().clearHistory(); }}><Plus /></button>
      <button type="button" disabled={!ready} aria-current={historyOpen ? "page" : undefined} title="Verlauf (Strg+H)" aria-label="Verlauf" onClick={onHistory}>
        <History /></button>
      <button type="button" disabled={!ready} title="Money Engine" aria-label="Money Engine" onClick={openMoneyEngine}><Wallet /></button>
    </nav>
    <div className="navigation sidebar-bottom">
      <button type="button" onClick={() => onSettings("general")} title="Einstellungen (Strg+,)" aria-label="Einstellungen"><Settings2 /></button>
    </div>
  </aside>;
}
