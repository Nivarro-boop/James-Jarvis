import type { UiEvent } from "./types";

type Delta = Extract<UiEvent, { type: "assistant_delta" }>;
const UPDATE_INTERVAL_MS = 32;

/** Mehrere Textstücke derselben Antwort in einem Arbeitsschritt anzeigen. */
export function batchAssistantDeltas(emit: (event: UiEvent) => void) {
  let pending: Delta | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const flush = () => {
    clearTimeout(timer);
    timer = undefined;
    const delta = pending;
    pending = undefined;
    if (delta) emit(delta);
  };

  return {
    push(event: UiEvent) {
      if (event.type !== "assistant_delta") {
        flush();
        emit(event);
        return;
      }

      if (pending?.turn === event.turn) {
        pending.text += event.text;
        return;
      }

      flush();
      pending = { ...event };
      timer = setTimeout(flush, UPDATE_INTERVAL_MS);
    },
    dispose() {
      clearTimeout(timer);
      timer = undefined;
      pending = undefined;
    },
  };
}
