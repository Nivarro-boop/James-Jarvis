import { useEffect, useState } from "react";
import { getBackend, type EngineState } from "./backend";
import { FEATURED, STANDARD_MODEL, formatBytes, modelTitle } from "./modelsLogic";
import { useStore } from "./store";

const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);
const STANDARD = FEATURED.find(m => m.model === STANDARD_MODEL)!;
const standardSize = `${(STANDARD.size / 1e9).toLocaleString("de-AT", { maximumFractionDigits: 1 })} GB`;

/**
 * KI direkt in James (eingebaute Engine): zeigt, ob das gewählte Modell auf dem PC liegt, und lädt
 * das Standardmodell nur auf Knopfdruck. Startet kein anderes Programm und lädt nichts in den Speicher.
 */
export function EngineSetup({ model, onModel, onReady, onModels, onboarding }: {
  model: string;
  onModel: (file: string) => void;
  onReady: (ready: boolean) => void;
  onModels?: () => void;
  onboarding: boolean;
}) {
  const [engine, setEngine] = useState<EngineState | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const progress = useStore(s => s.modelDownload);
  const files = (engine?.files ?? []).filter(f => !f.incomplete);
  const chosen = model || STANDARD_MODEL;
  const ready = files.some(f => f.file === chosen);
  // Läuft schon ein Download aus dem Modelle-Fenster, zeigt die Karte ihn auch an.
  const elsewhere = !busy && !!engine?.pulling && engine.pulling.kind !== "compress";
  const downloading = busy || elsewhere;
  const loadingName = elsewhere && engine?.pulling ? modelTitle(engine.pulling.model) : STANDARD.name;

  const load = async () => {
    try { setEngine(await (await getBackend()).engineModels()); }
    catch (e) { setError(messageOf(e)); }
  };
  useEffect(() => { void load(); }, []);
  // Fremden Download nachverfolgen, bis er fertig ist.
  useEffect(() => {
    if (!elsewhere) return;
    const timer = window.setInterval(() => void load(), 3000);
    return () => window.clearInterval(timer);
  }, [elsewhere]);
  useEffect(() => { onReady(ready); }, [ready]);
  // Liegt das gewählte Modell nicht hier, aber ein anderes: das nehmen.
  useEffect(() => {
    if (engine && !ready && files.length > 0) onModel(files.some(f => f.file === STANDARD_MODEL) ? STANDARD_MODEL : files[0].file);
  }, [engine]);

  const download = async () => {
    setBusy(true); setError("");
    try {
      const file = await (await getBackend()).engineDownload(STANDARD.repo, STANDARD.quant);
      onModel(file);
    } catch (e) { setError(messageOf(e)); }
    finally { setBusy(false); await load(); }
  };
  const cancel = () => void getBackend().then(b => b.modelsCancel()).catch(e => setError(messageOf(e)));

  return <div className="setting-card local-model setup-local" role="status">
    {!onboarding && <h4>KI auf diesem PC{ready ? <span className="connection">Bereit</span> : <span className="connection bad">Modell fehlt</span>}</h4>}
    <p className="muted">Läuft direkt in James, ohne Ollama und ohne Server. Das Modell belegt erst bei einer Frage Arbeitsspeicher und wird nach einer Pause wieder freigegeben.</p>
    {!engine ? <span className="local-scan"><span className="spinner" aria-hidden="true" />Prüfe Modelle …</span>
      : downloading ? <span className="local-scan">{progress !== null
        ? <><progress className="voice-progress" max={1} value={progress} aria-label={`${loadingName} wird geladen`} />Lade {loadingName} · {Math.floor(progress * 100)} %</>
        : <><span className="spinner" aria-hidden="true" />Lade {loadingName}{elsewhere ? "" : ` (${standardSize}, einmalig)`} …</>}
        <button type="button" className="link-btn" onClick={cancel}>Abbrechen</button></span>
      : ready ? <span className="connection">Bereit · {modelTitle(chosen)}</span>
      : <div className="setting-actions">
        <button type="button" className="primary" onClick={() => void download()}>{STANDARD.name} laden ({standardSize}, einmalig)</button>
      </div>}
    {error && <p className="local-error">{error}</p>}
    {files.length > 1 && <label>Modell<select value={chosen} onChange={e => onModel(e.target.value)}>
      {files.map(f => <option key={f.file} value={f.file}>{modelTitle(f.file)} · {formatBytes(f.size)}</option>)}</select></label>}
    {onModels && !onboarding && <div className="setting-actions"><button type="button" onClick={onModels}>Weitere Modelle (Hugging Face) …</button></div>}
  </div>;
}
