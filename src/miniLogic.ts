export type MiniWindow = { id: string; title: string; program: string; control: boolean };
export type MiniModel = "gpt-5.4-mini" | "gpt-6.1-terra";
export type MiniTask = { prompt: string; model: MiniModel; control: boolean };
export type MiniAction =
  | { type: "move" | "click" | "double_click"; x: number; y: number }
  | { type: "scroll"; x: number; y: number; scroll_y: number }
  | { type: "type"; text: string }
  | { type: "keypress"; keys: string[] };
export type MiniView = {
  frame: { image: string; width: number; height: number; target: MiniWindow };
  phase: "preview" | "guide" | "approval" | "done";
  message: string;
  ticket: string | null;
  action: MiniAction | null;
  requests: number;
  executed: number;
};

export function miniArgument(text: string): string | null {
  const match = /^\/(?:mini|skydive(?:[ -]mini)?)(?:\s+([\s\S]*))?$/i.exec(text.trim());
  return match ? match[1]?.trim() ?? "" : null;
}

export function marker(view: MiniView) {
  const { action, frame: { width, height } } = view;
  if (!action || !("x" in action) || !(action.x >= 0 && action.x < width && action.y >= 0 && action.y < height)) return null;
  return { left: (100 * (action.x + 0.5) / width) + "%", top: (100 * (action.y + 0.5) / height) + "%" };
}

export function actionLabel(action: MiniAction): string {
  switch (action.type) {
    case "click": return "Einmal links klicken";
    case "double_click": return "Doppelt klicken";
    case "move": return "Mauszeiger bewegen";
    case "scroll": return `Nach ${action.scroll_y > 0 ? "unten" : "oben"} scrollen · ${Math.ceil(Math.abs(action.scroll_y) / 120)} Rasten`;
    case "type": return "Text eingeben";
    case "keypress": return "Taste drücken";
  }
}
