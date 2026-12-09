export type ResearchAction = "start" | "status" | "stop";
export interface PaidJob {
  title: string;
  seconds: number;
  payout_cents: number;
  cost_cents: number;
}
export interface PlanRequest {
  budget_seconds: number;
  currency: string;
  jobs: PaidJob[];
}
export interface PaidPlan {
  currency: string;
  net_cents: number;
  used_seconds: number;
  remaining_seconds: number;
  chosen: { title: string; seconds: number; net_cents: number }[];
}
/** Exact minor units. Ambiguous thousands separators must be removed by the user. */
export function moneyCents(text: string): number | null {
  const parts = /^(\d+)(?:[.,](\d{1,2}))?$/.exec(text.trim());
  if (!parts) return null;
  const cents = Number(parts[1]) * 100 + Number((parts[2] ?? "").padEnd(2, "0"));
  return Number.isSafeInteger(cents) && cents <= 1_000_000_000_000 ? cents : null;
}

export function earningIntent(text: string): "research" | "payout" | null {
  if (/auszahl|\bzahl\w*\b.*\bgeld\b.*\baus\b/i.test(text)) return "payout";
  if (/autopilot|auftragssuche|auftragsrecherche|bezahlte[nr]? aufträge|geld.{0,40}(?:verdien|ran\s*hol)|verdien.{0,60}geld|so viel geld wie möglich/i.test(text)) return "research";
  return null;
}
/** Ein Ergebnis des Autopiloten: eingereicht, übersprungen oder fehlgeschlagen. */
/** `pay`: Geld-Stand eingereichter Aufträge (offen, angenommen, bezahlt, abgelehnt); leer = noch nicht geprüft. */
export interface AutopilotResult { title: string; url: string; reward: string; status: string; detail: string; pr: string; pay: string }

/** Schritte vom Pull Request bis zum Geld; der Index zeigt, wie weit ein Auftrag ist (-1 = abgelehnt). */
export const PAY_STEPS = ["Eingereicht", "Angenommen", "Bezahlt"] as const;
export function payStep(pay: string): number {
  return pay === "bezahlt" ? 2 : pay === "angenommen" ? 1 : pay === "abgelehnt" ? -1 : 0;
}

/** Sätze wie „Wo ist mein Geld?“ oder „Wie komme ich zu meinem Geld?“. */
export function moneyQuestion(text: string): boolean {
  return /(wo ist|zu|an) mein(em)? geld|geld.?status|wann bekomme ich (mein )?geld/i.test(text);
}
export interface AutopilotStatus {
  state: "idle" | "running" | "stopped" | "finished";
  started: number | null;
  deadline: number | null;
  step: string;
  submitted: number;
  limit: number;
  results: AutopilotResult[];
  /** Was bisher funktioniert hat: Projekte mit angenommenen oder bezahlten Einreichungen; sie werden bevorzugt. */
  works: { repo: string; sent: number; accepted: number; paid: number; rejected: number }[];
  ledger: Ledger;
  demo?: boolean;
}

/** Kasse des Autopiloten: Einnahmen je Währung (Cent), geschätzte KI-Kosten und der Topf für neue Läufe (USD-Cent). */
export interface Ledger {
  income: Record<string, number>;
  costs_usd: number;
  pool_usd: number;
  self_funded: boolean;
  percent: number;
  price_per_million: number;
  entries: { time: number; cents: number; kind: string; currency: string; text: string }[];
}
export const LEDGER_EMPTY: Ledger = { income: {}, costs_usd: 0, pool_usd: 0, self_funded: false, percent: 50, price_per_million: 5, entries: [] };

/** „$12.50“, „30,00 €“ … aus Cent und Währung. */
export function moneyText(cents: number, currency: string): string {
  try {
    return new Intl.NumberFormat("de-AT", { style: "currency", currency }).format(cents / 100);
  } catch {
    return `${(cents / 100).toFixed(2)} ${currency}`;
  }
}

export function normalizeLedger(value: unknown): Ledger {
  if (!value || typeof value !== "object") return LEDGER_EMPTY;
  const v = value as Record<string, unknown>;
  const num = (x: unknown, fallback = 0) => typeof x === "number" && Number.isFinite(x) ? x : fallback;
  const income: Record<string, number> = {};
  if (v.income && typeof v.income === "object")
    for (const [currency, cents] of Object.entries(v.income as Record<string, unknown>))
      if (/^[A-Z]{3}$/.test(currency) && typeof cents === "number" && cents > 0) income[currency] = cents;
  const entries = Array.isArray(v.entries) ? v.entries.filter(e => e && typeof e === "object").map(e => {
    const o = e as Record<string, unknown>;
    return { time: num(o.time), cents: num(o.cents), kind: String(o.kind ?? ""), currency: String(o.currency ?? "USD"), text: String(o.text ?? "") };
  }).filter(e => e.cents > 0 && /^[A-Z]{3}$/.test(e.currency)) : [];
  return { income, costs_usd: num(v.costs_usd), pool_usd: num(v.pool_usd), self_funded: v.self_funded === true,
    percent: num(v.percent, 50), price_per_million: num(v.price_per_million, 5), entries };
}
export const AUTOPILOT_IDLE: AutopilotStatus = { state: "idle", started: null, deadline: null, step: "", submitted: 0, limit: 3, results: [], works: [], ledger: LEDGER_EMPTY };

