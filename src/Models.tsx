import { useEffect, useRef, useState } from "react";
import { ArrowLeft, Check, Cpu, Download, Heart, Image as ImageIcon, Layers, MemoryStick, RotateCcw, Search, Shrink, Sparkles, Trash2, X } from "lucide-react";
import { getBackend, type HubDetails, type HubModel, type LoadedModel, type OllamaState } from "./backend";
import { FEATURED, FIT_LABEL, MEMORY_MODES, asMemoryMode, authorOf, compressOptions, compressible, featuredPick, fitLabel, modelTitle, standardModel, formatBytes, formatCount, hasSpace, isTight, memoryNeed, memorySaving, modelFit, ramNeeded, recommendedVariant, shortName, taskLabel, type FeaturedModel, type MemoryMode } from "./modelsLogic";
import { useStore } from "./store";
import { useWorkspaceDialog } from "./workspaceDialog";
import "./history.css";

const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);
const SORTS: [string, string][] = [["trending", "Beliebt gerade"], ["downloads", "Meiste Downloads"], ["likes", "Meiste Likes"], ["updated", "Neueste"]];
const OLLAMA_DOWNLOAD = "https://ollama.com/download/windows";
/** Downloadgröße wie bei Ollama (Dezimal-GB), damit die Zahlen übereinstimmen. */
const downloadSize = (bytes: number) => `${(bytes / 1e9).toLocaleString("de-AT", { maximumFractionDigits: bytes >= 10e9 ? 0 : 1 })} GB`;

