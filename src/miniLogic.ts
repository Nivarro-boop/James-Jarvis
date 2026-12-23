export type MiniWindow = { id: string; title: string; program: string; control: boolean };
export type MiniMode = "guide" | "probe" | "drive";
export type MiniPoint = { x: number; y: number };
export type MiniSpot = MiniPoint & { width: number; height: number; label: string; source: "control" | "word" | "line" | "pin" };
export type MiniTask =
  | { kind: "plan"; prompt: string; mode: MiniMode; pin: MiniPoint | null; assist: boolean }
  | { kind: "pick"; index: number }
  | { kind: "refresh" | "navigate" | "approve" | "next" | "point" };
export type MiniAction =
  | { type: "move" | "click" | "double_click"; x: number; y: number }
  | { type: "scroll"; x: number; y: number; scroll_y: number }
  | { type: "type"; text: string }
  | { type: "keypress"; key: string };
export type MiniView = {
  frame: { image: string; width: number; height: number; target: MiniWindow };
  phase: "preview" | "guide" | "probe" | "choose" | "approval" | "done";
  message: string;
  ticket: string | null;
  action: MiniAction | null;
  requests: number;
  executed: number;
  plan: string[];
  index: number;
  spots: MiniSpot[];
  model: string | null;
  changed: boolean;
  navigation: boolean;
};

export function miniArgument(text: string): string | null {
  const match = /^\/(?:mini|freefall|skydive(?:[ -]mini)?)(?:\s+([\s\S]*))?$/i.exec(text.trim());
  return match ? match[1]?.trim() ?? "" : null;
}

// Gleiche Bilder verbleiben im WebView, die nächste Freigabe kommt stets aus Rust.
export function mergePreview(previous: MiniView | null, next: MiniView, target: string): MiniView {
  const frame = next.frame;
  if (frame.target.id !== target || !frame.width || !frame.height) throw new Error("Unbekanntes Fenster.");
  if (frame.image) return next;
  const old = previous?.frame;
  if (!old || !old.image || next.changed || old.target.id !== target || old.width !== frame.width || old.height !== frame.height) {
    throw new Error("Die Vorschau ist nicht mehr aktuell.");
  }
  return { ...next, frame: { ...frame, image: old.image } };
}

export function marker(view: MiniView, at?: MiniPoint | null) {
  const point = at ?? view.action;
  const { width, height } = view.frame;
  if (!point || !("x" in point) || !(point.x >= 0 && point.x < width && point.y >= 0 && point.y < height)) return null;
  const center = { left: (100 * (point.x + 0.5) / width) + "%", top: (100 * (point.y + 0.5) / height) + "%" };
  // Bekannte Hinweise umrahmen, ohne den Namen zu verdecken. Eine manuelle
  // Markierung oder eine Klickfreigabe bleibt pixelgenau in der Mitte.
  if (!at && view.phase === "guide" && view.action?.type === "move") {
    const spot = view.spots.find(s => s.x === point.x && s.y === point.y && s.source !== "pin");
    if (spot && spot.width > 1 && spot.height > 1 && spot.width <= width && spot.height <= height) {
      return { ...center, width: (100 * spot.width / width) + "%", height: (100 * spot.height / height) + "%" };
    }
  }
  return center;
}

export function pinFromClick(frame: MiniView["frame"], bounds: DOMRect, clientX: number, clientY: number): MiniPoint | null {
  const x = Math.floor((clientX - bounds.left) * frame.width / bounds.width);
  const y = Math.floor((clientY - bounds.top) * frame.height / bounds.height);
  return x >= 0 && x < frame.width && y >= 0 && y < frame.height ? { x, y } : null;
}

export function actionLabel(action: MiniAction): string {
  switch (action.type) {
    case "click": return "Einmal links klicken";
    case "double_click": return "Doppelt klicken";
    case "move": return "Mauszeiger bewegen";
    case "scroll": return Math.abs(action.scroll_y) + "× nach " + (action.scroll_y > 0 ? "unten" : "oben") + " scrollen";
    case "type": return "Text eingeben";
    case "keypress": return "Taste drücken";
  }
}
