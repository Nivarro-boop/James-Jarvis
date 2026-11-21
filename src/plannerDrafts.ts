import type { ResearchStatus } from "./earnings";

export type Hit = ResearchStatus["hits"][number];
export type DraftJob = { id: number; title: string; minutes: string; payout: string; cost: string; hit?: Hit };
export type PlannerDraft = { minutes: string; currency: string; jobs: DraftJob[] };
export const currencies = ["EUR", "USD", "GBP", "CHF"];
const prefix = "james.work-planner.v1.";

export function researchKey({ started, generation }: Pick<ResearchStatus, "started" | "generation">): string {
  return started === null ? "manual" : `${started}.${generation ?? 0}`;
}

function isJob(value: unknown): value is DraftJob {
  if (!value || typeof value !== "object") return false;
  const row = value as Partial<DraftJob>;
  return Number.isSafeInteger(row.id) && typeof row.title === "string" && typeof row.minutes === "string"
    && typeof row.payout === "string" && typeof row.cost === "string"
    && (row.hit === undefined || (!!row.hit && typeof row.hit.title === "string"
      && typeof row.hit.reward === "string" && typeof row.hit.url === "string" && /^https?:\/\//i.test(row.hit.url)));
}

export function readPlannerDrafts(storage: Storage) {
  const drafts: Record<string, PlannerDraft> = {};
  let unreadable = false;
  for (let i = 0; i < storage.length; i++) {
    const key = storage.key(i);
    if (!key?.startsWith(prefix)) continue;
    const id = key.slice(prefix.length);
    if (!/^(?:manual|\d+\.\d+)$/.test(id)) continue;
    try {
      const draft = JSON.parse(storage.getItem(key) ?? "null");
      if (draft && typeof draft.minutes === "string" && currencies.includes(draft.currency)
        && Array.isArray(draft.jobs) && draft.jobs.length <= 16 && draft.jobs.every(isJob)
        && new Set(draft.jobs.map((job: DraftJob) => job.id)).size === draft.jobs.length) {
        drafts[id] = draft;
      } else unreadable = true;
    } catch { unreadable = true; }
  }
  return { drafts, unreadable };
}

export function writePlannerDraft(storage: Storage, key: string, draft: PlannerDraft) {
  storage.setItem(prefix + key, JSON.stringify(draft));
}
