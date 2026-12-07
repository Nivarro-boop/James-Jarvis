import { useEffect, useRef, useState } from "react";
import { ArrowLeft, Check, Download, Heart, Search, Trash2, X } from "lucide-react";
import { getBackend, type HubDetails, type HubModel, type OllamaState } from "./backend";
import { FIT_LABEL, authorOf, formatBytes, formatCount, hasSpace, modelFit, recommendedVariant, shortName, taskLabel } from "./modelsLogic";
import { useStore } from "./store";
import { useWorkspaceDialog } from "./workspaceDialog";
import "./history.css";

const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);
const SORTS: [string, string][] = [["trending", "Beliebt gerade"], ["downloads", "Meiste Downloads"], ["likes", "Meiste Likes"], ["updated", "Neueste"]];
const OLLAMA_DOWNLOAD = "https://ollama.com/download/windows";

/**
 * Sprachmodelle von Hugging Face suchen und mit Ollama auf diesen PC laden.
 * Gezeigt werden nur GGUF-Modelle, die Ollama direkt starten kann.
 */
export function Models({ onClose }: { onClose: () => void }) {
  const dialog = useWorkspaceDialog();
  const settings = useStore(s => s.settings);
  const progress = useStore(s => s.modelDownload);
  const [ollama, setOllama] = useState<OllamaState | null>(null);
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState("trending");
  const [results, setResults] = useState<HubModel[] | null>(null);
  const [searchError, setSearchError] = useState("");
  const [details, setDetails] = useState<HubDetails | "loading" | null>(null);
  const [pulling, setPulling] = useState("");
  const [confirmDelete, setConfirmDelete] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const searchGeneration = useRef(0);
  const detailGeneration = useRef(0);
  const active = settings.provider === "ollama" ? settings.models?.ollama ?? "" : "";

  const loadInstalled = async () => {
    try {
      const state = await (await getBackend()).modelsInstalled();
      setOllama(state);
      if (state.pulling) setPulling(state.pulling.model);
    } catch (e) { setError(messageOf(e)); }
  };
  useEffect(() => { void loadInstalled(); }, []);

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

  const pull = async (model: string) => {
    setPulling(model); setError(""); setNotice("");
    try {
      await (await getBackend()).modelsPull(model);
      setNotice(`${shortName(model)} ist geladen. Mit „Verwenden“ antwortet James ab jetzt damit.`);
    } catch (e) { setError(messageOf(e)); }
    finally { setPulling(""); await loadInstalled(); }
  };
  const cancel = async () => { try { await (await getBackend()).modelsCancel(); } catch (e) { setError(messageOf(e)); } };

  const act = async (action: () => Promise<void>, done: string) => {
    setBusy(true); setError(""); setNotice("");
    try { await action(); setNotice(done); } catch (e) { setError(messageOf(e)); } finally { setBusy(false); }
  };
  const use = (name: string) => act(async () => {
    const b = await getBackend();
    const current = useStore.getState().settings;
    await b.saveSettings({ ...current, provider: "ollama", models: { ...current.models, ollama: name } });
    const boot = await b.bootstrap();
    useStore.getState().updateSettings(boot.settings);
  }, `James antwortet jetzt mit ${shortName(name)}.`);
  const remove = (name: string) => act(async () => {
    await (await getBackend()).modelsDelete(name);
    setConfirmDelete("");
    await loadInstalled();
  }, `${shortName(name)} gelöscht.`);
  const openUrl = (url: string) => void getBackend().then(b => b.openUrl(url)).catch(() => setError("Die Seite konnte nicht geöffnet werden."));

  const system = ollama?.system ?? null;
  const installedNames = new Set(ollama?.models.map(m => m.name) ?? []);
  const downloading = !!pulling;

  return <dialog ref={dialog} className="settings history models" aria-labelledby="models-title"
    onCancel={event => { event.preventDefault(); if (details) setDetails(null); else onClose(); }}>
    <div className="settings-heading">
      <h2 id="models-title">Modelle</h2>
      <button type="button" className="icon-btn" onClick={onClose} aria-label="Schließen"><X /></button>
    </div>
    <div className="settings-scroll models-scroll">
      {system && system.ram > 0 && <p className="muted models-system">Dieser PC: {system.vram > 0 ? `Grafikkarte ${formatBytes(system.vram)} · ` : "Keine passende Grafikkarte erkannt · "}Arbeitsspeicher {formatBytes(system.ram)}{system.disk_free > 0 ? ` · frei ${formatBytes(system.disk_free)}` : ""}</p>}
      {ollama && !ollama.installed && <div className="setting-card local-install">
        <h4>Ollama fehlt</h4>
        <p>Modelle laufen mit dem kostenlosen Programm Ollama. Installieren, zurückkommen, fertig.</p>
        <div className="setting-actions"><button type="button" className="primary" onClick={() => openUrl(OLLAMA_DOWNLOAD)}>Ollama herunterladen ↗</button>
          <button type="button" onClick={() => void loadInstalled()}>Erneut prüfen</button></div>
      </div>}

      {downloading && <div className="setting-card models-progress" role="status">
        <strong>Lade {shortName(pulling)}</strong>
        {progress !== null ? <><progress className="voice-progress" max={1} value={progress} aria-label="Fortschritt" /><span>{Math.floor(progress * 100)} %</span></>
          : <span className="local-scan"><span className="spinner" aria-hidden="true" />Startet …</span>}
        <button type="button" onClick={() => void cancel()}>Abbrechen</button>
      </div>}

      {error && <p className="settings-error" role="alert">{error}</p>}
      {notice && <p className="settings-notice" role="status">{notice}</p>}

      {details ? variantsView() : <>
        {ollama?.installed && <section className="models-section">
          <h3>Auf diesem PC</h3>
          {ollama.models.length === 0 ? <p className="muted">Noch keine Modelle. Unten eines suchen und laden.</p>
            : <ul className="models-list">{ollama.models.map(m => <li key={m.name} className={m.name === active ? "active" : ""}>
              <span className="models-name"><strong>{shortName(m.name)}</strong>
                <small>{[m.params, m.quant, formatBytes(m.size), m.chat ? "" : "kein Chatmodell"].filter(Boolean).join(" · ")}</small></span>
              {confirmDelete === m.name ? <span className="setting-actions">
                <button type="button" className="danger" disabled={busy} onClick={() => void remove(m.name)}>Wirklich löschen</button>
                <button type="button" disabled={busy} onClick={() => setConfirmDelete("")}>Nein</button></span>
                : <span className="setting-actions">
                  {m.name === active ? <span className="connection"><Check aria-hidden="true" /> In Verwendung</span>
                    : <button type="button" disabled={busy || !m.chat} onClick={() => void use(m.name)}>Verwenden</button>}
                  <button type="button" className="icon-btn" disabled={busy} onClick={() => setConfirmDelete(m.name)} aria-label={`${shortName(m.name)} löschen`} title="Löschen"><Trash2 /></button>
                </span>}
            </li>)}</ul>}
          {ollama.running === false && <p className="muted">Ollama ist installiert, läuft aber gerade nicht. James startet es beim ersten Chat.</p>}
        </section>}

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

  function variantsView() {
    if (details === "loading" || !details) return <p className="local-scan" role="status"><span className="spinner" aria-hidden="true" />Lade Varianten …</p>;
    const best = recommendedVariant(details.variants, system);
    return <section className="models-section">
      <button type="button" className="link-btn models-back" onClick={() => setDetails(null)}><ArrowLeft aria-hidden="true" /> Zurück zur Suche</button>
      <h3>{shortName(details.id)} <small className="muted">{authorOf(details.id)}</small></h3>
      <p className="muted">{[taskLabel(details.task), details.license ? `Lizenz: ${details.license}` : ""].filter(Boolean).join(" · ")}{" "}
        <button type="button" className="link-btn" onClick={() => openUrl(`https://huggingface.co/${details.id}`)}>Auf Hugging Face ansehen ↗</button></p>
      {details.gated && <p className="local-error">Für dieses Modell muss man auf Hugging Face erst den Bedingungen zustimmen. Ollama kann es ohne Anmeldung meist nicht laden.</p>}
      {details.variants.length === 0 ? <p className="muted">Keine ladbare Variante gefunden.</p>
        : <>
          <p className="muted">Kleinere Varianten (Q3, Q4) sind schneller und brauchen weniger Speicher; größere (Q6, Q8) sind etwas genauer.</p>
          <ul className="models-list">{details.variants.map(v => {
            const fit = modelFit(v.size, system);
            const space = hasSpace(v.size, system?.disk_free ?? 0);
            const installed = installedNames.has(v.model);
            return <li key={v.model} className={best?.model === v.model ? "recommended" : ""}>
              <span className="models-name"><strong>{v.quant}{best?.model === v.model && <em className="models-badge">Empfohlen</em>}</strong>
                <small>{formatBytes(v.size)}{v.parts > 1 ? ` · ${v.parts} Teile` : ""}{FIT_LABEL[fit] ? ` · ` : ""}{FIT_LABEL[fit] && <span className={`fit fit-${fit}`}>{FIT_LABEL[fit]}</span>}{!space ? " · Zu wenig Platz auf der Festplatte" : ""}</small></span>
              <span className="setting-actions">
                {installed ? (v.model === active ? <span className="connection"><Check aria-hidden="true" /> In Verwendung</span>
                  : <button type="button" disabled={busy} onClick={() => void use(v.model)}>Verwenden</button>)
                  : <button type="button" className={best?.model === v.model ? "primary" : ""} disabled={downloading || busy || !ollama?.installed || !space || fit === "too_big"} onClick={() => void pull(v.model)}>Laden</button>}
              </span>
            </li>;
          })}</ul>
        </>}
    </section>;
  }
}
