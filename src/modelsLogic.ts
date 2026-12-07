/** Reine Hilfen für das Modelle-Fenster (ohne React, damit testbar). */

export type Fit = "gpu" | "mixed" | "cpu" | "too_big" | "unknown";
export type SystemLike = { vram: number; ram: number; disk_free: number };
export type VariantLike = { quant: string; size: number };

const GB = 1024 ** 3;

/** Platzbedarf beim Rechnen: Datei plus rund 15 % und 1 GB für Gesprächsverlauf und Puffer. */
export function memoryNeed(size: number): number {
  return size * 1.15 + GB;
}

/**
 * Wie gut passt ein Modell auf diesen PC?
 * gpu = ganz auf die Grafikkarte (schnell), mixed = Grafikkarte und Arbeitsspeicher (langsamer),
 * cpu = nur Arbeitsspeicher (langsam), too_big = passt nicht.
 * Vom Arbeitsspeicher gelten nur 60 %: Windows und andere Programme brauchen den Rest.
 */
export function modelFit(size: number, system: SystemLike | null | undefined): Fit {
  if (!system || !(size > 0) || !(system.ram > 0)) return "unknown";
  const need = memoryNeed(size);
  const vram = Math.max(0, system.vram || 0);
  const ram = system.ram * 0.6;
  if (vram > 0 && need <= vram) return "gpu";
  if (need <= vram + ram) return vram > 0 ? "mixed" : "cpu";
  return "too_big";
}

export const FIT_LABEL: Record<Fit, string> = {
  gpu: "Läuft schnell",
  mixed: "Läuft, etwas langsamer",
  cpu: "Läuft langsam",
  too_big: "Zu groß für diesen PC",
  unknown: "",
};

/** Ist genug Platz auf der Festplatte? Unbekannt (0) gilt als ja. */
export function hasSpace(size: number, diskFree: number): boolean {
  if (!(diskFree > 0)) return true;
  return size * 1.05 + 2 * GB <= diskFree;
}

/** Gute Wahl zuerst: Q4_K_M ist für die meisten der beste Kompromiss aus Größe und Qualität. */
const PREFERENCE = ["Q4_K_M", "Q4_K_S", "Q5_K_M", "IQ4_XS", "Q4_0", "Q5_K_S", "Q6_K", "Q3_K_M", "IQ4_NL", "Q8_0"];

function rank(quant: string): number {
  const index = PREFERENCE.indexOf(quant.toUpperCase());
  return index < 0 ? PREFERENCE.length : index;
}

/** Empfohlene Variante: die beste, die schnell läuft; sonst die beste, die überhaupt läuft; sonst die kleinste. */
export function recommendedVariant<T extends VariantLike>(variants: T[], system: SystemLike | null | undefined): T | null {
  if (!variants.length) return null;
  const byRank = [...variants].sort((a, b) => rank(a.quant) - rank(b.quant) || a.size - b.size);
  const fits = (wanted: Fit[]) => byRank.find(v => wanted.includes(modelFit(v.size, system)) && rank(v.quant) < PREFERENCE.length);
  return fits(["gpu"]) ?? fits(["mixed", "cpu"]) ?? fits(["unknown"])
    ?? [...variants].sort((a, b) => a.size - b.size)[0];
}

/** „3,4 GB“ oder „850 MB“. */
export function formatBytes(bytes: number): string {
  if (!(bytes > 0)) return "–";
  if (bytes >= GB) return `${(bytes / GB).toLocaleString("de-AT", { maximumFractionDigits: bytes >= 100 * GB ? 0 : 1 })} GB`;
  return `${Math.max(1, Math.round(bytes / 1024 ** 2)).toLocaleString("de-AT")} MB`;
}

/** „1,9 Mio.“, „2,1 Tsd.“, „850“. */
export function formatCount(count: number): string {
  if (!(count > 0)) return "0";
  if (count >= 1_000_000) return `${(count / 1_000_000).toLocaleString("de-AT", { maximumFractionDigits: 1 })} Mio.`;
  if (count >= 1000) return `${(count / 1000).toLocaleString("de-AT", { maximumFractionDigits: 1 })} Tsd.`;
  return String(Math.round(count));
}

export function taskLabel(task: string): string {
  if (task === "image-text-to-text") return "Text und Bilder";
  if (task === "text-generation" || task === "conversational") return "Text";
  return "";
}

/** Lesbarer Name: `hf.co/autor/Modell-GGUF:Q4_K_M` wird „Modell · Q4_K_M“; `qwen3.5:4b` bleibt. */
export function shortName(name: string): string {
  const hub = /^(?:hf\.co|huggingface\.co)\/[^/]+\/([^:]+)(?::(.+))?$/i.exec(name);
  if (hub) return `${hub[1].replace(/[-_.]?gguf$/i, "")}${hub[2] ? ` · ${hub[2]}` : ""}`;
  const repo = /^[^/\s:]+\/([^/\s:]+)$/.exec(name);
  if (repo) return repo[1].replace(/[-_.]?gguf$/i, "");
  return name;
}

/** Autor eines Hugging-Face-Repos („Beispiel/Chat-4B“ → „Beispiel“). */
export function authorOf(repo: string): string {
  return repo.includes("/") ? repo.split("/")[0] : "";
}
