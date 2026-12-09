import { Gauge, Zap } from "lucide-react";
import { useState } from "react";
import { getBackend } from "./backend";
import { useStore } from "./store";
import {
  MAX_PRICE, MAX_WATTS, MEASUREMENT_LABEL, MIN_WATTS, averageGpuWatts, clampPrice, clampWatts, costEuro, formatDuration, formatEnergy,
  formatEuro, formatTokens, formatWatts, ledMinutes, measurement, powerPrice, powerWatts, tokensPerSecond, totalEnergyWh, type UsageTotals,
} from "./usageLogic";

export const isLocalProvider = (provider: string) => provider === "lmstudio" || provider === "ollama";

/** Kurzanzeige in der Seitenleiste: was das lokale Modell heute gerechnet hat. */
export function UsageBadge({ onOpen }: { onOpen: () => void }) {
  const usage = useStore(s => s.localUsage);
  const settings = useStore(s => s.settings);
  // Ein Kern ohne Zähler meldet nichts; dann bleibt die Anzeige weg.
  if (!usage || !isLocalProvider(settings.provider)) return null;
  const today = usage.today;
  const tokens = today.prompt_tokens + today.completion_tokens;
  const wh = totalEnergyWh(today, powerWatts(settings));
  const how = MEASUREMENT_LABEL[measurement(today)];
  return <button type="button" className="usage-badge" onClick={onOpen} title={`Verbrauch des lokalen KI-Modells${how ? ` (Energie ${how})` : ""}`} aria-label="Verbrauch des lokalen KI-Modells anzeigen">
    <Zap aria-hidden="true" />
    <span><small>{tokens ? `Heute lokal · ${formatTokens(tokens)} Tokens` : "Heute lokal gerechnet"}</small>
      <strong>{tokens ? formatEnergy(wh) : "Noch nichts"}</strong></span>
  </button>;
}

function Row({ label, totals, watts, price }: { label: string; totals: UsageTotals; watts: number; price: number }) {
  const wh = totalEnergyWh(totals, watts);
  return <tr>
    <th scope="row">{label}</th>
    <td>{totals.requests.toLocaleString("de-AT")}</td>
    <td>{formatTokens(totals.prompt_tokens + totals.completion_tokens)}</td>
    <td>{formatDuration(totals.ms)}</td>
    <td>{formatEnergy(wh)}</td>
    <td>{formatEuro(costEuro(wh, price))}</td>
  </tr>;
}

type DetailsProps = { draft: any; update: (name: string, value: unknown) => void };

