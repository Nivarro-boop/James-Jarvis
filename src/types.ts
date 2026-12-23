// Spiegel von src-tauri/src/events.rs (UiEvent).

import type { EnduranceProgress } from "./enduranceLogic";
import type { AttachmentSummary } from "./attachmentLogic";

export type UiEvent =
  | { type: "state"; state: string }
  | { type: "user_text"; text: string; source: string; attachments?: AttachmentSummary[] }
  | { type: "assistant_delta"; turn: number; text: string }
  | { type: "assistant_done"; turn: number; text: string }
  | { type: "ticket_search"; turn: number; query: string; cinema: boolean }
  | { type: "speak"; turn: number; text: string }
  | { type: "stop_speaking" }
  | { type: "conversation_cleared" }
  | { type: "activity"; id: string; tool: string; label: string; status: string; detail: string | null }
  | { type: "panel"; id: string; kind: string; title: string; data: any }
  | { type: "close_panels"; kind: string | null }
  | { type: "confirm"; id: string; title: string; detail: string; voice?: boolean }
  | { type: "confirm_resolved"; id: string }
  | { type: "mic_level"; level: number }
  | { type: "heard"; text: string; accepted: boolean }
  | { type: "download"; name: string; progress: number; done: boolean; error: string | null }
  | { type: "auth"; provider: string; status: string; detail: string | null }
  | { type: "error"; message: string }
  | { type: "reminder"; id: number; text: string; due: number; late: boolean }
  | { type: "local_usage"; usage: unknown }
  | { type: "autopilot"; status: unknown }
  | { type: "learned"; facts: string[]; skills: { name: string; created: boolean }[] }
  | { type: "routine"; id: number; prompt: string; text: string }
  | { type: "money_engine"; status: unknown }
  | { type: "jobs_changed" }
  | { type: "endurance"; progress: EnduranceProgress }
  | { type: "settings_changed" }
  | { type: "cloud"; status: import("./backend").CloudStatus };

export type { ChatMessage } from "./chatLogic";

export interface JobStep {
  id: number;
  label: string;
  status: string;
  external_status: string;
  external_ref: string;
  detail: string;
  needs_clarification: boolean;
}

export interface Job {
  endurance?: EnduranceProgress;
  id: number;
  title: string;
  status: string;
  current_step: string;
  last_error: string;
  can_cancel: boolean;
  can_retry: boolean;
  uncertain_actions: number;
  open_approvals: { id: string; kind: string; title: string }[];
  steps: JobStep[];
}

export interface Activity {
  id: string;
  tool: string;
  label: string;
  status: string;
  detail: string | null;
}

export interface Panel {
  id: string;
  kind: string;
  title: string;
  data: any;
}

export interface Confirm {
  id: string;
  title: string;
  detail: string;
  /** true = ein gesprochenes „Ja“ oder „Nein“ beantwortet die Freigabe. */
  voice?: boolean;
}
