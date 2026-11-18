import { useEffect, useRef, useState } from "react";
import { getBackend, type MemoryEntry } from "./backend";
import { setupProblems, verifyAndSaveKey } from "./setupLogic";
import { sortVoices, speakText, speechText, spokenForm, voiceGender } from "./speech";
import { piperDownload, piperRemove, piperStored, piperSynthesize, piperVoice } from "./piperVoice";
import { permissionGroups, permissionsFrom } from "./security";
import { useStore } from "./store";

type Props = { settings: any; onSaved: (settings: any) => void; onClose: () => void };
type Section = "account" | "voice" | "desktop" | "services" | "security" | "review";
type Model = { slug: string; display_name: string };
const names: Record<string, string> = { openai: "OpenAI", anthropic: "Anthropic", gemini: "Gemini" };
const defaults = { ollama: "qwen2.5:7b", openai: "gpt-6-luna", anthropic: "claude-sonnet-5-5", gemini: "gemini-2.5-flash", chatgpt: "" };
const keyPages: Record<string, string> = {
  openai: "https://platform.openai.com/api-keys",
  anthropic: "https://platform.claude.com/settings/keys",
  gemini: "https://aistudio.google.com/app/apikey",
};
const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);

export function Settings({ settings, onSaved, onClose }: Props) {
  const dialog = useRef<HTMLElement>(null);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    dialog.current?.focus();
    return () => previous?.focus();
  }, []);
  const onboarding = !settings.setup_done;
  const [voices, setVoices] = useState<SpeechSynthesisVoice[]>([]);
  useEffect(() => {
    if (typeof speechSynthesis === "undefined") return;
    const refreshVoices = () => setVoices(sortVoices(speechSynthesis.getVoices()));
    refreshVoices();
    speechSynthesis.addEventListener("voiceschanged", refreshVoices);
    return () => { speechSynthesis.removeEventListener("voiceschanged", refreshVoices); speechSynthesis.cancel(); };
  }, []);
  const [draft, setDraft] = useState({ ...settings, tool_permissions: permissionsFrom(settings.tool_permissions), models: { ...defaults, ...settings.models } });
  const [section, setSection] = useState<Section>("account");
  const [showProviders, setShowProviders] = useState(!onboarding || settings.provider !== "chatgpt");
  const [keys, setKeys] = useState<Record<string, string>>({});
  const [connected, setConnected] = useState<Record<string, boolean>>(useStore.getState().secrets);
  const [models, setModels] = useState<Model[]>([]);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [working, setWorking] = useState(false);
  // Lokale Stimme: null = wird geprüft, sonst ob das Modell auf dem Rechner liegt.
  const [piperReady, setPiperReady] = useState<boolean | null>(null);
  const [piperProgress, setPiperProgress] = useState<number | null>(null);
  const testAudio = useRef<HTMLAudioElement | null>(null);
  const previewGeneration = useRef(0);
  // Gedächtnis: null = noch nicht geladen.
  const [memory, setMemory] = useState<MemoryEntry[] | null>(null);
  const update = (name: string, value: unknown) => { setError(""); setNotice(""); setDraft((s: any) => ({ ...s, [name]: value })); };
  const refresh = async () => { const b = await getBackend(); const boot = await b.bootstrap(); setConnected(boot.secrets ?? {}); useStore.setState({ secrets: boot.secrets ?? {} }); return boot; };
  const loadModels = async () => {
    const backend = await getBackend();
    const list = await backend.chatgptModels();
    setModels(list);
    if (!list.length) throw new Error("Dein Konto hat keine verfügbaren ChatGPT-Modelle geliefert. Bitte prüfe die Freigabe für die Plannutzung und versuche es erneut.");
    setDraft((previous: any) => list.some(m => m.slug === previous.models.chatgpt) ? previous : { ...previous, models: { ...previous.models, chatgpt: list[0].slug } });
    return list;
  };
  useEffect(() => { if (connected.chatgpt) void loadModels().catch(e => setError(messageOf(e))); }, []);
  const act = async (action: () => Promise<void>, success: string) => {
    setWorking(true); setError(""); setNotice("");
    try { await action(); await refresh(); setNotice(success); } catch (e) { await refresh().catch(() => {}); setError(messageOf(e)); } finally { setWorking(false); }
  };
  const finishChatgptLogin = async () => {
    const list = await loadModels();
    if (!onboarding) return;
    const model = list.find(m => m.slug === draft.models.chatgpt) ?? list[0];
    const next = { ...draft, provider: "chatgpt", models: { ...draft.models, chatgpt: model.slug }, setup_done: true };
    if (Object.values(keys).some(key => key.trim()) || setupProblems(next, { ...connected, chatgpt: true }, keys).length) return;
    const backend = await getBackend();
    await backend.saveSettings(next);
    const boot = await refresh();
    onSaved(boot.settings ?? next);
  };
  const setKey = async (provider: string, remove = false) => act(async () => {
    const value = remove ? "" : (keys[provider] ?? "").trim();
    const b = await getBackend();
    if (remove) await b.setSecret(`${provider}_api_key`, "");
    else await verifyAndSaveKey(b, provider, value);
    setKeys(old => ({ ...old, [provider]: "" }));
  }, remove ? "Schlüssel entfernt." : "Schlüssel vom Anbieter akzeptiert und gespeichert. Guthaben und Modellzugriff werden beim Chatten geprüft.");
  const checkStoredKey = (provider: string) => act(async () => {
    const b = await getBackend();
    await b.checkApiKey(provider, "");
  }, "Der Anbieter hat den gespeicherten Schlüssel akzeptiert. Guthaben und Modellzugriff werden beim Chatten geprüft.");
  const openKeyPage = async (provider: string) => {
    try { const b = await getBackend(); await b.openUrl(keyPages[provider]); }
    catch { setError("Die Seite konnte nicht geöffnet werden. Bitte Internetverbindung und Standardbrowser prüfen."); }
  };
  const problems = setupProblems(draft, connected, keys);
  const save = async () => {
    if (problems.length) { setError(problems.join(" ")); setSection(onboarding ? "account" : "review"); return; }
    if (onboarding && draft.provider === "chatgpt" && !models.some(m => m.slug === draft.models.chatgpt)) {
      setError("Bitte lade zuerst die verfügbaren ChatGPT-Modelle erneut.");
      setSection("account");
      return;
    }
    setWorking(true); setError(""); setNotice("");
    try {
      const backend = await getBackend();
      // Text left in a key field is part of the user's Save action, too.
      for (const [provider, value] of Object.entries(keys)) {
        if (value.trim()) {
          try { await verifyAndSaveKey(backend, provider, value); }
          catch (e) { throw new Error(`${names[provider] ?? provider}: ${messageOf(e)}`); }
        }
      }
      const next = { ...draft, setup_done: true };
      await backend.saveSettings(next);
      const boot = await backend.bootstrap();
      useStore.setState({ secrets: boot.secrets ?? {} });
      onSaved(boot.settings ?? next);
    } catch (e) {
      // Keys may already be stored although the settings were rejected.
      await refresh().catch(() => {});
      setError(messageOf(e));
    } finally { setWorking(false); }
  };
  // Onboarding shortcut: start at once with the demo; everything stays changeable later.
  const quickStart = async () => {
    setWorking(true); setError("");
    try {
      const backend = await getBackend();
      const next = { ...draft, provider: "mock", mic_enabled: false, wake_word: false, setup_done: true };
      await backend.saveSettings(next);
      const boot = await backend.bootstrap();
      onSaved(boot.settings ?? next);
    } catch (e) { setError(messageOf(e)); } finally { setWorking(false); }
  };
  const gender = (draft.voice_gender ?? "") as "" | "female" | "male";
  useEffect(() => {
    if (draft.tts_engine !== "piper") return;
    let current = true;
    setPiperReady(null);
    void piperStored(gender).then((stored) => { if (current) setPiperReady(stored); });
    return () => { current = false; };
  }, [draft.tts_engine, gender]);
  const downloadPiper = async () => {
    setError(""); setNotice(""); setPiperProgress(0);
    try { await piperDownload(gender, setPiperProgress); setPiperReady(true); setNotice("Stimme geladen."); }
    catch (e) { setError(`Download der Stimme: ${String(e)}`); }
    finally { setPiperProgress(null); }
  };
  const stopTest = () => {
    previewGeneration.current++;
    if (typeof speechSynthesis !== "undefined") speechSynthesis.cancel();
    const audio = testAudio.current;
    testAudio.current = null;
    if (audio) {
      audio.onended = null;
      audio.pause();
      URL.revokeObjectURL(audio.src);
    }
  };
  const TEST_TEXT = "Hallo, ich bin Jarvis. So klingt meine Stimme. Heute sind es 7 °C, z. B. um 10:05 Uhr.";
  const testVoice = async () => {
    stopTest(); setError("");
    if (draft.tts_engine !== "piper") { speakText(TEST_TEXT, draft.system_voice, true, undefined, gender); return; }
    setWorking(true);
    const generation = previewGeneration.current;
    try {
      const blob = await piperSynthesize(spokenForm(speechText(TEST_TEXT)), gender);
      if (generation !== previewGeneration.current) return;
      const audio = new Audio(URL.createObjectURL(blob));
      testAudio.current = audio;
      audio.onended = () => {
        if (testAudio.current === audio) {
          URL.revokeObjectURL(audio.src);
          testAudio.current = null;
        }
      };
      await audio.play();
    } catch (e) {
      if (generation === previewGeneration.current) {
        stopTest();
        setError(`Lokale Stimme: ${String(e)}`);
      }
    } finally { setWorking(false); }
  };
  useEffect(() => stopTest, []);
  useEffect(() => {
    if (section !== "security") return;
    let current = true;
    void getBackend().then((b) => b.listMemory()).then((list) => { if (current) setMemory(list); }).catch((e) => { if (current) setError(String(e)); });
    return () => { current = false; };
  }, [section]);
  const forget = async (id: number) => {
    setError("");
    try {
      const backend = await getBackend();
      await backend.deleteMemory(id);
      setMemory(await backend.listMemory());
    } catch (e) { setError(String(e)); }
  };
  const selected = draft.provider as string;
  return <div className="settings-backdrop"><section ref={dialog} tabIndex={-1} className="settings" onKeyDown={e => {
    if (e.key === "Escape" && !onboarding && !working) { e.stopPropagation(); onClose(); }
    if (e.key !== "Tab") return;
    const items = Array.from(dialog.current?.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), select:not(:disabled), [tabindex="0"]') ?? []).filter(el => el.getClientRects().length);
    const first = items[0], last = items[items.length - 1];
    if (!first) { e.preventDefault(); return; }
    if (e.shiftKey && (document.activeElement === first || document.activeElement === dialog.current)) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && (document.activeElement === last || document.activeElement === dialog.current)) { e.preventDefault(); first.focus(); }
  }} role="dialog" aria-modal="true" aria-labelledby="settings-title">
    <div className="settings-heading"><div><span className="eyebrow">JARVIS · KONFIGURATION</span><h2 id="settings-title">{settings.setup_done ? "Einstellungen" : "Willkommen bei Jarvis"}</h2></div>{settings.setup_done && <button disabled={working} onClick={onClose} aria-label="Schließen">×</button>}</div>
    {onboarding && <p className="settings-intro">Melde dich mit deinem ChatGPT-Konto an und leg los. Weitere Einstellungen kannst du später ändern.</p>}
    {!onboarding && <nav className="settings-nav" aria-label="Einstellungsbereiche">
      {([ ["account", "Anbieter"], ["voice", "Sprache"], ["desktop", "Desktop"], ["services", "Dienste"], ["security", "Sicherheit"], ["review", "Prüfen"] ] as [Section, string][]).map(([id, label]) => <button key={id} type="button" disabled={working} aria-pressed={section === id} onClick={() => setSection(id)}>{label}</button>)}
    </nav>}
    <fieldset className="settings-content" disabled={working}>
    {section === "account" && <>
      {!onboarding && <><h3>Dein Assistent</h3><div className="settings-grid"><label>Dein Name<input value={draft.user_name ?? ""} onChange={e => update("user_name", e.target.value)} placeholder="Wie soll Jarvis dich nennen?" /></label><label>Heimatstadt<input value={draft.city ?? ""} onChange={e => update("city", e.target.value)} placeholder="Für das Wetter" /></label></div></>}
      {onboarding && <button type="button" className="link-btn provider-toggle" disabled={working} aria-expanded={showProviders} onClick={() => setShowProviders(!showProviders)}>{showProviders ? "Anbieterauswahl ausblenden" : "Anderen Anbieter auswählen"}</button>}
      {showProviders && <label>KI-Anbieter<select value={selected} onChange={e => update("provider", e.target.value)}><option value="chatgpt">ChatGPT-Konto</option><option value="openai">OpenAI API</option><option value="anthropic">Anthropic API</option><option value="gemini">Gemini API</option><option value="ollama">Ollama auf diesem PC</option><option value="mock">Demo ohne KI</option></select></label>}
      {selected === "chatgpt" && <div className="setting-card setup-primary"><h4>Mit ChatGPT anmelden <span className="connection">{connected.chatgpt ? "Verbunden" : "Ohne API-Schlüssel"}</span></h4><p>Im Browser bei ChatGPT anmelden und die Nutzung deines Plans erlauben. Ein berechtigter ChatGPT-Plan ist erforderlich; das Modell wählt Jarvis automatisch.</p><div className="setting-actions">
        {!connected.chatgpt && <button className="primary" disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.connectChatgpt(); await finishChatgptLogin(); }, "ChatGPT verbunden. Du kannst Jarvis jetzt starten.")}>{working ? "Warte auf Anmeldung …" : "Mit ChatGPT verbinden"}</button>}
        {connected.chatgpt && <><button disabled={working} onClick={() => void act(finishChatgptLogin, "ChatGPT-Modelle aktualisiert.")}>Verbindung erneut prüfen</button><button disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.disconnectChatgpt(); setModels([]); }, "Abgemeldet.")}>Abmelden</button></>}
      </div>
      {connected.chatgpt && models.length > 0 && <p className="settings-notice">Verbunden. Das Modell {models.find(m => m.slug === draft.models.chatgpt)?.display_name || draft.models.chatgpt} ist ausgewählt.</p>}
      {connected.chatgpt && !onboarding && models.length > 0 && <label>ChatGPT-Modell<select value={draft.models.chatgpt ?? ""} onChange={e => update("models", { ...draft.models, chatgpt: e.target.value })}>{models.map(m => <option key={m.slug} value={m.slug}>{m.display_name || m.slug}</option>)}</select></label>}</div>}
      {selected in names && <div className="setting-card"><h4>{names[selected]} verbinden <span className="connection">{connected[selected] ? "Schlüssel gespeichert" : "Schlüssel benötigt"}</span></h4>
        <p>1. Öffne die Seite des Anbieters, melde dich an und erstelle einen API-Schlüssel.</p><p>2. Kopiere den Schlüssel, füge ihn unten ein und klicke auf „Prüfen und speichern“.</p>
        <div className="setting-actions"><button type="button" disabled={working} onClick={() => void openKeyPage(selected)}>Schlüsselseite öffnen ↗</button></div>
        <label>API-Schlüssel<input type="password" autoComplete="off" value={keys[selected] ?? ""} onChange={e => setKeys({ ...keys, [selected]: e.target.value })} placeholder={connected[selected] ? "Gespeichert – hier nur zum Ersetzen eingeben" : "Schlüssel hier einfügen"} /></label>
        <div className="setting-actions"><button disabled={working} onClick={() => void setKey(selected)}>Prüfen und speichern</button>{connected[selected] && <><button disabled={working} onClick={() => void checkStoredKey(selected)}>Gespeicherten Schlüssel prüfen</button><button disabled={working} onClick={() => void setKey(selected, true)}>Entfernen</button></>}</div>
        <p>Der Test prüft den Zugang zur Modellliste. API-Kosten, Guthaben und Modellzugriff hängen vom Anbieter und deinem Konto ab.</p>
        <details><summary>Modell ändern</summary><label>Modellname<input value={draft.models[selected] ?? ""} onChange={e => update("models", { ...draft.models, [selected]: e.target.value })} /></label></details>
      </div>}
      {selected === "ollama" && <div className="setting-card"><h4>Lokales Modell</h4><label>Installiertes Ollama-Modell<input value={draft.models.ollama} onChange={e => update("models", { ...draft.models, ollama: e.target.value })} /></label><p>Jarvis verbindet sich auf diesem PC mit Ollama (Port 11434). Wähle ein installiertes Modell mit Werkzeugunterstützung. Web- und Google-Werkzeuge benötigen weiterhin Internet.</p></div>}
      {selected === "mock" && <div className="setting-card"><h4>Demo ohne KI</h4><p>Zum Ausprobieren der Oberfläche. Die Demo beantwortet nur einfache, vorbereitete Fragen und braucht kein Konto.</p></div>}
      {onboarding && <div className="setup-demo"><p>Du möchtest dich noch nicht anmelden? Die Demo funktioniert sofort ohne Konto.</p><button type="button" disabled={working} onClick={() => void quickStart()}>Demo ausprobieren</button></div>}
    </>}
    {section === "voice" && <><h3>Sprache</h3><label className="check"><input type="checkbox" checked={!!draft.speak} onChange={e => update("speak", e.target.checked)} /> Antworten mit der verfügbaren Systemstimme vorlesen</label><label className="check"><input type="checkbox" checked={!!draft.mic_enabled} onChange={e => update("mic_enabled", e.target.checked)} /> Mikrofonaufnahme anbieten</label><label className="check"><input type="checkbox" disabled={!draft.mic_enabled} checked={!!draft.wake_word} onChange={e => update("wake_word", e.target.checked)} /> Wake-Word-Modus anbieten</label>
      <div className="setting-card"><h4>Vorlesestimme</h4><label>Stimme<select value={draft.voice_gender ?? ""} onChange={e => update("voice_gender", e.target.value)}><option value="">Automatisch</option><option value="female">Frau</option><option value="male">Mann</option></select></label><label>Sprachausgabe<select value={draft.tts_engine === "openai" || draft.tts_engine === "piper" ? draft.tts_engine : "system"} onChange={e => update("tts_engine", e.target.value)}><option value="system">Systemstimme (kostenlos, einfach)</option><option value="piper">Neural-Stimme Piper (kostenlos, offline, natürlicher)</option><option value="openai">OpenAI-Stimme (natürlich, kostenpflichtig)</option></select></label>{draft.tts_engine === "openai" && <><label>OpenAI-Stimme<select value={draft.openai_voice ?? ""} onChange={e => update("openai_voice", e.target.value)}><option value="">{draft.voice_gender === "male" ? "Cedar (Standard, Mann)" : "Marin (Standard, Frau)"}</option>{["cedar", "coral", "nova", "sage", "shimmer", "alloy", "ash", "ballad", "echo", "fable", "onyx", "verse"].map(v => <option key={v} value={v}>{v[0].toUpperCase() + v.slice(1)}</option>)}</select></label><p>Antworttexte werden zum Vorlesen an OpenAI gesendet. Nutzt den OpenAI-Schlüssel unten; ohne Schlüssel liest die Systemstimme. Diese OpenAI-Stimme wird am 06.01.2027 eingestellt. Auswahl nach dem Speichern aktiv.</p></>}{draft.tts_engine === "piper" && <><p>Stimme: <strong>{piperVoice(gender).label}</strong>. Läuft komplett auf deinem Rechner, kein Text wird übertragen. Das Stimmmodell (rund 60 MB) wird einmal von Hugging Face geladen.{gender === "female" && " Für Frauenstimmen gibt es bei Piper nur einfache Qualität; die Männerstimme klingt natürlicher."}</p><div className="setting-actions">{piperReady === false && <button disabled={piperProgress !== null} onClick={() => void downloadPiper()}>{piperProgress !== null ? `Lädt … ${Math.round(piperProgress * 100)} %` : "Stimme herunterladen"}</button>}{piperReady && <><span className="connection">Stimme geladen</span><button disabled={working} onClick={() => void piperRemove(gender).then(() => setPiperReady(false))}>Stimme löschen</button></>}</div>{piperProgress !== null && <progress className="voice-progress" max={1} value={piperProgress} />}</>}<label>Systemstimme<select value={draft.system_voice ?? ""} onChange={e => update("system_voice", e.target.value)}><option value="">Automatisch (beste deutsche Stimme)</option>{voices.map(v => <option key={v.voiceURI} value={v.voiceURI}>{/natural|neural|online/i.test(v.name) ? "★ " : ""}{v.name} · {v.lang}{voiceGender(v.name) === "female" ? " · Frau" : voiceGender(v.name) === "male" ? " · Mann" : ""}</option>)}</select></label><div className="setting-actions"><button disabled={working || (draft.tts_engine === "piper" ? !piperReady : !voices.length)} onClick={() => void testVoice()}>Stimme testen</button><button onClick={stopTest}>Vorlesen stoppen</button></div>{!voices.length && <p>Derzeit sind keine Systemstimmen verfügbar.</p>}</div>
      <div className="setting-card"><h4>Spracherkennung über OpenAI</h4><p>Audio wird zur Transkription an OpenAI gesendet. Wake-Word muss zusätzlich im Hauptfenster gestartet werden und überträgt währenddessen jede Aufnahme, in der etwas zu hören ist; stille Abschnitte bleiben auf dem Gerät. API-Nutzung kann Kosten verursachen.</p><label>Modell<select value={draft.transcription_model ?? "gpt-transcribe"} onChange={e => update("transcription_model", e.target.value)}><option value="gpt-transcribe">GPT Transcribe</option><option value="whisper-1">Whisper API (bis 26.02.2027)</option></select></label><p>Ein ChatGPT-Login ersetzt diesen Schlüssel nicht. Auf der OpenAI-Seite einen API-Schlüssel erstellen und hier einfügen.</p><div className="setting-actions"><button type="button" disabled={working} onClick={() => void openKeyPage("openai")}>OpenAI-Schlüsselseite öffnen ↗</button></div><label>OpenAI API-Schlüssel<input type="password" autoComplete="off" value={keys.openai ?? ""} onChange={e => setKeys({ ...keys, openai: e.target.value })} placeholder={connected.openai ? "Schlüssel bereits gespeichert" : "API-Schlüssel eingeben"} /></label><div className="setting-actions"><button disabled={working} onClick={() => void setKey("openai")}>Prüfen und speichern</button>{connected.openai && <><button disabled={working} onClick={() => void checkStoredKey("openai")}>Gespeicherten Schlüssel prüfen</button><button disabled={working} onClick={() => void setKey("openai", true)}>Entfernen</button></>}</div><p>Eine lokale Offline-Whisper-Erkennung ist noch nicht verfügbar.</p></div>
    </>}
    {section === "desktop" && <><h3>Desktop</h3><p>Das Fenster bleibt beim Schließen im Infobereich. Dort kannst du Jarvis wieder öffnen oder beenden.</p><label>Globaler Hotkey<input value={draft.hotkey ?? ""} onChange={e => update("hotkey", e.target.value)} placeholder="Alt+J" /></label><p className="muted">Beispiel: Alt+J. Leer lassen deaktiviert den Hotkey.</p><label className="check"><input type="checkbox" checked={!!draft.autostart} onChange={e => update("autostart", e.target.checked)} /> Jarvis bei Windows-Anmeldung starten</label></>}
    {section === "services" && <><h3>Google-Dienste</h3><div className="setting-card"><h4>Gmail & Kalender <span className="connection">{connected.google ? "Verbunden" : "Nicht verbunden"}</span></h4><p>Jarvis kann E-Mails suchen und senden, Termine lesen und erstellen, Drive und Docs lesen, Google-Aufgaben verwalten und Kontakte suchen. Abgerufene Inhalte werden an den gewählten KI-Anbieter übermittelt. Abrufen, Senden und Erstellen erfordern deine Bestätigung. Senden und Erstellen müssen zusätzlich unter Sicherheit freigeschaltet sein.</p><p>Wähle dein Google-Konto im Browser und bestätige die gewünschten Berechtigungen.</p>{!connected.google ? <button disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.connectGoogle(); }, "Google verbunden.")}>{working ? "Warte auf Google …" : "Mit Google verbinden"}</button> : <button disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.disconnectGoogle(); }, "Google getrennt.")}>Google trennen</button>}</div><p className="muted">Weitere Werkzeuge: Uhr, Wetter, Notizen, Aufgaben, Einnahmen, PC-Status, Wikipedia und Musiksuche. Browseröffnungen und Einnahmen erfordern eine Bestätigung.</p></>}
    {section === "security" && <><h3>Sicherheit & Daten</h3><p>Du entscheidest, welche Werkzeuge Jarvis verwenden darf. Gesperrte Bereiche werden im Rust-Kern blockiert. Uhr und Rechner bleiben verfügbar.</p><div className="security-controls">{permissionGroups.map(group => <label className="permission-row" key={group.key}><input type="checkbox" checked={draft.tool_permissions[group.key]} onChange={e => update("tool_permissions", { ...draft.tool_permissions, [group.key]: e.target.checked })} /><span><strong>{group.label}</strong><small>{group.description}</small></span></label>)}</div><label className="check"><input type="checkbox" checked={draft.save_history !== false} onChange={e => update("save_history", e.target.checked)} /> Gespräche lokal speichern (Verlauf, Strg+H)</label><p className="muted">Gespeichert werden deine Fragen und die fertigen Antworten, unverschlüsselt in der lokalen Datenbank. Öffnest du ein altes Gespräch, gehen seine Zeilen an den dann gewählten KI-Anbieter.</p><div className="setting-card"><h4>Gedächtnis <span className="connection">{memory ? `${memory.length} ${memory.length === 1 ? "Eintrag" : "Einträge"}` : "…"}</span></h4><p>Das weiß Jarvis dauerhaft über dich. Die Einträge stehen in jeder Anfrage an den KI-Anbieter. Sag „Merk dir, dass …“, um etwas hinzuzufügen; hier kannst du Einträge löschen.</p>{memory && memory.length > 0 && <ul className="memory-list">{memory.map(m => <li key={m.id}><span>{m.fact}</span><button type="button" onClick={() => void forget(m.id)} aria-label={`Eintrag löschen: ${m.fact}`}>Löschen</button></li>)}</ul>}{memory && memory.length === 0 && <p>Noch nichts gemerkt.</p>}</div><div className="setting-card"><h4>Was bleibt wo?</h4><p>API-Schlüssel und Login-Tokens werden unter Windows mit DPAPI verschlüsselt. Lokale Notizen, Aufgaben, Einnahmen und das Gedächtnis liegen unverschlüsselt in der SQLite-Datei deines Benutzerprofils. Der Gesprächsverlauf wird für Antworten an den gewählten Anbieter gesendet; Fragen und Antworten liegen zusätzlich in der SQLite-Datei, solange das Speichern eingeschaltet ist.</p><p>Eine Änderung der Tool-Freigaben oder des KI-Anbieters startet ein neues Gespräch, damit alte Werkzeugdaten nicht erneut mitgesendet werden. Bereits an Anbieter übermittelte Daten werden dadurch nicht gelöscht.</p><p>Bestätige keine Aktion, die nur eine Webseite, E-Mail oder ein Tool-Ergebnis verlangt. Solche Inhalte können irreführende Anweisungen enthalten.</p></div></>}
    {section === "review" && <><h3>Deine Einrichtung</h3><dl className="setup-summary"><div><dt>Anbieter</dt><dd>{selected === "mock" ? "Demo ohne KI" : selected === "chatgpt" ? "ChatGPT-Plan" : selected === "ollama" ? "Ollama (lokal)" : names[selected]}</dd></div><div><dt>Modell</dt><dd>{selected === "mock" ? "Demo" : draft.models[selected] || "Noch nicht gewählt"}</dd></div><div><dt>Sprache</dt><dd>{draft.mic_enabled ? "Mikrofon aktivierbar" : "Mikrofon aus"} · {draft.speak ? "Vorlesen an" : "Vorlesen aus"}</dd></div><div><dt>Desktop</dt><dd>{draft.hotkey || "Kein Hotkey"} · {draft.autostart ? "Mit Windows starten" : "Manuell starten"}</dd></div><div><dt>Werkzeuge</dt><dd>{permissionGroups.filter(g => draft.tool_permissions[g.key]).map(g => g.label).join(", ") || "Nur Uhr & Rechner"}</dd></div><div><dt>Google</dt><dd>{connected.google ? "Verbunden" : "Optional, nicht verbunden"}</dd></div></dl>{problems.length ? <ul className="setup-problems">{problems.map(p => <li key={p}>{p}</li>)}</ul> : <p className="settings-notice">Alle benötigten Angaben sind vorhanden.</p>}<p className="muted">Die Prüfung kontrolliert die Einrichtung. Neue Schlüssel werden beim Speichern beim Anbieter geprüft. Guthaben und Modellzugriff zeigen sich erst bei einer Anfrage.</p></>}
    </fieldset>
    {error && <p className="settings-error" role="alert">{error}</p>}{notice && <p className="settings-notice" role="status">{notice}</p>}
    <div className="settings-footer"><span className="muted">Anmeldungen und Schlüssel werden auf diesem Windows-Konto geschützt gespeichert.</span><div className="setting-actions"><button className="primary" disabled={working} onClick={() => void save()}>{working ? "Bitte warten …" : onboarding ? "Jarvis starten" : "Einstellungen speichern"}</button></div></div>
  </section></div>;
}