/** Nur bekannte Felder übernehmen; was der Kern nicht liefert, bleibt leer. */
export function normalizeAutopilot(value: unknown): AutopilotStatus {
  if (!value || typeof value !== "object") return AUTOPILOT_IDLE;
  const v = value as Record<string, unknown>;
  const state = ["idle", "running", "stopped", "finished"].includes(v.state as string) ? v.state as AutopilotStatus["state"] : "idle";
  const num = (x: unknown) => typeof x === "number" && Number.isFinite(x) ? x : null;
  const str = (x: unknown) => typeof x === "string" ? x : "";
  const results = Array.isArray(v.results) ? v.results.filter(r => r && typeof r === "object").map(r => {
    const o = r as Record<string, unknown>;
    return { title: str(o.title), url: str(o.url), reward: str(o.reward), status: str(o.status), detail: str(o.detail), pr: str(o.pr), pay: str(o.pay) };
  }) : [];
  const strategy = v.strategy && typeof v.strategy === "object" ? v.strategy as Record<string, unknown> : {};
  const works = Array.isArray(strategy.works) ? strategy.works.filter(w => w && typeof w === "object").map(w => {
    const o = w as Record<string, unknown>;
    return { repo: str(o.repo), sent: num(o.sent) ?? 0, accepted: num(o.accepted) ?? 0, paid: num(o.paid) ?? 0, rejected: num(o.rejected) ?? 0 };
  }).filter(w => w.repo) : [];
  return { state, started: num(v.started), deadline: num(v.deadline), step: str(v.step), submitted: num(v.submitted) ?? 0,
    limit: num(v.limit) ?? 3, results, works, ledger: normalizeLedger(v.ledger), demo: v.demo === true };
}

export interface ResearchStatus {
  state: "idle" | "running" | "paused" | "stopped" | "finished";
  generation?: number | null;
  started: number | null;
  deadline: number | null;
  checked: number | null;
  /** `source`: GitHub, Opire oder Superteam Earn; `note`: kurzer Hinweis wie „Wettbewerb …“. Ältere Treffer haben beides nicht. */
  hits: { title: string; url: string; reward: string; source?: string; note?: string }[];
  legacy_report: string;
  issue: string;
  demo?: boolean;
}

export function budgetSeconds(value: string, unitSeconds: number): number | null {
  if (!/^\d+(?:[.,]\d+)?$/.test(value.trim())) return null;
  const seconds = Math.round(Number(value.trim().replace(",", ".")) * unitSeconds);
  return Number.isSafeInteger(seconds) && seconds > 0 ? seconds : null;
}

/** The browser preview accepts numeric durations. The desktop model also interprets spoken wording. */
export function previewBudget(text: string): number | null {
  const units = /(-?\d+(?:[.,]\d+)?)\s*(sekunden?|sek|minuten?|min|stunden?|std|tagen?|tag|wochen?|[smhw])(?!\p{L})/giu;
  let total = 0;
  let end = 0;
  for (const part of text.matchAll(units)) {
    if (end && !/^\s*(und|,)?\s*$/i.test(text.slice(end, part.index))) return null;
    const unit = part[2].toLowerCase();
    const factor = unit.startsWith("w") ? 604800 : unit.startsWith("t") ? 86400 :
      unit.startsWith("st") || unit === "h" ? 3600 : unit.startsWith("m") ? 60 : 1;
    const seconds = budgetSeconds(part[1], factor);
    if (seconds === null) return null;
    total += seconds;
    end = part.index + part[0].length;
  }
  return total > 0 && Number.isSafeInteger(total) ? total : null;
}

export function durationText(seconds: number): string {
  const parts: string[] = [];
  for (const [unit, label] of [[86400, "T"], [3600, "Std."], [60, "Min."], [1, "Sek."]] as const) {
    const count = Math.floor(seconds / unit);
    if (count > 0) parts.push(`${count} ${label}`);
    seconds %= unit;
  }
  return parts.join(" ") || "0 Sek.";
}

/** Euro-Eingabe wie „4,90“ in Cent; null = ungültig. */
export function centsOf(text: string): number | null {
  const value = Number(text.trim().replace(/\s|€/g, "").replace(",", "."));
  return Number.isFinite(value) && value > 0 && value <= 1_000_000 ? Math.round(value * 100) : null;
}