/**
 * Sprachmodelle für diesen PC: empfohlene Modelle aus Ollamas Bibliothek (etwa GPT-OSS) und Suche auf Hugging Face.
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
  const [pullKind, setPullKind] = useState<"pull" | "compress">("pull");
  const [loaded, setLoaded] = useState<LoadedModel[]>([]);
  const [compressFor, setCompressFor] = useState("");
  const [confirmDelete, setConfirmDelete] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const searchGeneration = useRef(0);
  const detailGeneration = useRef(0);
  const active = settings.provider === "ollama" ? settings.models?.ollama ?? "" : "";
  const mode = asMemoryMode(settings.memory_mode);

  const loadInstalled = async () => {
    try {
      const b = await getBackend();
      const state = await b.modelsInstalled();
      setOllama(state);
      if (state.pulling) { setPulling(state.pulling.model); setPullKind(state.pulling.kind ?? "pull"); }
      setLoaded(state.running ? await b.modelsLoaded() : []);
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
    setPulling(model); setPullKind("pull"); setError(""); setNotice("");
    try {
      await (await getBackend()).modelsPull(model);
      setNotice(`${modelTitle(model)} ist geladen. Mit „Verwenden“ antwortet James ab jetzt damit.`);
    } catch (e) { setError(messageOf(e)); }
    finally { setPulling(""); await loadInstalled(); }
  };
  const compress = async (model: string, quant: string) => {
    setCompressFor(""); setPulling(model); setPullKind("compress"); setError(""); setNotice("");
    try {
      const name = await (await getBackend()).modelsCompress(model, quant);
      setNotice(`Fertig: ${modelTitle(name)} ist die komprimierte Fassung von ${modelTitle(model)}. Mit „Verwenden“ antwortet James damit; das Original kannst du danach löschen.`);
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
  }, `James antwortet jetzt mit ${modelTitle(name)}.`);
  const remove = (name: string) => act(async () => {
    await (await getBackend()).modelsDelete(name);
    setConfirmDelete("");
    await loadInstalled();
  }, `${modelTitle(name)} gelöscht.`);
  const chooseMode = (next: MemoryMode) => act(async () => {
    const b = await getBackend();
    await b.saveSettings({ ...useStore.getState().settings, memory_mode: next });
    const boot = await b.bootstrap();
    useStore.getState().updateSettings(boot.settings);
  }, next === "normal" ? "Sparmodus aus." : `Sparmodus „${MEMORY_MODES.find(m => m.id === next)?.title}“ ist an. Er gilt ab der nächsten Antwort.`);
  const unload = () => act(async () => {
    const count = await (await getBackend()).modelsUnload();
    setLoaded([]);
    if (count === 0) throw new Error("Es war kein Modell geladen.");
  }, "Speicher freigegeben. Die nächste Antwort lädt das Modell wieder.");
  const restart = () => act(async () => {
    await (await getBackend()).ollamaRestart();
    await loadInstalled();
  }, "Ollama läuft wieder, jetzt mit komprimiertem Gesprächsspeicher.");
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
      {system && system.ram > 0 && <dl className="models-system" aria-label="Dieser PC">
        <div><dt>Grafikkarte</dt><dd>{system.vram > 0 ? formatBytes(system.vram) : "keine erkannt"}</dd></div>
        <div><dt>Arbeitsspeicher</dt><dd>{formatBytes(system.ram)}</dd></div>
        {system.disk_free > 0 && <div><dt>Frei für Modelle</dt><dd>{formatBytes(system.disk_free)}</dd></div>}
      </dl>}
      {ollama && !ollama.installed && <div className="setting-card local-install">
        <h4>Ollama fehlt</h4>
        <p>Modelle laufen mit dem kostenlosen Programm Ollama. Installieren, zurückkommen, fertig.</p>
        <div className="setting-actions"><button type="button" className="primary" onClick={() => openUrl(OLLAMA_DOWNLOAD)}>Ollama herunterladen ↗</button>
          <button type="button" onClick={() => void loadInstalled()}>Erneut prüfen</button></div>
      </div>}

      {downloading && <div className="setting-card models-progress" role="status">
        <strong>{pullKind === "compress" ? "Komprimiere" : "Lade"} {modelTitle(pulling)}</strong>
        {pullKind === "compress" ? <span className="local-scan"><span className="spinner" aria-hidden="true" />Kann je nach Größe einige Minuten dauern …</span>
          : progress !== null ? <><progress className="voice-progress" max={1} value={progress} aria-label="Fortschritt" /><span>{Math.floor(progress * 100)} %</span></>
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
              <span className="models-name"><strong>{modelTitle(m.name)}</strong>
                <small>{[m.params, m.quant, formatBytes(m.size), m.chat ? "" : "kein Chatmodell"].filter(Boolean).join(" · ")}</small></span>
              {confirmDelete === m.name ? <span className="setting-actions">
                <button type="button" className="danger" disabled={busy} onClick={() => void remove(m.name)}>Wirklich löschen</button>
                <button type="button" disabled={busy} onClick={() => setConfirmDelete("")}>Nein</button></span>
                : compressFor === m.name ? <span className="setting-actions compress-choice">
                  {compressOptions(m.size, m.quant).map(o => <button type="button" key={o.quant} disabled={busy || downloading}
                    onClick={() => void compress(m.name, o.quant)} title={`Neues Modell mit etwa ${formatBytes(o.size)} statt ${formatBytes(m.size)}`}>
                    {o.label} · {formatBytes(o.size)}</button>)}
                  <button type="button" className="icon-btn" onClick={() => setCompressFor("")} aria-label="Nicht komprimieren" title="Abbrechen"><X /></button></span>
                : <span className="setting-actions">
                  {m.name === active ? <span className="connection"><Check aria-hidden="true" /> In Verwendung</span>
                    : <button type="button" disabled={busy || !m.chat} onClick={() => void use(m.name)}>Verwenden</button>}
                  {compressible(m.quant) && <button type="button" disabled={busy || downloading} onClick={() => setCompressFor(m.name)}
                    title="Kleinere Fassung anlegen: braucht weniger Platz, Arbeits- und Grafikspeicher"><Shrink aria-hidden="true" /> Komprimieren</button>}
                  <button type="button" className="icon-btn" disabled={busy} onClick={() => setConfirmDelete(m.name)} aria-label={`${modelTitle(m.name)} löschen`} title="Löschen"><Trash2 /></button>
                </span>}
            </li>)}</ul>}
          {ollama.models.length > 0 && <p className="muted models-footnote">Komprimieren geht bei Modellen in F16, BF16 oder F32. Die empfohlenen Modelle sind schon komprimiert (meist 4 Bit) und lassen sich nicht weiter verkleinern.</p>}
          {ollama.running === false && <p className="muted">Ollama ist installiert, läuft aber gerade nicht. James startet es beim ersten Chat.</p>}
        </section>}

        {ollama?.installed && saverView()}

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

  function saverView() {
    return <section className="models-section" aria-labelledby="saver-title">
      <h3 id="saver-title">Speicher sparen <small>für Modelle über Ollama</small></h3>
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
      {mode !== "normal" && ollama?.running && <p className="saver-hint">
        Den Gesprächsspeicher komprimiert Ollama nur, wenn James es startet. Lief Ollama schon vorher, einmal neu starten.
        <button type="button" className="link-btn" disabled={busy || downloading} onClick={() => void restart()}><RotateCcw aria-hidden="true" /> Ollama neu starten</button>
      </p>}
      {ollama?.running && <div className="loaded-card">
        <MemoryStick aria-hidden="true" />
        {loaded.length === 0 ? <span className="muted">Gerade ist kein Modell geladen. Grafik- und Arbeitsspeicher sind frei.</span>
          : <span className="loaded-list">{loaded.map(l => <span key={l.model}><strong>{modelTitle(l.name)}</strong> belegt{" "}
            {[l.vram > 0 ? `${formatBytes(l.vram)} Grafikspeicher` : "", l.size - l.vram > 0 ? `${formatBytes(l.size - l.vram)} Arbeitsspeicher` : ""].filter(Boolean).join(" und ")}</span>)}</span>}
        {loaded.length > 0 && <button type="button" disabled={busy} onClick={() => void unload()}>Jetzt freigeben</button>}
      </div>}
    </section>;
  }

  function featuredView() {
    const standard = standardModel(system, mode);
    // Stärker als der Standard und läuft hier trotzdem flüssig: als Hinweis markiert.
    const strongest = featuredPick(FEATURED, system, mode)?.model;
    return <section className="models-section" aria-labelledby="featured-title">
      <h3 id="featured-title">Empfohlene Modelle <small>laufen komplett auf diesem PC, ohne Internet</small></h3>
      {/* Der Standard steht vorn, der Rest von groß nach klein. */}
      <ul className="featured-grid">{[...FEATURED].sort((a, b) => Number(b.model === standard) - Number(a.model === standard))
        .map(m => featuredCard(m, m.model === standard, m.model === strongest && m.model !== standard))}</ul>
    </section>;
  }

  function featuredCard(m: FeaturedModel, picked: boolean, strongest: boolean) {
    const fit = modelFit(m.size, system, mode);
    const space = hasSpace(m.size, system?.disk_free ?? 0);
    const installed = installedNames.has(m.model);
    const label = fitLabel(fit, !!m.active);
    const missingRam = ramNeeded(m.size, system, mode);
    const tight = isTight(m.size, system, mode);
    return <li key={m.model} className={`featured-card${picked ? " picked" : ""}${m.model === active ? " active" : ""}${fit === "too_big" ? " too-big" : ""}`}>
      <div className="featured-head">
        <span className="featured-title"><strong>{m.name}</strong><small>{m.maker}</small></span>
        {picked && <em className="models-badge"><Sparkles aria-hidden="true" /> Standard</em>}
        {strongest && <em className="models-badge subtle">Stärkstes für diesen PC</em>}
      </div>
      <p className="featured-about">{m.about}</p>
      <ul className="featured-facts" aria-label="Eigenschaften">
        <li title="Parameter"><Cpu aria-hidden="true" />{m.params}</li>
        {m.active && <li title={`Mixture of Experts: rechnet pro Wort nur mit ${m.active} Parametern und ist deshalb schneller, als die Größe vermuten lässt.`}><Layers aria-hidden="true" />aktiv {m.active}</li>}
        {m.vision && <li title="Versteht auch Bilder"><ImageIcon aria-hidden="true" />Bilder</li>}
        <li title="Download"><Download aria-hidden="true" />{downloadSize(m.size)}</li>
      </ul>
      {label && <p className={`featured-fit fit-${fit === "mixed" && m.active ? "smooth" : fit}`}><span className="fit-dot" aria-hidden="true" />{label}{tight ? " · knapp" : ""}</p>}
      {tight && <p className="featured-hint">Belegt fast den ganzen Speicher. Große Programme vorher schließen.</p>}
      {fit === "too_big" && system && <p className="featured-hint">
        Braucht rund {Math.ceil(memoryNeed(m.size, mode) / 1024 ** 3)} GB Grafik- und Arbeitsspeicher zusammen; dieser PC hat {system.vram > 0 ? `${formatBytes(system.vram)} + ` : ""}{formatBytes(system.ram)}.
        {missingRam ? ` Mit ${missingRam} GB Arbeitsspeicher würde es laufen.` : ""}
      </p>}
      {!space && !installed && <p className="featured-hint">Auf der Festplatte fehlen noch rund {downloadSize(m.size * 1.05 + 2e9 - (system?.disk_free ?? 0))}.</p>}
      <div className="featured-actions">
        {installed ? (m.model === active ? <span className="connection"><Check aria-hidden="true" /> In Verwendung</span>
          : <button type="button" className="primary" disabled={busy} onClick={() => void use(m.model)}>Verwenden</button>)
          : <button type="button" className={picked ? "primary" : ""} disabled={downloading || busy || !ollama?.installed || !space || fit === "too_big"}
            onClick={() => void pull(m.model)}><Download aria-hidden="true" /> Laden</button>}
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
      {details.gated && <p className="local-error">Für dieses Modell muss man auf Hugging Face erst den Bedingungen zustimmen. Ollama kann es ohne Anmeldung meist nicht laden.</p>}
      {details.variants.length === 0 ? <p className="muted">Keine ladbare Variante gefunden.</p>
        : <>
          <p className="muted">Kleinere Varianten (Q3, Q4) sind schneller und brauchen weniger Speicher; größere (Q6, Q8) sind etwas genauer.</p>
          <ul className="models-list">{details.variants.map(v => {
            const fit = modelFit(v.size, system, mode);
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
