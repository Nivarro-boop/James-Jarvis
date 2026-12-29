import { useEffect, useState } from "react";
import { AssistantName } from "./AssistantName";
import { Boxes, Brain, CircleUserRound, GraduationCap, History, Settings2, SquarePen } from "lucide-react";
import { getBackend, type ConversationInfo } from "./backend";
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
  /** Bereich, der gerade als Fenster offen ist. */
  current: string | null;
  onSettings: (section: SettingsSection) => void;
  onModels: () => void;
  onMemory: () => void;
  onLearn: () => void;
  onHistory: () => void;
};

const RECENT = 8;

/** Die letzten Gespräche; neu geladen, sobald eine Antwort fertig ist oder das Gespräch wechselt. */
function RecentChats({ live, current, onHistory }: { live: boolean; current: string | null; onHistory: () => void }) {
  const saving = useStore(s => s.settings.save_history !== false);
  const answering = useStore(s => s.submitting || s.state === "thinking");
  const version = useStore(s => s.conversationVersion);
  const [list, setList] = useState<ConversationInfo[]>([]);
  useEffect(() => {
    if (answering || !saving) return;
    let active = true;
    // Die Liste ist eine Abkürzung; Fehler zeigt das Verlaufsfenster.
    void getBackend().then(b => b.listConversations()).then(rows => { if (active) setList(rows); }).catch(() => {});
    return () => { active = false; };
    // `current`: Im Verlaufsfenster können Gespräche gelöscht worden sein.
  }, [answering, saving, version, current]);
  if (!saving || list.length === 0) return null;
  const open = (id: number) => void useStore.getState().openConversation(id).catch(e => useStore.setState({ error: String(e) }));
  return <section className="recent-chats" aria-labelledby="recent-title">
    <h2 id="recent-title">Zuletzt</h2>
    {list.slice(0, RECENT).map(chat => <button type="button" key={chat.id} title={chat.title} disabled={live || answering} onClick={() => open(chat.id)}>{chat.title}</button>)}
    {list.length > RECENT && <button type="button" className="all-chats" onClick={onHistory}>Alle {list.length} anzeigen</button>}
  </section>;
}

/** Leiste: neues Gespräch, letzte Gespräche und Bereiche. In schmalen Fenstern bleiben nur die Symbole. */
export function Navigation({ live, current, onSettings, onModels, onMemory, onLearn, onHistory }: Props) {
  const ready = useStore(s => s.ready && !!s.settings.setup_done);
  const page = (name: string) => current === name ? "page" as const : undefined;
  return <aside className="sidebar">
    <div className="wordmark" data-tauri-drag-region><BrandMark /><span><AssistantName /></span></div>
    <div className="navigation">
      <Button className="start-chat" disabled={!ready || live} title="Neues Gespräch (Strg+N)" aria-label="Neues Gespräch"
        onClick={() => { useStore.getState().focusPanel(null); void useStore.getState().clearHistory(); }}><SquarePen /><span>Neues Gespräch</span></Button>
    </div>
    {ready && <RecentChats live={live} current={current} onHistory={onHistory} />}
    <nav className="navigation sidebar-bottom" aria-label="Hauptnavigation">
      <Button onClick={onHistory} disabled={!ready || live} aria-current={page("history")} title="Gespeicherte Gespräche (Strg+H)" aria-label="Verlauf"><History /><span>Verlauf</span></Button>
      <Button onClick={onLearn} disabled={!ready || live} title="Lernen: erklären lassen, Quiz, Lernkarten und Schwächen" aria-label="Lernen"><GraduationCap /><span>Lernen</span></Button>
      <Button onClick={onModels} disabled={!ready || live} aria-current={page("models")} title="Modelle: auf diesem PC, ChatGPT oder API-Schlüssel" aria-label="Modelle"><Boxes /><span>Modelle</span></Button>
      <Button onClick={onMemory} disabled={!ready || live} aria-current={page("memory")} title="Gedächtnis: was James über dich weiß" aria-label="Gedächtnis"><Brain /><span>Gedächtnis</span></Button>
      {ready && !live && <PhoneButton />}
      <Button onClick={() => onSettings("account")} disabled={!ready || live} aria-current={page("account")} title="Konto und Abgleich" aria-label="Konto"><CircleUserRound /><span>Konto</span></Button>
      <Button onClick={() => onSettings("general")} aria-current={page("general")} title="Einstellungen (Strg+,)" aria-label="Einstellungen"><Settings2 /><span>Einstellungen</span></Button>
    </nav>
  </aside>;
}
