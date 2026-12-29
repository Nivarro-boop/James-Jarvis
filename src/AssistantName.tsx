import { useStore } from "./store";
import { WAKE_NAMES, wakeNameOf } from "./voiceLogic";

/** Der gewählte Name des Assistenten. */
export function AssistantName() {
  return <>{useStore(s => WAKE_NAMES[wakeNameOf(s.settings.wake_name)])}</>;
}
