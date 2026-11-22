// Verbrauch lokaler KI-Modelle: Tokens, Rechenzeit, Energie und Stromkosten.
// Energie: gemessen, wo die Grafikkarte zählt (NVIDIA), sonst Leistung × Rechenzeit geschätzt.

export type UsageTotals = {
  requests: number;
  prompt_tokens: number;
  completion_tokens: number;
  /** Rechenzeit der Anfragen in Millisekunden. */
  ms: number;
  /** Anfragen, deren Tokens aus der Textlänge geschätzt sind. */
  estimated: number;
  /** Gemessene Energie der Grafikkarte in Millijoule. */
  gpu_mj: number;
  /** Rechenzeit der Anfragen mit gemessener Energie in Millisekunden. */
  gpu_ms: number;
  /** Erster Tag mit Verbrauch (YYYY-MM-DD) oder "". */
  since: string;
};

export type LastUsage = { prompt_tokens: number; completion_tokens: number; ms: number; estimated: boolean; gpu_mj: number | null };

export type UsageSummary = {
  today: UsageTotals;
  month: UsageTotals;
  total: UsageTotals;
  last: LastUsage | null;
};

/** Wie die Energie zustande kam. */
export type Measurement = "measured" | "partly" | "estimated" | "none";

export const DEFAULT_WATTS = 120;
export const DEFAULT_PRICE = 0.3;
export const MIN_WATTS = 5;
export const MAX_WATTS = 3000;
export const MAX_PRICE = 5;

export const emptyTotals = (): UsageTotals => ({ requests: 0, prompt_tokens: 0, completion_tokens: 0, ms: 0, estimated: 0, gpu_mj: 0, gpu_ms: 0, since: "" });

/** Leistung des PCs beim Rechnen in Watt; ungültige Werte fallen auf den Standard zurück. */
export function powerWatts(settings: any): number {
  const watts = Number(settings?.power_watts);
  return Number.isFinite(watts) && watts >= MIN_WATTS && watts <= MAX_WATTS ? watts : DEFAULT_WATTS;
}

/** Strompreis in Euro je kWh. */
export function powerPrice(settings: any): number {
  const price = Number(settings?.power_price);
  return Number.isFinite(price) && price >= 0 && price <= MAX_PRICE ? price : DEFAULT_PRICE;
}

/** Eingaben im erlaubten Bereich, damit das Speichern nie an einem Tippfehler scheitert. */
export function clampWatts(value: unknown): number {
  const watts = Math.round(Number(value));
  return Number.isFinite(watts) && watts > 0 ? Math.min(MAX_WATTS, Math.max(MIN_WATTS, watts)) : DEFAULT_WATTS;
}

export function clampPrice(value: unknown): number {
  if (value === "" || value === null || value === undefined) return DEFAULT_PRICE;
  const price = Number(value);
  return Number.isFinite(price) && price >= 0 ? Math.min(MAX_PRICE, Math.round(price * 1000) / 1000) : DEFAULT_PRICE;
}

/** Energie in Wattstunden: Leistung mal Rechenzeit. */
export function energyWh(ms: number, watts: number): number {
  return Math.max(0, ms) / 3_600_000 * watts;
}

/** Energie eines Zeitraums: gemessene Grafikkarten-Energie plus Schätzung für Anfragen ohne Messung. */
export function totalEnergyWh(totals: UsageTotals, watts: number): number {
  const measured = Math.max(0, totals.gpu_mj) / 3_600_000;
  return measured + energyWh(Math.max(0, totals.ms - totals.gpu_ms), watts);
}

export function measurement(totals: UsageTotals): Measurement {
  if (totals.ms <= 0) return "none";
  if (totals.gpu_ms <= 0) return "estimated";
  return totals.gpu_ms >= totals.ms ? "measured" : "partly";
}

export const MEASUREMENT_LABEL: Record<Measurement, string> = {
  measured: "gemessen", partly: "teils gemessen", estimated: "geschätzt", none: "",
};

/** Durchschnittliche Leistung der Grafikkarte beim Rechnen in Watt (mJ je ms = W), oder null. */
export function averageGpuWatts(totals: UsageTotals): number | null {
  return totals.gpu_ms > 0 ? totals.gpu_mj / totals.gpu_ms : null;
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

export function formatWatts(watts: number): string {
  return `${de(watts, 0)} W`;
}

/** Geschwindigkeit der letzten Antwort in Tokens je Sekunde, oder null. */
export function tokensPerSecond(last: LastUsage | null): number | null {
  if (!last || last.ms <= 0 || last.completion_tokens <= 0) return null;
  return last.completion_tokens / (last.ms / 1000);
}

/** Vergleich, damit die Zahl greifbar wird: Minuten einer 10-Watt-LED. */
export function ledMinutes(wh: number): number {
  return wh / 10 * 60;
}

const count = (value: unknown) => Math.max(0, Number(value) || 0);

export function normalizeSummary(raw: any): UsageSummary | null {
  if (!raw || typeof raw !== "object") return null;
  const totals = (value: any): UsageTotals => ({
    requests: count(value?.requests), prompt_tokens: count(value?.prompt_tokens), completion_tokens: count(value?.completion_tokens),
    ms: count(value?.ms), estimated: count(value?.estimated), gpu_mj: count(value?.gpu_mj), gpu_ms: count(value?.gpu_ms),
    since: typeof value?.since === "string" ? value.since : "",
  });
  const last = raw.last && typeof raw.last === "object" ? {
    prompt_tokens: count(raw.last.prompt_tokens), completion_tokens: count(raw.last.completion_tokens),
    ms: count(raw.last.ms), estimated: !!raw.last.estimated,
    gpu_mj: raw.last.gpu_mj === null || raw.last.gpu_mj === undefined ? null : count(raw.last.gpu_mj),
  } : null;
  return { today: totals(raw.today), month: totals(raw.month), total: totals(raw.total), last };
}
