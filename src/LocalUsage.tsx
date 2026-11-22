import { Gauge, Zap } from "lucide-react";
import { useState } from "react";
import { getBackend } from "./backend";
import { useStore } from "./store";
import {
  costEuro, energyWh, formatDuration, formatEnergy, formatEuro, formatTokens, ledMinutes, powerPrice, powerWatts, tokensPerSecond,
  type UsageTotals,
} from "./usageLogic";

export const isLocalProvider = (provider: string) => provider === "lmstudio" || provider === "ollama";

/** Kurzanzeige in der Seitenleiste: was das lokale Modell heute gerechnet hat. */
export function UsageBadge({ onOpen }: { onOpen: () => void }) {
  const usage = useStore(s => s.localUsage);
  const settings = useStore(s => s.settings);
  if (!isLocalProvider(settings.provider)) return null;
  const today = usage?.today;
  const tokens = today ? today.prompt_tokens + today.completion_tokens : 0;
  const wh = energyWh(today?.ms ?? 0, powerWatts(settings));
  return <button type="button" className="usage-badge" onClick={onOpen} title="Verbrauch des lokalen KI-Modells" aria-label="Verbrauch des lokalen KI-Modells anzeigen">
    <Zap aria-hidden="true" />
    <span><small>{tokens ? `Heute lokal · ${formatTokens(tokens)} Tokens` : "Heute lokal gerechnet"}</small>
      <strong>{tokens ? formatEnergy(wh) : "Noch nichts"}</strong></span>
  </button>;
}

function Row({ label, totals, watts, price }: { label: string; totals: UsageTotals; watts: number; price: number }) {
  const wh = energyWh(totals.ms, watts);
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
  const watts = powerWatts(draft);
  const price = powerPrice(draft);
  const total = usage?.total;
  const totalWh = energyWh(total?.ms ?? 0, watts);
  const speed = tokensPerSecond(usage?.last ?? null);
  const reset = async () => {
    setError("");
    try { const b = await getBackend(); useStore.setState({ localUsage: await b.resetLocalUsage() }); setConfirmReset(false); }
    catch (e) { setError(e instanceof Error ? e.message : String(e)); }
  };
  const estimated = total?.estimated ?? 0;
  return <>
    <h3><Gauge aria-hidden="true" /> Verbrauch der lokalen KI</h3>
    <p>So viel hat dein PC für James gerechnet, wenn das Modell über LM Studio oder Ollama lief. Cloud-Anbieter zählen hier nicht mit.</p>
    {!usage ? <div className="setting-card"><p className="muted">Diese James-Version meldet noch keinen Verbrauch.</p></div> : <>
      <div className="usage-hero" role="status">
        <div><small>Insgesamt</small><strong>{formatEnergy(totalWh)}</strong><span>{formatEuro(costEuro(totalWh, price))} Strom</span></div>
        <div><small>Tokens</small><strong>{formatTokens((total?.prompt_tokens ?? 0) + (total?.completion_tokens ?? 0))}</strong>
          <span>{formatTokens(total?.completion_tokens ?? 0)} geschrieben</span></div>
        <div><small>Rechenzeit</small><strong>{formatDuration(total?.ms ?? 0)}</strong>
          <span>{speed ? `zuletzt ${speed.toLocaleString("de-AT", { maximumFractionDigits: 0 })} Tokens/s` : `${(total?.requests ?? 0).toLocaleString("de-AT")} Anfragen`}</span></div>
      </div>
      {totalWh > 0 && (() => {
        const minutes = Math.max(1, Math.round(ledMinutes(totalWh)));
        return <p className="muted">Das entspricht etwa {minutes.toLocaleString("de-AT")} {minutes === 1 ? "Minute" : "Minuten"} Licht einer 10-Watt-LED-Lampe.</p>;
      })()}
      <table className="usage-table">
        <thead><tr><th scope="col">Zeitraum</th><th scope="col">Anfragen</th><th scope="col">Tokens</th><th scope="col">Rechenzeit</th><th scope="col">Energie</th><th scope="col">Kosten</th></tr></thead>
        <tbody>
          <Row label="Heute" totals={usage.today} watts={watts} price={price} />
          <Row label="Dieser Monat" totals={usage.month} watts={watts} price={price} />
          <Row label="Insgesamt" totals={usage.total} watts={watts} price={price} />
        </tbody>
      </table>
      {usage.total.since && <p className="muted">Gezählt seit {new Date(usage.total.since).toLocaleDateString("de-AT")}.{estimated > 0 && ` Bei ${estimated.toLocaleString("de-AT")} ${estimated === 1 ? "Anfrage" : "Anfragen"} nannte der Server keine Tokenzahl; sie ist aus der Textlänge geschätzt.`}</p>}
    </>}
    <div className="setting-card"><h4>Berechnung</h4>
      <p>Energie = Leistung deines PCs beim Rechnen × Rechenzeit. Die Leistung misst James nicht selbst; trag einen Schätzwert ein. Grafikkarte und Prozessor unter Last brauchen meist 60 bis 350 Watt.</p>
      <div className="settings-grid">
        <label>Leistung beim Rechnen (Watt)<input type="number" min={5} max={3000} step={5} value={draft.power_watts ?? watts}
          onChange={e => update("power_watts", Math.round(Number(e.target.value)) || 0)} /></label>
        <label>Strompreis (Euro je kWh)<input type="number" min={0} max={5} step={0.01} value={draft.power_price ?? price}
          onChange={e => update("power_price", Number(e.target.value) || 0)} /></label>
      </div>
      <div className="setting-actions">
        {[["Laptop", 60], ["Desktop-PC", 120], ["Gaming-PC", 300]].map(([label, value]) =>
          <button type="button" key={label} aria-pressed={watts === value} onClick={() => update("power_watts", value)}>{label} · {value} W</button>)}
      </div>
      {usage && (usage.total.requests > 0) && <div className="setting-actions">
        {!confirmReset ? <button type="button" className="link-btn" onClick={() => setConfirmReset(true)}>Zähler zurücksetzen</button>
          : <><span className="muted">Alle gezählten Werte löschen?</span><button type="button" onClick={() => void reset()}>Ja, zurücksetzen</button><button type="button" onClick={() => setConfirmReset(false)}>Abbrechen</button></>}
      </div>}
      {error && <p className="settings-error" role="alert">{error}</p>}
    </div>
  </>;
}
