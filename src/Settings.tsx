import { useEffect, useRef, useState } from "react";
import { getBackend, type MemoryEntry } from "./backend";
import { setupProblems } from "./setupLogic";
import { sortVoices, speakText, speechText, spokenForm, voiceGender } from "./speech";
import { piperDownload, piperRemove, piperStored, piperSynthesize, piperVoice } from "./piperVoice";
import { permissionGroups, permissionsFrom } from "./security";
import { useStore } from "./store";

type Props = { settings: any; onSaved: (settings: any) => void; onClose: () => void };
type Section = "account" | "voice" | "desktop" | "services" | "security" | "review";
type Model = { slug: string; display_name: string };
const names: Record<string, string> = { openai: "OpenAI", anthropic: "Anthropic", gemini: "Gemini" };
const defaults = { openai: "gpt-4.1-mini", anthropic: "claude-sonnet-5-5", gemini: "gemini-2.5-flash", chatgpt: "" };

export function Settings({ settings, onSaved, onClose }: Props) {
  const dialog = useRef<HTMLElement>(null);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    dialog.current?.focus();
    return () => previous?.focus();
  }, []);
  const onboarding = !settings.setup_done;
  const steps: Section[] = ["account", "voice", "desktop", "services", "security", "review"];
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
  const [keys, setKeys] = useState<Record<string, string>>({});
  const [connected, setConnected] = useState<Record<string, boolean>>(useStore.getState().secrets);
  const [googleId, setGoogleId] = useState("");
  const [googleSecret, setGoogleSecret] = useState("");
  const [models, setModels] = useState<Model[]>([]);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [working, setWorking] = useState(false);
  // Lokale Stimme: null = wird geprüft, sonst ob das Modell auf dem Rechner liegt.
  const [piperReady, setPiperReady] = useState<boolean | null>(null);
  const [piperProgress, setPiperProgress] = useState<number | null>(null);
  const testAudio = useRef<HTMLAudioElement | null>(null);
  // Gedächtnis: null = noch nicht geladen.
  const [memory, setMemory] = useState<MemoryEntry[] | null>(null);
  const update = (name: string, value: unknown) => { setError(""); setNotice(""); setDraft((s: any) => ({ ...s, [name]: value })); };
  const refresh = async () => { const b = await getBackend(); const boot = await b.bootstrap(); setConnected(boot.secrets ?? {}); useStore.setState({ secrets: boot.secrets ?? {} }); return boot; };
  const loadModels = async () => {
    const backend = await getBackend();
    const list = await backend.chatgptModels();
    setModels(list);
    if (list.length) setDraft((previous: any) => list.some(m => m.slug === previous.models.chatgpt) ? previous : { ...previous, models: { ...previous.models, chatgpt: list[0].slug } });
  };
  useEffect(() => { if (connected.chatgpt) void loadModels().catch(e => setError(String(e))); }, []);
  const act = async (action: () => Promise<void>, success: string) => {
    setWorking(true); setError(""); setNotice("");
    try { await action(); await refresh(); setNotice(success); } catch (e) { await refresh().catch(() => {}); setError(String(e)); } finally { setWorking(false); }
  };
  const setKey = async (provider: string, remove = false) => act(async () => {
    const value = remove ? "" : (keys[provider] ?? "").trim();
    if (!remove && !value) throw new Error("Bitte zuerst einen API-Schlüssel eingeben.");
    const b = await getBackend(); await b.setSecret(`${provider}_api_key`, value);
    setKeys(old => ({ ...old, [provider]: "" }));
  }, remove ? "Schlüssel entfernt." : "Schlüssel gespeichert.");
  const problems = setupProblems(draft, connected, keys);
  const save = async () => {
    if (problems.length) { setError(problems.join(" ")); setSection("review"); return; }
    setWorking(true); setError("");
    try {
      const backend = await getBackend();
      // Text left in a key field is part of the user's Save action, too.
      for (const [provider, value] of Object.entries(keys)) {
        if (value.trim()) await backend.setSecret(`${provider}_api_key`, value.trim());
      }
      const next = { ...draft, setup_done: true };
      await backend.saveSettings(next);
      const boot = await backend.bootstrap();
      useStore.setState({ secrets: boot.secrets ?? {} });
      onSaved(boot.settings ?? next);
    } catch (e) {
      // Keys may already be stored although the settings were rejected.
      await refresh().catch(() => {});
      setError(String(e));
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
    } catch (e) { setError(String(e)); } finally { setWorking(false); }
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
    if (typeof speechSynthesis !== "undefined") speechSynthesis.cancel();
    testAudio.current?.pause();
    testAudio.current = null;
  };
  const TEST_TEXT = "Hallo, ich bin Jarvis. So klingt meine Stimme. Heute sind es 7 °C, z. B. um 10:05 Uhr.";
  const testVoice = async () => {
    stopTest(); setError("");
    if (draft.tts_engine !== "piper") { speakText(TEST_TEXT, draft.system_voice, true, undefined, gender); return; }
    setWorking(true);
    try {
      const audio = new Audio(URL.createObjectURL(await piperSynthesize(spokenForm(speechText(TEST_TEXT)), gender)));
      testAudio.current = audio;
      await audio.play();
    } catch (e) { setError(`Lokale Stimme: ${String(e)}`); } finally { setWorking(false); }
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
    {!settings.setup_done && <p className="settings-intro">In sechs Schritten startklar. Sprache und Google-Dienste sind optional. Du kannst auch mit der Demo beginnen. <button type="button" className="link-btn" disabled={working} onClick={() => void quickStart()}>Sofort mit Demo starten</button></p>}
    <nav className="settings-nav" aria-label="Einstellungsbereiche">
      {([ ["account", "Anbieter"], ["voice", "Sprache"], ["desktop", "Desktop"], ["services", "Dienste"], ["security", "Sicherheit"], ["review", "Prüfen"] ] as [Section, string][]).map(([id, label]) => <button key={id} type="button" aria-pressed={section === id} onClick={() => setSection(id)}>{label}</button>)}
    </nav>
    {onboarding && <p className="setup-progress" role="status">Schritt {steps.indexOf(section) + 1} von {steps.length}</p>}
    <div className="settings-content">
    {section === "account" && <>
      <h3>Dein Assistent</h3>
      <div className="settings-grid"><label>Dein Name<input value={draft.user_name ?? ""} onChange={e => update("user_name", e.target.value)} placeholder="Wie soll Jarvis dich nennen?" /></label><label>Heimatstadt<input value={draft.city ?? ""} onChange={e => update("city", e.target.value)} placeholder="Für das Wetter" /></label></div>
      <label>KI-Anbieter<select value={selected} onChange={e => update("provider", e.target.value)}><option value="chatgpt">ChatGPT-Plan</option><option value="openai">OpenAI API</option><option value="anthropic">Anthropic API</option><option value="gemini">Gemini API</option><option value="mock">Demo ohne KI</option></select></label>
      {selected === "chatgpt" && <div className="setting-card"><h4>ChatGPT verbinden <span className="connection">{connected.chatgpt ? "Verbunden" : "Nicht verbunden"}</span></h4><p>Für berechtigte ChatGPT-Pläne. Die Anmeldung erfolgt im Browser und fragt die Nutzung deines Plans ab.</p><div className="setting-actions"><button disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.connectChatgpt(); await loadModels(); }, "ChatGPT verbunden.")}>Continue with ChatGPT</button>{connected.chatgpt && <button disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.disconnectChatgpt(); setModels([]); }, "Abgemeldet.")}>Abmelden</button>}</div>
        {connected.chatgpt && <label>ChatGPT-Modell<select value={draft.models.chatgpt ?? ""} onChange={e => update("models", { ...draft.models, chatgpt: e.target.value })}><option value="">Modell wählen</option>{models.map(m => <option key={m.slug} value={m.slug}>{m.display_name || m.slug}</option>)}</select></label>}</div>}
      {selected in names && <div className="setting-card"><h4>{names[selected]} API <span className="connection">{connected[selected] ? "Schlüssel gespeichert" : "Kein Schlüssel"}</span></h4><label>Modell<input value={draft.models[selected] ?? ""} onChange={e => update("models", { ...draft.models, [selected]: e.target.value })} /></label><label>API-Schlüssel<input type="password" autoComplete="off" value={keys[selected] ?? ""} onChange={e => setKeys({ ...keys, [selected]: e.target.value })} placeholder="Neuen Schlüssel eingeben" /></label><div className="setting-actions"><button disabled={working} onClick={() => void setKey(selected)}>Schlüssel speichern</button>{connected[selected] && <button disabled={working} onClick={() => void setKey(selected, true)}>Entfernen</button>}</div><p>API-Nutzung und Abrechnung hängen vom jeweiligen Anbieter ab.</p></div>}
    </>}
    {section === "voice" && <><h3>Sprache</h3><label className="check"><input type="checkbox" checked={!!draft.speak} onChange={e => update("speak", e.target.checked)} /> Antworten mit der verfügbaren Systemstimme vorlesen</label><label className="check"><input type="checkbox" checked={!!draft.mic_enabled} onChange={e => update("mic_enabled", e.target.checked)} /> Mikrofonaufnahme anbieten</label><label className="check"><input type="checkbox" disabled={!draft.mic_enabled} checked={!!draft.wake_word} onChange={e => update("wake_word", e.target.checked)} /> Wake-Word-Modus anbieten</label>
      <div className="setting-card"><h4>Vorlesestimme</h4><label>Stimme<select value={draft.voice_gender ?? ""} onChange={e => update("voice_gender", e.target.value)}><option value="">Automatisch</option><option value="female">Frau</option><option value="male">Mann</option></select></label><label>Sprachausgabe<select value={draft.tts_engine === "openai" || draft.tts_engine === "piper" ? draft.tts_engine : "system"} onChange={e => update("tts_engine", e.target.value)}><option value="system">Systemstimme (kostenlos, einfach)</option><option value="piper">Neural-Stimme Piper (kostenlos, offline, natürlicher)</option><option value="openai">OpenAI-Stimme (natürlich, kostenpflichtig)</option></select></label>{draft.tts_engine === "openai" && <><label>OpenAI-Stimme<select value={draft.openai_voice ?? ""} onChange={e => update("openai_voice", e.target.value)}><option value="">{draft.voice_gender === "male" ? "Cedar (Standard, Mann)" : "Marin (Standard, Frau)"}</option>{["cedar", "coral", "nova", "sage", "shimmer", "alloy", "ash", "ballad", "echo", "fable", "onyx", "verse"].map(v => <option key={v} value={v}>{v[0].toUpperCase() + v.slice(1)}</option>)}</select></label><p>Antworttexte werden zum Vorlesen an OpenAI gesendet. Nutzt den OpenAI-Schlüssel unten; ohne Schlüssel liest die Systemstimme. Auswahl nach dem Speichern aktiv.</p></>}{draft.tts_engine === "piper" && <><p>Stimme: <strong>{piperVoice(gender).label}</strong>. Läuft komplett auf deinem Rechner, kein Text wird übertragen. Das Stimmmodell (rund 60 MB) wird einmal von Hugging Face geladen.{gender === "female" && " Für Frauenstimmen gibt es bei Piper nur einfache Qualität; die Männerstimme klingt natürlicher."}</p><div className="setting-actions">{piperReady === false && <button disabled={piperProgress !== null} onClick={() => void downloadPiper()}>{piperProgress !== null ? `Lädt … ${Math.round(piperProgress * 100)} %` : "Stimme herunterladen"}</button>}{piperReady && <><span className="connection">Stimme geladen</span><button disabled={working} onClick={() => void piperRemove(gender).then(() => setPiperReady(false))}>Stimme löschen</button></>}</div>{piperProgress !== null && <progress className="voice-progress" max={1} value={piperProgress} />}</>}<label>Systemstimme<select value={draft.system_voice ?? ""} onChange={e => update("system_voice", e.target.value)}><option value="">Automatisch (beste deutsche Stimme)</option>{voices.map(v => <option key={v.voiceURI} value={v.voiceURI}>{/natural|neural|online/i.test(v.name) ? "★ " : ""}{v.name} · {v.lang}{voiceGender(v.name) === "female" ? " · Frau" : voiceGender(v.name) === "male" ? " · Mann" : ""}</option>)}</select></label><div className="setting-actions"><button disabled={working || (draft.tts_engine === "piper" ? !piperReady : !voices.length)} onClick={() => void testVoice()}>Stimme testen</button><button onClick={stopTest}>Vorlesen stoppen</button></div>{!voices.length && <p>Derzeit sind keine Systemstimmen verfügbar.</p>}</div>
      <div className="setting-card"><h4>Spracherkennung über OpenAI</h4><p>Audio wird zur Transkription an OpenAI gesendet. Wake-Word muss zusätzlich im Hauptfenster gestartet werden und überträgt währenddessen jede Aufnahme, in der etwas zu hören ist; stille Abschnitte bleiben auf dem Gerät. API-Nutzung kann Kosten verursachen.</p><label>Modell<select value={draft.transcription_model ?? "gpt-transcribe"} onChange={e => update("transcription_model", e.target.value)}><option value="gpt-transcribe">GPT Transcribe</option><option value="whisper-1">Whisper API (bis 26.02.2027)</option></select></label><label>OpenAI API-Schlüssel<input type="password" autoComplete="off" value={keys.openai ?? ""} onChange={e => setKeys({ ...keys, openai: e.target.value })} placeholder={connected.openai ? "Schlüssel bereits gespeichert" : "API-Schlüssel eingeben"} /></label><div className="setting-actions"><button disabled={working} onClick={() => void setKey("openai")}>Schlüssel speichern</button>{connected.openai && <button disabled={working} onClick={() => void setKey("openai", true)}>Entfernen</button>}</div><p>Eine lokale Offline-Whisper-Erkennung ist noch nicht verfügbar.</p></div>
    </>}
    {section === "desktop" && <><h3>Desktop</h3><p>Das Fenster bleibt beim Schließen im Infobereich. Dort kannst du Jarvis wieder öffnen oder beenden.</p><label>Globaler Hotkey<input value={draft.hotkey ?? ""} onChange={e => update("hotkey", e.target.value)} placeholder="Alt+J" /></label><p className="muted">Beispiel: Alt+J. Leer lassen deaktiviert den Hotkey.</p><label className="check"><input type="checkbox" checked={!!draft.autostart} onChange={e => update("autostart", e.target.checked)} /> Jarvis bei Windows-Anmeldung starten</label></>}
    {section === "services" && <><h3>Google-Dienste</h3><div className="setting-card"><h4>Gmail & Kalender <span className="connection">{connected.google ? "Verbunden" : "Nicht verbunden"}</span></h4><p>Jarvis kann E-Mails suchen und senden, Termine lesen und erstellen, Drive und Docs lesen, Google-Aufgaben verwalten und Kontakte suchen. Abgerufene Inhalte werden an den gewählten KI-Anbieter übermittelt. Abrufen, Senden und Erstellen erfordern deine Bestätigung. Senden und Erstellen müssen zusätzlich unter Sicherheit freigeschaltet sein.</p><p>Für die Verbindung benötigst du in Google Cloud einen OAuth-Client vom Typ „Desktop-App“ mit aktivierter Gmail-, Calendar-, Drive-, Tasks- und People-API. Wer Google schon verbunden hat, muss einmal trennen und neu verbinden, damit Drive, Aufgaben und Kontakte freigegeben werden.</p>{!connected.google ? <><label>Google OAuth-Client-ID<input autoComplete="off" value={googleId} onChange={e => setGoogleId(e.target.value)} /></label><label>Google OAuth-Client-Secret<input type="password" autoComplete="off" value={googleSecret} onChange={e => setGoogleSecret(e.target.value)} /></label><button disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.connectGoogle(googleId, googleSecret); setGoogleSecret(""); }, "Google verbunden.")}>Google verbinden</button></> : <button disabled={working} onClick={() => void act(async () => { const b = await getBackend(); await b.disconnectGoogle(); }, "Google getrennt.")}>Google trennen</button>}</div><p className="muted">Weitere Werkzeuge: Uhr, Wetter, Notizen, Aufgaben, Einnahmen, PC-Status, Wikipedia und Musiksuche. Browseröffnungen und Einnahmen erfordern eine Bestätigung.</p></>}
    {section === "security" && <><h3>Sicherheit & Daten</h3><p>Du entscheidest, welche Werkzeuge Jarvis verwenden darf. Gesperrte Bereiche werden im Rust-Kern blockiert. Uhr und Rechner bleiben verfügbar.</p><div className="security-controls">{permissionGroups.map(group => <label className="permission-row" key={group.key}><input type="checkbox" checked={draft.tool_permissions[group.key]} onChange={e => update("tool_permissions", { ...draft.tool_permissions, [group.key]: e.target.checked })} /><span><strong>{group.label}</strong><small>{group.description}</small></span></label>)}</div><label className="check"><input type="checkbox" checked={draft.save_history !== false} onChange={e => update("save_history", e.target.checked)} /> Gespräche lokal speichern (Verlauf, Strg+H)</label><p className="muted">Gespeichert werden deine Fragen und die fertigen Antworten, unverschlüsselt in der lokalen Datenbank. Öffnest du ein altes Gespräch, gehen seine Zeilen an den dann gewählten KI-Anbieter.</p><div className="setting-card"><h4>Gedächtnis <span className="connection">{memory ? `${memory.length} ${memory.length === 1 ? "Eintrag" : "Einträge"}` : "…"}</span></h4><p>Das weiß Jarvis dauerhaft über dich. Die Einträge stehen in jeder Anfrage an den KI-Anbieter. Sag „Merk dir, dass …“, um etwas hinzuzufügen; hier kannst du Einträge löschen.</p>{memory && memory.length > 0 && <ul className="memory-list">{memory.map(m => <li key={m.id}><span>{m.fact}</span><button type="button" onClick={() => void forget(m.id)} aria-label={`Eintrag löschen: ${m.fact}`}>Löschen</button></li>)}</ul>}{memory && memory.length === 0 && <p>Noch nichts gemerkt.</p>}</div><div className="setting-card"><h4>Was bleibt wo?</h4><p>API-Schlüssel und Login-Tokens werden unter Windows mit DPAPI verschlüsselt. Lokale Notizen, Aufgaben, Einnahmen und das Gedächtnis liegen unverschlüsselt in der SQLite-Datei deines Benutzerprofils. Der Gesprächsverlauf wird für Antworten an den gewählten Anbieter gesendet; Fragen und Antworten liegen zusätzlich in der SQLite-Datei, solange das Speichern eingeschaltet ist.</p><p>Eine Änderung der Tool-Freigaben oder des KI-Anbieters startet ein neues Gespräch, damit alte Werkzeugdaten nicht erneut mitgesendet werden. Bereits an Anbieter übermittelte Daten werden dadurch nicht gelöscht.</p><p>Bestätige keine Aktion, die nur eine Webseite, E-Mail oder ein Tool-Ergebnis verlangt. Solche Inhalte können irreführende Anweisungen enthalten.</p></div></>}
    {section === "review" && <><h3>Deine Einrichtung</h3><dl className="setup-summary"><div><dt>Anbieter</dt><dd>{selected === "mock" ? "Demo ohne KI" : selected === "chatgpt" ? "ChatGPT-Plan" : names[selected]}</dd></div><div><dt>Modell</dt><dd>{selected === "mock" ? "Demo" : draft.models[selected] || "Noch nicht gewählt"}</dd></div><div><dt>Sprache</dt><dd>{draft.mic_enabled ? "Mikrofon aktivierbar" : "Mikrofon aus"} · {draft.speak ? "Vorlesen an" : "Vorlesen aus"}</dd></div><div><dt>Desktop</dt><dd>{draft.hotkey || "Kein Hotkey"} · {draft.autostart ? "Mit Windows starten" : "Manuell starten"}</dd></div><div><dt>Werkzeuge</dt><dd>{permissionGroups.filter(g => draft.tool_permissions[g.key]).map(g => g.label).join(", ") || "Nur Uhr & Rechner"}</dd></div><div><dt>Google</dt><dd>{connected.google ? "Verbunden" : "Optional, nicht verbunden"}</dd></div></dl>{problems.length ? <ul className="setup-problems">{problems.map(p => <li key={p}>{p}</li>)}</ul> : <p className="settings-notice">Alle benötigten Angaben sind vorhanden.</p>}<p className="muted">Diese Prüfung kontrolliert die Konfiguration. Ob Schlüssel und Konten funktionieren, zeigt erst eine tatsächliche Anfrage.</p></>}
    </div>
    {error && <p className="settings-error" role="alert">{error}</p>}{notice && <p className="settings-notice" role="status">{notice}</p>}
    <div className="settings-footer"><span className="muted">Schlüssel und Tokens werden lokal geschützt gespeichert.</span><div className="setting-actions">{onboarding && section !== "account" && <button disabled={working} onClick={() => setSection(steps[steps.indexOf(section) - 1])}>Zurück</button>}{onboarding && section !== "review" ? <button className="primary" disabled={working} onClick={() => setSection(steps[steps.indexOf(section) + 1])}>Weiter</button> : <button className="primary" disabled={working} onClick={() => void save()}>{working ? "Bitte warten …" : onboarding ? "Jarvis starten" : "Einstellungen speichern"}</button>}</div></div>
  </section></div>;
}