/** Einstellungsbereich „Verbrauch“: Tokens, Rechenzeit, Energie und Stromkosten. */
export function UsageDetails({ draft, update }: DetailsProps) {
  const usage = useStore(s => s.localUsage);
  const [error, setError] = useState("");
  const [confirmReset, setConfirmReset] = useState(false);
  const heading = <h3><Gauge aria-hidden="true" /> Verbrauch der lokalen KI</h3>;
  if (!usage) return <>{heading}<div className="setting-card"><p className="muted">Diese James-Version zählt den Verbrauch noch nicht.</p></div></>;
  const watts = powerWatts(draft);
  const price = powerPrice(draft);
  const total = usage.total;
  const totalWh = totalEnergyWh(total, watts);
  const how = measurement(total);
  const gpuWatts = averageGpuWatts(total);
  const last = usage.last;
  const speed = tokensPerSecond(last);
  const lastWh = last ? (last.gpu_mj !== null ? last.gpu_mj / 3_600_000 : last.ms / 3_600_000 * watts) : 0;
  const reset = async () => {
    setError("");
    try { const b = await getBackend(); useStore.setState({ localUsage: await b.resetLocalUsage() }); setConfirmReset(false); }
    catch (e) { setError(e instanceof Error ? e.message : String(e)); }
  };
  const minutes = Math.max(1, Math.round(ledMinutes(totalWh)));
  return <>
    {heading}
    <p>So viel hat dein PC für James gerechnet, wenn das Modell über Ollama oder LM Studio lief. Cloud-Anbieter zählen hier nicht mit.</p>
    <div className="usage-hero" role="status">
      <div><small>Energie{how !== "none" && ` · ${MEASUREMENT_LABEL[how]}`}</small><strong>{formatEnergy(totalWh)}</strong><span>{formatEuro(costEuro(totalWh, price))} Strom</span></div>
      <div><small>Tokens</small><strong>{formatTokens(total.prompt_tokens + total.completion_tokens)}</strong>
        <span>{formatTokens(total.prompt_tokens)} gelesen · {formatTokens(total.completion_tokens)} geschrieben</span></div>
      <div><small>Rechenzeit</small><strong>{formatDuration(total.ms)}</strong>
        <span>{total.requests.toLocaleString("de-AT")} {total.requests === 1 ? "Anfrage" : "Anfragen"}</span></div>
    </div>
    {last && <p className="muted">Letzte Antwort: {formatTokens(last.completion_tokens)} Tokens in {(last.ms / 1000).toLocaleString("de-AT", { maximumFractionDigits: 1 })} s
      {speed ? ` (${speed.toLocaleString("de-AT", { maximumFractionDigits: 0 })} Tokens/s)` : ""} · {formatEnergy(lastWh)} {last.gpu_mj !== null ? "gemessen" : "geschätzt"}.</p>}
    {totalWh > 0 && <p className="muted">Insgesamt etwa so viel wie {minutes.toLocaleString("de-AT")} {minutes === 1 ? "Minute" : "Minuten"} Licht einer 10-Watt-LED-Lampe.</p>}
    <table className="usage-table">
      <thead><tr><th scope="col">Zeitraum</th><th scope="col">Anfragen</th><th scope="col">Tokens</th><th scope="col">Rechenzeit</th><th scope="col">Energie</th><th scope="col">Kosten</th></tr></thead>
      <tbody>
        <Row label="Heute" totals={usage.today} watts={watts} price={price} />
        <Row label="Dieser Monat" totals={usage.month} watts={watts} price={price} />
        <Row label="Insgesamt" totals={usage.total} watts={watts} price={price} />
      </tbody>
    </table>
    {total.since && <p className="muted">Gezählt seit {new Date(`${total.since}T12:00:00`).toLocaleDateString("de-AT")}.
      {total.estimated > 0 && ` Bei ${total.estimated.toLocaleString("de-AT")} ${total.estimated === 1 ? "Anfrage" : "Anfragen"} nannte der Server keine Tokenzahl; sie ist aus der Textlänge geschätzt.`}</p>}
    <div className="setting-card"><h4>So rechnet James</h4>
      {gpuWatts !== null
        ? <p>James liest den Energiezähler deiner NVIDIA-Grafikkarte vor und nach jeder Antwort. Beim Rechnen brauchte sie im Schnitt {formatWatts(gpuWatts)}. Prozessor, Arbeitsspeicher und Netzteil sind darin nicht enthalten.{how === "partly" && " Für Antworten ohne Messung gilt die Leistung unten."}</p>
        : <p>Energie = Leistung deines PCs beim Rechnen × Rechenzeit. Mit einer NVIDIA-Grafikkarte misst James die Energie selbst; sonst trag hier einen Schätzwert ein. Grafikkarte und Prozessor unter Last brauchen meist 60 bis 350 Watt.</p>}
      <div className="settings-grid">
        <label>{gpuWatts !== null ? "Leistung ohne Messung (Watt)" : "Leistung beim Rechnen (Watt)"}<input type="number" min={MIN_WATTS} max={MAX_WATTS} step={5} value={draft.power_watts ?? watts}
          onChange={e => update("power_watts", e.target.value === "" ? "" : Number(e.target.value))} onBlur={e => update("power_watts", clampWatts(e.target.value))} /></label>
        <label>Strompreis (Euro je kWh)<input type="number" min={0} max={MAX_PRICE} step={0.01} value={draft.power_price ?? price}
          onChange={e => update("power_price", e.target.value === "" ? "" : Number(e.target.value))} onBlur={e => update("power_price", clampPrice(e.target.value))} /></label>
      </div>
      {how !== "measured" && <div className="setting-actions">
        {([["Laptop", 60], ["Desktop-PC", 120], ["Gaming-PC", 300]] as const).map(([label, value]) =>
          <button type="button" key={label} aria-pressed={watts === value} onClick={() => update("power_watts", value)}>{label} · {value} W</button>)}
      </div>}
      {total.requests > 0 && <div className="setting-actions">
        {!confirmReset ? <button type="button" className="link-btn" onClick={() => setConfirmReset(true)}>Zähler zurücksetzen</button>
          : <><span className="muted">Alle gezählten Werte löschen?</span><button type="button" onClick={() => void reset()}>Ja, zurücksetzen</button><button type="button" onClick={() => setConfirmReset(false)}>Abbrechen</button></>}
      </div>}
      {error && <p className="settings-error" role="alert">{error}</p>}
    </div>
  </>;
}
