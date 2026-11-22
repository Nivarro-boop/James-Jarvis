import { useEffect, useState } from "react";
import { BriefcaseBusiness, ChevronRight, Clock3, GraduationCap, History, Plug, Plus, Settings2 } from "lucide-react";
import { getBackend, isDesktop, isNative, type ConversationInfo } from "./backend";
import type { SettingsSection } from "./Settings";
import { useStore } from "./store";
import { UsageBadge } from "./LocalUsage";

const providers: Record<string, string> = {
  mock: "Demo ohne KI", chatgpt: "ChatGPT", openai: "OpenAI", anthropic: "Anthropic", gemini: "Gemini",
  ollama: "Ollama", lmstudio: "LM Studio",
};

export function BrandMark() {
  return <span className="brand-mark" aria-hidden="true"><i /><i /><i /></span>;
}

type Props = {
  live: boolean;
  historyOpen: boolean;
  onHistory: () => void;
  onSettings: (section: SettingsSection) => void;
};

export function Navigation({ live, historyOpen, onHistory, onSettings }: Props) {
  const ready = useStore(s => s.ready && !!s.settings.setup_done);
  const busy = useStore(s => s.submitting || s.state === "thinking");
  const settings = useStore(s => s.settings);
  const version = useStore(s => s.conversationVersion);
  const focused = useStore(s => s.focusedPanel);
  const [recent, setRecent] = useState<ConversationInfo[]>([]);
  const saving = ready && settings.save_history !== false;
  useEffect(() => {
    if (!saving || busy || historyOpen) return;
    let active = true;
    void getBackend().then(b => b.listConversations()).then(rows => {
      if (active) setRecent(rows.slice(0, 6));
    }).catch(() => { if (active) setRecent([]); });
    return () => { active = false; };
  }, [saving, busy, historyOpen, version]);

  const blocked = !ready || busy || live;
  const openRecent = (id: number) => {
    void useStore.getState().openConversation(id).catch(error => useStore.setState({ error: String(error) }));
  };
  const connectors = (settings.connectors ?? []).filter((c: { enabled?: boolean }) => c.enabled !== false).length;
  return <aside className="sidebar">
    <div className="wordmark" data-tauri-drag-region><BrandMark /><span data-tauri-drag-region>James</span></div>
    <nav className="navigation" aria-label="Hauptnavigation">
      <button className="new-chat" type="button" title="Neues Gespräch (Strg+N)" aria-label="Neues Gespräch" disabled={blocked}
        onClick={() => { useStore.getState().focusPanel(null); void useStore.getState().clearHistory(); }}><Plus /><span>Neues Gespräch</span></button>
      <button type="button" disabled={!ready} aria-current={historyOpen ? "page" : undefined} title="Verlauf (Strg+H)" aria-label="Verlauf" onClick={onHistory}>
        <History /><span>Verlauf</span></button>
      {settings.tool_permissions?.business !== false && <button type="button" disabled={!ready || live}
        aria-current={focused === "earning_research" ? "page" : undefined} title="Bezahlte Aufträge" aria-label="Bezahlte Aufträge"
        onClick={() => void useStore.getState().showResearch()}><BriefcaseBusiness /><span>Aufträge</span></button>}
      {(isNative || !isDesktop) && settings.tool_permissions?.notes !== false && <button type="button" disabled={!ready || live}
        aria-current={focused === "flashcards" ? "page" : undefined} title="Fällige Lernkarten abfragen" aria-label="Lernen"
        onClick={() => void useStore.getState().showFlashcards()}><GraduationCap /><span>Lernen</span></button>}
      <button type="button" title="Apps und Dienste verbinden" aria-label="Verbindungen" onClick={() => onSettings("connections")}>
        <Plug /><span>Verbindungen{connectors ? ` · ${connectors}` : ""}</span></button>
    </nav>
    {saving && recent.length > 0 && <nav className="recent-chats" aria-label="Letzte Gespräche">
      <h2>Zuletzt</h2>
      {recent.map(row => <button type="button" key={row.id} title={row.title} disabled={blocked} onClick={() => openRecent(row.id)}>
        <Clock3 /><span>{row.title}</span></button>)}
    </nav>}
    <div className="navigation sidebar-bottom">
      {ready && <UsageBadge onOpen={() => onSettings("usage")} />}
      <button type="button" onClick={() => onSettings("general")} title="Einstellungen (Strg+,)" aria-label="Einstellungen"><Settings2 /><span>Einstellungen</span></button>
      <button type="button" className="provider" onClick={() => onSettings("general")} title="KI-Anbieter auswählen" aria-label="KI-Anbieter auswählen">
        <span className="provider-symbol" aria-hidden="true">J</span>
        <span className="provider-info"><small>KI-Anbieter</small><strong>{providers[settings.provider] ?? "Einrichten"}</strong></span><ChevronRight />
      </button>
    </div>
  </aside>;
}
