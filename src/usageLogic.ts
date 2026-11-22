// Verbrauch lokaler KI-Modelle: Tokens, Rechenzeit, geschätzte Energie und Stromkosten.

export type UsageTotals = {
  requests: number;
  prompt_tokens: number;
  completion_tokens: number;
  /** Rechenzeit der Anfragen in Millisekunden. */
  ms: number;
  /** Anfragen, deren Tokens aus der Textlänge geschätzt sind. */
  estimated: number;
  /** Erster Tag mit Verbrauch (YYYY-MM-DD) oder "". */
  since: string;
};

export type UsageSummary = {
  today: UsageTotals;
  month: UsageTotals;
  total: UsageTotals;
  last: { prompt_tokens: number; completion_tokens: number; ms: number; estimated: boolean } | null;
};

export const DEFAULT_WATTS = 120;
export const DEFAULT_PRICE = 0.3;

export const emptyTotals = (): UsageTotals => ({ requests: 0, prompt_tokens: 0, completion_tokens: 0, ms: 0, estimated: 0, since: "" });

/** Leistung des PCs beim Rechnen in Watt; ungültige Werte fallen auf den Standard zurück. */
export function powerWatts(settings: any): number {
  const watts = Number(settings?.power_watts);
  return Number.isFinite(watts) && watts >= 5 && watts <= 3000 ? watts : DEFAULT_WATTS;
}

/** Strompreis in Euro je kWh. */
export function powerPrice(settings: any): number {
  const price = Number(settings?.power_price);
  return Number.isFinite(price) && price >= 0 && price <= 5 ? price : DEFAULT_PRICE;
}

/** Energie in Wattstunden: Leistung mal Rechenzeit. */
export function energyWh(ms: number, watts: number): number {
  return Math.max(0, ms) / 3_600_000 * watts;
}

export function costEuro(wh: number, pricePerKwh: number): number {
  return wh / 1000 * pricePerKwh;
}

const de = (value: number, digits = 0) => value.toLocaleString("de-AT", { minimumFractionDigits: digits, maximumFractionDigits: digits });

export function formatTokens(tokens: number): string {
  if (tokens >= 1_000_000) return `${de(tokens / 1_000_000, 1)} Mio.`;
  if (tokens >= 10_000) return `${de(tokens / 1000, 0)} Tsd.`;
  return de(tokens);
}

export function formatDuration(ms: number): string {
  const seconds = Math.round(ms / 1000);
  if (seconds < 60) return `${seconds} s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} min ${seconds % 60} s`;
  return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

export function formatEnergy(wh: number): string {
  if (wh >= 1000) return `${de(wh / 1000, 2)} kWh`;
  if (wh >= 10) return `${de(wh, 0)} Wh`;
  return `${de(wh, wh < 0.1 && wh > 0 ? 2 : 1)} Wh`;
}

export function formatEuro(euro: number): string {
  if (euro > 0 && euro < 0.01) return "unter 1 Cent";
  return euro < 1 ? `${de(euro * 100, 0)} Cent` : `${de(euro, 2)} €`;
}

/** Geschwindigkeit der letzten Antwort in Tokens je Sekunde, oder null. */
export function tokensPerSecond(last: UsageSummary["last"]): number | null {
  if (!last || last.ms <= 0 || last.completion_tokens <= 0) return null;
  return last.completion_tokens / (last.ms / 1000);
}

/** Vergleich, damit die Zahl greifbar wird: Minuten einer 10-Watt-LED. */
export function ledMinutes(wh: number): number {
  return wh / 10 * 60;
}

export function normalizeSummary(raw: any): UsageSummary | null {
  if (!raw || typeof raw !== "object") return null;
  const totals = (value: any): UsageTotals => ({
    ...emptyTotals(),
    ...Object.fromEntries(["requests", "prompt_tokens", "completion_tokens", "ms", "estimated"].map(k => [k, Math.max(0, Number(value?.[k]) || 0)])),
    since: typeof value?.since === "string" ? value.since : "",
  });
  const last = raw.last && typeof raw.last === "object" ? {
    prompt_tokens: Number(raw.last.prompt_tokens) || 0, completion_tokens: Number(raw.last.completion_tokens) || 0,
    ms: Number(raw.last.ms) || 0, estimated: !!raw.last.estimated,
  } : null;
  return { today: totals(raw.today), month: totals(raw.month), total: totals(raw.total), last };
}
