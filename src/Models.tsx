import { useEffect, useRef, useState } from "react";
import { ArrowLeft, Check, Cloud, Cpu, Download, Heart, KeyRound, Layers, MemoryStick, MessageCircle, Plus, Search, Shrink, Trash2, X } from "lucide-react";
import { getBackend, type EngineState, type HubDetails, type HubModel } from "./backend";
import { FEATURED, FIT_LABEL, MEMORY_MODES, STANDARD_MODEL, asMemoryMode, authorOf, compressOptions, compressible, engineSystem, featuredPick, fitLabel, modelTitle, formatBytes, formatCount, hasSpace, isTight, memoryNeed, memorySaving, modelFit, ramNeeded, recommendedVariant, serverModelNote, shortName, taskLabel, variantFile, type FeaturedModel, type MemoryMode } from "./modelsLogic";
import { useStore } from "./store";
import { useWorkspaceDialog } from "./workspaceDialog";
import { KEY_PROVIDERS, keyProvider, onlineState, type KeyProvider } from "./cloudProviders";
import { verifyAndSaveKey } from "./setupLogic";
import "./history.css";
import { JAMES_MODELS, autoCloudReset, localPlan } from "./modelsLogic";

const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);
const SORTS: [string, string][] = [["trending", "Beliebt gerade"], ["downloads", "Meiste Downloads"], ["likes", "Meiste Likes"], ["updated", "Neueste"]];
/** Downloadgröße wie bei Hugging Face (Dezimal-GB), damit die Zahlen übereinstimmen. */
const downloadSize = (bytes: number) => `${(bytes / 1e9).toLocaleString("de-AT", { maximumFractionDigits: bytes >= 10e9 ? 0 : 1 })} GB`;
/** Name für die Anzeige während eines Downloads (`repo:quant`) oder beim Komprimieren (Dateiname). */
const pullingTitle = (name: string) => FEATURED.find(m => `${m.repo}:${m.quant}` === name)?.name
  ?? (name.endsWith(".gguf") ? modelTitle(name) : shortName(`hf.co/${name}`));

/**
 * Sprachmodelle für diesen PC. Sie laufen direkt in James (eingebaute Engine), ohne Ollama und ohne Server.
 * Geladen wird nur auf Knopfdruck: empfohlene Modelle oder GGUF-Dateien aus der Suche auf Hugging Face.
 */
export function Models({ onClose }: { onClose: () => void }) {
  const dialog = useWorkspaceDialog();
  const settings = useStore(s => s.settings);
  const progress = useStore(s => s.modelDownload);
  const [engine, setEngine] = useState<EngineState | null>(null);
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState("trending");
  const [results, setResults] = useState<HubModel[] | null>(null);
  const [searchError, setSearchError] = useState("");
  const [details, setDetails] = useState<HubDetails | "loading" | null>(null);
  const [pulling, setPulling] = useState("");
  const [pullKind, setPullKind] = useState<"pull" | "compress">("pull");
  const [compressFor, setCompressFor] = useState("");
  const [confirmDelete, setConfirmDelete] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const searchGeneration = useRef(0);
  const detailGeneration = useRef(0);
  // Online-Modelle: ChatGPT-Konto und API-Schlüssel von OpenAI oder Google.
  const secrets = useStore(s => s.secrets);
  const [chatModels, setChatModels] = useState<{ slug: string; display_name: string }[]>([]);
  const [addingKey, setAddingKey] = useState<KeyProvider | null>(null);
  const [keyInput, setKeyInput] = useState("");
  /** Modelle aus Bionic bzw. LM Studio; null = dort nichts gefunden. */
  const [bionic, setBionic] = useState<{ port: number; models: string[]; incomplete?: string[]; sizes?: Record<string, number> } | null>(null);
  useEffect(() => {
    let current = true;
    const look = () => void getBackend().then(b => b.localModels("lmstudio")).then(found => { if (current) setBionic(found); }).catch(() => {});
    look();
    // In Bionic etwas geladen oder gelöscht: beim Zurückkehren zu James neu nachsehen.
    window.addEventListener("focus", look);
    return () => { current = false; window.removeEventListener("focus", look); };
  }, []);
  /** James ist auf ein Bionic-Modell eingestellt, das es dort nicht mehr gibt. */
  const lostModel = bionic && settings.provider === "lmstudio" && settings.models?.lmstudio && !bionic.models.includes(settings.models.lmstudio) ? settings.models.lmstudio : "";
  const active = settings.provider === "local" ? settings.models?.local || STANDARD_MODEL : "";
  const mode = asMemoryMode(settings.memory_mode);

  const loadEngine = async () => {
    try {
      const state = await (await getBackend()).engineModels();
      setEngine(state);
      if (state.pulling) { setPulling(state.pulling.model); setPullKind(state.pulling.kind ?? "pull"); }
    } catch (e) { setError(messageOf(e)); }
  };
  useEffect(() => { void loadEngine(); }, []);
  useEffect(() => {
    if (!secrets.chatgpt) { setChatModels([]); return; }
    let current = true;
    void getBackend().then(b => b.chatgptModels()).then(list => { if (current) setChatModels(list); }).catch(() => {});
    return () => { current = false; };
  }, [secrets.chatgpt]);

  // Suche mit kurzer Pause nach dem Tippen; nur das letzte Ergebnis zählt.
  useEffect(() => {
    const generation = ++searchGeneration.current;
    const timer = setTimeout(() => {
      setSearchError("");
      void getBackend().then(b => b.modelsSearch(query, sort))
        .then(list => { if (generation === searchGeneration.current) setResults(list); })
        .catch(e => { if (generation === searchGeneration.current) { setResults([]); setSearchError(messageOf(e)); } });
    }, query ? 400 : 0);
    return () => clearTimeout(timer);
  }, [query, sort]);

  const openDetails = (repo: string) => {
    const generation = ++detailGeneration.current;
    setDetails("loading"); setError(""); setNotice("");
    void getBackend().then(b => b.modelsDetails(repo))
      .then(d => { if (generation === detailGeneration.current) setDetails(d); })
      .catch(e => { if (generation === detailGeneration.current) { setDetails(null); setError(messageOf(e)); } });
  };

  const download = async (repo: string, quant: string) => {
    const label = `${repo}:${quant}`;
    setPulling(label); setPullKind("pull"); setError(""); setNotice("");
    try {
      const file = await (await getBackend()).engineDownload(repo, quant);
      setNotice(`${modelTitle(file)} ist geladen. Mit „Verwenden“ antwortet James ab jetzt damit.`);
    } catch (e) { setError(messageOf(e)); }
    finally { setPulling(""); await loadEngine(); }
  };
  const compress = async (file: string, quant: string) => {
    setCompressFor(""); setPulling(file); setPullKind("compress"); setError(""); setNotice("");
    try {
      const name = await (await getBackend()).engineCompress(file, quant);
      setNotice(`Fertig: ${modelTitle(name)} ist die komprimierte Fassung von ${modelTitle(file)}. Mit „Verwenden“ antwortet James damit; das Original kannst du danach löschen.`);
    } catch (e) { setError(messageOf(e)); }
    finally { setPulling(""); await loadEngine(); }
  };
  const cancel = async () => { try { await (await getBackend()).modelsCancel(); } catch (e) { setError(messageOf(e)); } };

  const act = async (action: () => Promise<void>, done: string) => {
    setBusy(true); setError(""); setNotice("");
    try { await action(); setNotice(done); } catch (e) { setError(messageOf(e)); } finally { setBusy(false); }
  };
  const saveSettings = async (change: Partial<typeof settings>) => {
    const b = await getBackend();
    await b.saveSettings({ ...useStore.getState().settings, ...change });
    const boot = await b.bootstrap();
    useStore.getState().updateSettings(boot.settings);
  };
  const use = (file: string) => act(async () => {
    const current = useStore.getState().settings;
    await saveSettings({ provider: "local", models: { ...current.models, local: file } });
    await (await getBackend()).warmLocalModel();
  }, `James antwortet jetzt mit ${modelTitle(file)}, direkt auf diesem PC.`);
  const remove = (file: string) => act(async () => {
    await (await getBackend()).engineDelete(file);
    setConfirmDelete("");
    await loadEngine();
  }, `${modelTitle(file)} gelöscht.`);
  const chooseMode = (next: MemoryMode) => act(() => saveSettings({ memory_mode: next }),
    next === "normal" ? "Sparmodus aus." : `Sparmodus „${MEMORY_MODES.find(m => m.id === next)?.title}“ ist an. Er gilt ab der nächsten Antwort.`);
  const unload = () => act(async () => {
    const was = await (await getBackend()).engineUnload();
    if (!was) throw new Error("Es war kein Modell geladen.");
    setEngine(e => e && { ...e, loaded: null });
  }, "Speicher freigegeben. Die nächste Antwort lädt das Modell wieder.");
  const openUrl = (url: string) => void getBackend().then(b => b.openUrl(url)).catch(() => setError("Die Seite konnte nicht geöffnet werden."));
  /** Neu angemeldete oder entfernte Zugänge sofort im ganzen Fenster sichtbar machen. */
  const refreshSecrets = async () => {
    const boot = await (await getBackend()).bootstrap();
    useStore.setState({ secrets: boot.secrets ?? {} });
    return boot.secrets ?? {};
  };
  const connectChatgpt = () => act(async () => {
    const b = await getBackend();
    await b.connectChatgpt();
    await refreshSecrets();
    const list = await b.chatgptModels();
    setChatModels(list);
    if (!list.length) throw new Error("Dein Konto hat keine ChatGPT-Modelle geliefert. Bitte prüfe die Freigabe für die Plannutzung.");
  }, "ChatGPT ist verbunden. Mit „Verwenden“ antwortet James über dein ChatGPT-Konto.");
  const useOnline = (provider: string, model: string, label: string) => act(async () => {
    const current = useStore.getState().settings;
    await saveSettings({ provider, models: { ...current.models, [provider]: model } });
  }, `James antwortet jetzt mit ${label}.`);
  // Ohne Zugang fällt James auf den PC zurück. Die Automatik wird dabei ausgeschaltet, damit ein früher
  // gewählter kostenpflichtiger API-Anbieter nicht unbemerkt wieder schwere Fragen bekommt.
  const dropProvider = async (provider: string) => {
    const current = useStore.getState().settings;
    const patch = autoCloudReset(current.provider, current.auto_cloud, provider);
    if (patch) await saveSettings(patch);
  };
  const disconnectChatgpt = () => act(async () => {
    await (await getBackend()).disconnectChatgpt();
    await refreshSecrets();
    setChatModels([]);
    await dropProvider("chatgpt");
  }, "Von ChatGPT abgemeldet.");
  const saveKey = (provider: KeyProvider) => act(async () => {
    await verifyAndSaveKey(await getBackend(), provider, keyInput);
    await refreshSecrets();
    setKeyInput(""); setAddingKey(null);
  }, `${keyProvider(provider)?.name} ist verbunden. Mit „Verwenden“ antwortet James darüber.`);
  const removeKey = (provider: KeyProvider) => act(async () => {
    await (await getBackend()).setSecret(`${provider}_api_key`, "");
    await refreshSecrets();
    await dropProvider(provider);
  }, `Schlüssel für ${keyProvider(provider)?.name} entfernt.`);

  const realSystem = engine?.system ?? null;
  // Ist gerade ein Modell geladen, zählt seine tatsächliche Aufteilung; sonst die Fähigkeit des PCs.
  const loadedModel = engine?.loaded ?? null;
  const onGpu = loadedModel ? (loadedModel.gpu_layers ?? 0) > 0 : !!engine?.gpu;
  // Mit Grafikbeschleunigung zählt der Grafikspeicher bei der Einschätzung mit.
  const system = engineSystem(realSystem, engine?.gpu ?? false);
  const files = engine?.files ?? [];
  const planned = files.filter(f => !f.incomplete).map(f => ({ file: f.file, size: f.size, plan: localPlan(f.size, system) }))
    .filter(f => f.plan?.fits).sort((a, b) => b.size - a.size)[0];
  const plan = planned?.plan;
  const installedNames = new Set(files.filter(f => !f.incomplete).map(f => f.file));
  const downloading = !!pulling;

  return <dialog ref={dialog} className="settings history models" aria-labelledby="models-title"
    onCancel={event => { event.preventDefault(); if (details) setDetails(null); else onClose(); }}>
    <div className="settings-heading">
      <h2 id="models-title">Modelle</h2>
      <button type="button" className="icon-btn" onClick={onClose} aria-label="Schließen"><X /></button>
    </div>
    <div className="settings-scroll models-scroll">
      {realSystem && realSystem.ram > 0 && <dl className="models-system" aria-label="Dieser PC">
        <div><dt>Arbeitsspeicher</dt><dd>{formatBytes(realSystem.ram)}</dd></div>
        <div><dt>Rechnet auf</dt><dd>{onGpu ? "Grafikkarte und Prozessor" : "Prozessor"}</dd></div>
        {realSystem.disk_free > 0 && <div><dt>Frei für Modelle</dt><dd>{formatBytes(realSystem.disk_free)}</dd></div>}
      </dl>}

      {downloading && <div className="setting-card models-progress" role="status">
        <strong>{pullKind === "compress" ? "Komprimiere" : "Lade"} {pullingTitle(pulling)}</strong>
        {pullKind === "compress" ? <span className="local-scan"><span className="spinner" aria-hidden="true" />Kann je nach Größe einige Minuten dauern …</span>
          : progress !== null ? <><progress className="voice-progress" max={1} value={progress} aria-label="Fortschritt" /><span>{Math.floor(progress * 100)} %</span></>
          : <span className="local-scan"><span className="spinner" aria-hidden="true" />Startet …</span>}
        {pullKind === "pull" && <button type="button" onClick={() => void cancel()}>Abbrechen</button>}
      </div>}

      {error && <p className="settings-error" role="alert">{error}</p>}
      {notice && <p className="settings-notice" role="status">{notice}</p>}

      {details ? variantsView() : <>
        <section className="models-section" aria-label="James auswählen">
          <h3>James <small>Qwen 3.5 · lokal</small></h3>
          <div className="james-tiers">
            {JAMES_MODELS.map(({ file, tier, size, detail, entry }) => {
              const installed = installedNames.has(file);
              const selected = installed && file === active;
              const blocked = !installed && (!hasSpace(entry.size, system?.disk_free ?? 0) || modelFit(entry.size, system, mode) === "too_big");
              return <button type="button" key={file} aria-pressed={selected}
                disabled={!engine || busy || downloading || selected || blocked}
                onClick={() => void (installed ? use(file) : download(entry.repo, entry.quant))}>
                <strong>{tier} · {size}</strong><small>{detail}</small>
                <span>{selected ? "✓ Aktiv" : installed ? "Verwenden" : blocked ? "Zu wenig Speicher" : "Laden · " + downloadSize(entry.size)}</span>
              </button>;
            })}
          </div>
        </section>
        {engine && <section className="models-section">
          {plan && <div className="setting-card">
            <h3><Layers size={17} /> Strata · automatischer Speicherplan</h3>
            <p>Größtes passendes Modell auf diesem PC <strong>{modelTitle(planned.file)}</strong></p>
            <p className="muted">Geschätzt {formatBytes(plan.gpu)} Grafikspeicher und {formatBytes(plan.ram)} RAM · {plan.mode === "extra" ? "8.192 Tokens · Q4" : "12.288 Tokens · Q8"} für den Kontext. Die Engine verteilt die Schichten beim Laden nach freiem Speicher.</p>
            <button type="button" className="primary" disabled={busy || downloading || (active === planned.file && mode === plan.mode)}
              onClick={() => void act(async () => {
                await saveSettings({ provider: "local", memory_mode: plan.mode, models: { ...useStore.getState().settings.models, local: planned.file } });
                await (await getBackend()).warmLocalModel();
              }, "Speicherplan aktiviert. James bereitet das Modell vor.")}>
              {active === planned.file && mode === plan.mode ? "Speicherplan aktiv" : "Modell und Speicherplan aktivieren"}
            </button>
          </div>}
          <h3>Auf diesem PC <small>laufen direkt in James, ohne Ollama</small></h3>
          {files.length === 0 ? <p className="muted">Noch keine Modelle. Wähle oben Standard · 2B für den schnellen Start.</p>
            : <ul className="models-list">{files.map(f => <li key={f.file} className={f.file === active ? "active" : ""}>
              <span className="models-name"><strong>{modelTitle(f.file)}</strong>
                <small>{[f.quant, formatBytes(f.size), f.incomplete ? "unvollständig, bitte neu laden" : ""].filter(Boolean).join(" · ")}</small></span>
              {confirmDelete === f.file ? <span className="setting-actions">
                <button type="button" className="danger" disabled={busy} onClick={() => void remove(f.file)}>Wirklich löschen</button>
                <button type="button" disabled={busy} onClick={() => setConfirmDelete("")}>Nein</button></span>
                : compressFor === f.file ? <span className="setting-actions compress-choice">
                  {compressOptions(f.size, f.quant).map(o => <button type="button" key={o.quant} disabled={busy || downloading}
                    onClick={() => void compress(f.file, o.quant)} title={`Neues Modell mit etwa ${formatBytes(o.size)} statt ${formatBytes(f.size)}`}>
                    {o.label} · {formatBytes(o.size)}</button>)}
                  <button type="button" className="icon-btn" onClick={() => setCompressFor("")} aria-label="Nicht komprimieren" title="Abbrechen"><X /></button></span>
                : <span className="setting-actions">
                  {f.file === active ? <span className="connection"><Check aria-hidden="true" /> In Verwendung</span>
                    : <button type="button" disabled={busy || f.incomplete} onClick={() => void use(f.file)}>Verwenden</button>}
                  {compressible(f.quant) && !/-\d{5}-of-\d{5}\.gguf$/i.test(f.file) && <button type="button" disabled={busy || downloading} onClick={() => setCompressFor(f.file)}
                    title="Kleinere Fassung anlegen: braucht weniger Platz und Arbeitsspeicher"><Shrink aria-hidden="true" /> Komprimieren</button>}
                  <button type="button" className="icon-btn" disabled={busy} onClick={() => setConfirmDelete(f.file)} aria-label={`${modelTitle(f.file)} löschen`} title="Löschen"><Trash2 /></button>
                </span>}
            </li>)}</ul>}
          {files.some(f => compressible(f.quant)) && <p className="muted models-footnote">Komprimieren geht bei Modellen in F16, BF16 oder F32. Die empfohlenen Modelle sind schon komprimiert (4 Bit).</p>}
        </section>}

        {bionic && <section className="models-section">
          <h3>Aus Bionic / LM Studio <small>schon heruntergeladen; Bionic rechnet</small></h3>
          {lostModel && <p className="local-error" role="alert">James ist auf {lostModel} eingestellt, aber Bionic hat dieses Modell nicht mehr. Wähle ein anderes oder lade es in Bionic neu.</p>}
          {bionic.models.length === 0 && <p className="muted">Bionic hat gerade kein fertiges Chatmodell. Lade dort eines herunter, dann erscheint es hier.</p>}
          <ul className="models-list">{bionic.models.map(model => <li key={model} className={settings.provider === "lmstudio" && settings.models?.lmstudio === model ? "active" : ""}>
            <span className="models-name"><strong>{model}</strong>{bionic.sizes?.[model] ? <small>{serverModelNote(bionic.sizes[model], realSystem)}</small> : null}</span>
            <span className="setting-actions">{settings.provider === "lmstudio" && settings.models?.lmstudio === model
              ? <span className="connection"><Check aria-hidden="true" /> In Verwendung</span>
              : <button type="button" disabled={busy} onClick={() => void act(async () => {
                await saveSettings({ provider: "lmstudio", lmstudio_port: bionic.port, models: { ...useStore.getState().settings.models, lmstudio: model } });
                await (await getBackend()).warmLocalModel();
              }, `James antwortet jetzt mit ${model} über Bionic und bereitet es gerade vor.`)}>Verwenden</button>}</span>
          </li>)}{(bionic.incomplete ?? []).map(model => <li key={`incomplete-${model}`}>
            <span className="models-name"><strong>{model}</strong><small>Unvollständig: Die Modelldatei fehlt. In Bionic fertig laden.</small></span>
          </li>)}</ul>
        </section>}

        {onlineView()}

        {engine && saverView()}

        {featuredView()}

        <section className="models-section">
          <h3>Auf Hugging Face suchen</h3>
          <div className="models-search">
            <label className="search-field"><Search aria-hidden="true" /><input type="search" value={query} onChange={e => setQuery(e.target.value)} placeholder="z. B. Qwen, Llama, Gemma, Mistral" aria-label="Modelle suchen" maxLength={100} /></label>
            <select value={sort} onChange={e => setSort(e.target.value)} aria-label="Sortierung">{SORTS.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select>
          </div>
          {searchError && <p className="local-error">{searchError}</p>}
          {results === null ? <p className="local-scan" role="status"><span className="spinner" aria-hidden="true" />Suche …</p>
            : results.length === 0 && !searchError ? <p className="muted">Nichts gefunden. Anderen Namen versuchen.</p>
            : <ul className="models-list models-results">{results.map(m => <li key={m.id}>
              <button type="button" className="models-result" onClick={() => openDetails(m.id)}>
                <span className="models-name"><strong>{shortName(m.id)}</strong><small>{authorOf(m.id)}{taskLabel(m.task) ? ` · ${taskLabel(m.task)}` : ""}{m.gated ? " · Zustimmung nötig" : ""}</small></span>
                <span className="models-stats"><span title="Downloads"><Download aria-hidden="true" />{formatCount(m.downloads)}</span><span title="Likes"><Heart aria-hidden="true" />{formatCount(m.likes)}</span></span>
              </button>
            </li>)}</ul>}
          <p className="muted">Modelle stammen von ihren Autorinnen und Autoren auf Hugging Face, nicht von James. Bitte die Lizenz des Modells beachten.</p>
        </section>
      </>}
    </div>
  </dialog>;

  function onlineView() {
    const provider = settings.provider ?? "";
    const chatModel = settings.models?.chatgpt || chatModels[0]?.slug || "";
    const connectedKeys = KEY_PROVIDERS.filter(p => secrets[p.id]);
    const missingKeys = KEY_PROVIDERS.filter(p => !secrets[p.id]);
    return <section className="models-section" aria-labelledby="online-title">
      <h3 id="online-title">Online-Modelle <small>stark, brauchen Internet; deine Fragen gehen an den Anbieter</small></h3>
      <ul className="online-list">
        <li className={`online-card${provider === "chatgpt" ? " active" : ""}`}>
          <MessageCircle aria-hidden="true" />
          <span className="models-name"><strong>ChatGPT-Konto</strong>
            <small>{secrets.chatgpt ? onlineState(true, provider === "chatgpt") : "Mit deinem ChatGPT-Abo, ohne API-Schlüssel und ohne Kosten pro Frage"}</small></span>
          <span className="setting-actions">
            {!secrets.chatgpt ? <button type="button" className="primary" disabled={busy} onClick={() => void connectChatgpt()}>
              {busy ? "Warte auf Anmeldung …" : "Mit ChatGPT anmelden"}</button>
              : <>
                {chatModels.length > 1 && <select value={chatModel} disabled={busy} aria-label="ChatGPT-Modell"
                  onChange={e => { if (provider === "chatgpt") void useOnline("chatgpt", e.target.value, "ChatGPT"); else void saveSettings({ models: { ...settings.models, chatgpt: e.target.value } }); }}>
                  {chatModels.map(m => <option key={m.slug} value={m.slug}>{m.display_name || m.slug}</option>)}</select>}
                {provider === "chatgpt" ? <span className="connection"><Check aria-hidden="true" /> In Verwendung</span>
                  : <button type="button" disabled={busy || !chatModel} onClick={() => void useOnline("chatgpt", chatModel, "deinem ChatGPT-Konto")}>Verwenden</button>}
                <button type="button" disabled={busy} onClick={() => void disconnectChatgpt()}>Abmelden</button>
              </>}
          </span>
        </li>
        {connectedKeys.map(p => <li key={p.id} className={`online-card${provider === p.id ? " active" : ""}`}>
          <KeyRound aria-hidden="true" />
          <span className="models-name"><strong>{p.name}</strong><small>{onlineState(true, provider === p.id)} · {settings.models?.[p.id] || p.model}</small></span>
          <span className="setting-actions">
            {provider === p.id ? <span className="connection"><Check aria-hidden="true" /> In Verwendung</span>
              : <button type="button" disabled={busy} onClick={() => void useOnline(p.id, settings.models?.[p.id] || p.model, p.name)}>Verwenden</button>}
            <button type="button" className="icon-btn" disabled={busy} onClick={() => void removeKey(p.id)} aria-label={`Schlüssel für ${p.name} entfernen`} title="Schlüssel entfernen"><Trash2 /></button>
          </span>
        </li>)}
      </ul>
      {missingKeys.length > 0 && (addingKey === null ? <div className="online-add">
        <span className="muted"><Cloud aria-hidden="true" /> API-Schlüssel hinzufügen:</span>
        {missingKeys.map(p => <button type="button" key={p.id} disabled={busy} onClick={() => { setAddingKey(p.id); setKeyInput(""); setError(""); setNotice(""); }}>
          <Plus aria-hidden="true" /> {p.maker}</button>)}
      </div> : (() => {
        const p = keyProvider(addingKey)!;
        return <form className="setting-card online-key" onSubmit={e => { e.preventDefault(); if (keyInput.trim()) void saveKey(p.id); }}>
          <h4>{p.name} hinzufügen</h4>
          <p className="muted">{p.about} Erstelle auf der Seite des Anbieters einen Schlüssel und füge ihn hier ein. Er bleibt verschlüsselt auf diesem PC.</p>
          <label>API-Schlüssel<input type="password" autoComplete="off" value={keyInput} onChange={e => setKeyInput(e.target.value)} placeholder={p.placeholder} autoFocus /></label>
          <div className="setting-actions">
            <button type="button" disabled={busy} onClick={() => openUrl(p.keyPage)}>Schlüsselseite öffnen ↗</button>
            <button type="submit" className="primary" disabled={busy || !keyInput.trim()}>Prüfen und speichern</button>
            <button type="button" disabled={busy} onClick={() => { setAddingKey(null); setKeyInput(""); }}>Abbrechen</button>
          </div>
        </form>;
      })())}
    </section>;
  }

  function saverView() {
    const loaded = engine?.loaded ?? null;
    return <section className="models-section" aria-labelledby="saver-title">
      <h3 id="saver-title">Speicher sparen</h3>
      <div className="saver-modes" role="radiogroup" aria-labelledby="saver-title">
        {MEMORY_MODES.map(m => {
          const saving = memorySaving(m.id);
          return <button type="button" key={m.id} role="radio" aria-checked={mode === m.id} className={`saver-mode${mode === m.id ? " selected" : ""}`}
            disabled={busy} onClick={() => { if (mode !== m.id) void chooseMode(m.id); }}>
            <strong>{m.title}{saving > 0 && <em>spart rund {saving.toLocaleString("de-AT")} GB</em>}</strong>
            <small>{m.text}</small>
          </button>;
        })}
      </div>
      <p className="muted saver-note">Lange Gespräche verdichtet James automatisch: Ältere Teile werden zusammengefasst, damit sie in den Gesprächsspeicher passen und weniger Tokens kosten.</p>
      <div className="loaded-card">
        <MemoryStick aria-hidden="true" />
        {!loaded ? <span className="muted">Gerade ist kein Modell geladen. Der Arbeitsspeicher ist frei; James lädt das Modell erst bei der nächsten Frage.</span>
          : <span className="loaded-list"><span><strong>{modelTitle(loaded.file)}</strong> belegt rund {formatBytes(loaded.size)} Speicher</span>
            <span>{loaded.gpu_layers ? `rechnet mit ${loaded.gpu_layers} von ${loaded.layers ?? loaded.gpu_layers} Schichten auf der Grafikkarte` : "rechnet auf dem Prozessor"}</span></span>}
        {loaded && <button type="button" disabled={busy} onClick={() => void unload()}>Jetzt freigeben</button>}
      </div>
    </section>;
  }

  function featuredView() {
    // Stärker als der Standard und läuft hier trotzdem flüssig: als Hinweis markiert.
    const strongest = featuredPick(FEATURED, system, mode)?.model;
    return <section className="models-section" aria-labelledby="featured-title">
      <h3 id="featured-title">Empfohlene Modelle <small>laufen komplett auf diesem PC, ohne Internet</small></h3>
      <ul className="featured-grid">{FEATURED.filter(m => !JAMES_MODELS.some(j => j.file === m.model))
        .map(m => featuredCard(m, m.model === strongest))}</ul>
    </section>;
  }

  function featuredCard(m: FeaturedModel, strongest: boolean) {
    const fit = modelFit(m.size, system, mode);
    const space = hasSpace(m.size, system?.disk_free ?? 0);
    const installed = installedNames.has(m.model);
    const label = fitLabel(fit, !!m.active);
    const missingRam = ramNeeded(m.size, system, mode);
    const tight = isTight(m.size, system, mode);
    return <li key={m.model} className={`featured-card${m.model === active ? " active" : ""}${fit === "too_big" ? " too-big" : ""}`}>
      <div className="featured-head">
        <span className="featured-title"><strong>{m.name}</strong><small>{m.maker}</small></span>
        {strongest && <em className="models-badge subtle">Stärkstes für diesen PC</em>}
      </div>
      <p className="featured-about">{m.about}</p>
      <ul className="featured-facts" aria-label="Eigenschaften">
        <li title="Parameter"><Cpu aria-hidden="true" />{m.params}</li>
        {m.active && <li title={`Mixture of Experts: rechnet pro Wort nur mit ${m.active} Parametern und ist deshalb schneller, als die Größe vermuten lässt.`}><Layers aria-hidden="true" />aktiv {m.active}</li>}
        <li title="Download"><Download aria-hidden="true" />{downloadSize(m.size)}</li>
      </ul>
      {label && <p className={`featured-fit fit-${fit === "mixed" && m.active ? "smooth" : fit}`}><span className="fit-dot" aria-hidden="true" />{label}{tight ? " · knapp" : ""}</p>}
      {tight && <p className="featured-hint">Belegt fast den ganzen Speicher. Große Programme vorher schließen.</p>}
      {fit === "too_big" && system && <p className="featured-hint">
        Braucht rund {Math.ceil(memoryNeed(m.size, mode) / 1024 ** 3)} GB Arbeitsspeicher; dieser PC hat {formatBytes(system.ram)}.
        {missingRam ? ` Mit ${missingRam} GB Arbeitsspeicher würde es laufen.` : ""}
      </p>}
      {!space && !installed && <p className="featured-hint">Auf der Festplatte fehlen noch rund {downloadSize(m.size * 1.05 + 2e9 - (system?.disk_free ?? 0))}.</p>}
      <div className="featured-actions">
        {installed ? (m.model === active ? <span className="connection"><Check aria-hidden="true" /> In Verwendung</span>
          : <button type="button" className="primary" disabled={busy} onClick={() => void use(m.model)}>Verwenden</button>)
          : <button type="button" disabled={downloading || busy || !engine || !space || fit === "too_big"}
            onClick={() => void download(m.repo, m.quant)}><Download aria-hidden="true" /> Laden</button>}
      </div>
    </li>;
  }

  function variantsView() {
    if (details === "loading" || !details) return <p className="local-scan" role="status"><span className="spinner" aria-hidden="true" />Lade Varianten …</p>;
    const best = recommendedVariant(details.variants, system, mode);
    return <section className="models-section">
      <button type="button" className="link-btn models-back" onClick={() => setDetails(null)}><ArrowLeft aria-hidden="true" /> Zurück zur Suche</button>
      <h3>{shortName(details.id)} <small className="muted">{authorOf(details.id)}</small></h3>
      <p className="muted">{[taskLabel(details.task), details.license ? `Lizenz: ${details.license}` : ""].filter(Boolean).join(" · ")}{" "}
        <button type="button" className="link-btn" onClick={() => openUrl(`https://huggingface.co/${details.id}`)}>Auf Hugging Face ansehen ↗</button></p>
      {details.gated && <p className="local-error">Für dieses Modell muss man auf Hugging Face erst den Bedingungen zustimmen. James kann es ohne Anmeldung meist nicht laden.</p>}
      {details.variants.length === 0 ? <p className="muted">Keine ladbare Variante gefunden.</p>
        : <>
          <p className="muted">Kleinere Varianten (Q3, Q4) sind schneller und brauchen weniger Speicher; größere (Q6, Q8) sind etwas genauer.</p>
          <ul className="models-list">{details.variants.map(v => {
            const fit = modelFit(v.size, system, mode);
            const space = hasSpace(v.size, system?.disk_free ?? 0);
            const file = variantFile(details.id, v.quant, files)?.file;
            return <li key={v.model} className={best?.model === v.model ? "recommended" : ""}>
              <span className="models-name"><strong>{v.quant || "GGUF"}{best?.model === v.model && <em className="models-badge">Empfohlen</em>}</strong>
                <small>{formatBytes(v.size)}{v.parts > 1 ? ` · ${v.parts} Teile` : ""}{FIT_LABEL[fit] ? ` · ` : ""}{FIT_LABEL[fit] && <span className={`fit fit-${fit}`}>{FIT_LABEL[fit]}</span>}{!space ? " · Zu wenig Platz auf der Festplatte" : ""}</small></span>
              <span className="setting-actions">
                {file ? (file === active ? <span className="connection"><Check aria-hidden="true" /> In Verwendung</span>
                  : <button type="button" disabled={busy} onClick={() => void use(file)}>Verwenden</button>)
                  : <button type="button" className={best?.model === v.model ? "primary" : ""} disabled={downloading || busy || !engine || !space || fit === "too_big"} onClick={() => void download(details.id, v.quant)}>Laden</button>}
              </span>
            </li>;
          })}</ul>
        </>}
    </section>;
  }
}
