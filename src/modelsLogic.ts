/** Reine Hilfen für das Modelle-Fenster (ohne React, damit testbar). */

export type Fit = "gpu" | "mixed" | "cpu" | "too_big" | "unknown";
export type SystemLike = { vram: number; ram: number; disk_free: number };
export type VariantLike = { quant: string; size: number };

const GB = 1024 ** 3;

/** „Speicher sparen“: normal | spar | extra (siehe `MemoryMode` in `local_llm.rs`). */
export type MemoryMode = "normal" | "spar" | "extra";

/** Gesprächsspeicher und Puffer je Sparmodus in GB: 16 000 / 12 000 / 8 000 Tokens, ungepackt / Q8 / Q4. */
const OVERHEAD: Record<MemoryMode, number> = { normal: 1.5, spar: 1, extra: 0.7 };

export const MEMORY_MODES: { id: MemoryMode; title: string; text: string }[] = [
  { id: "normal", title: "Normal", text: "Langer Gesprächsspeicher. Das Modell bleibt nach einer Antwort 5 Minuten geladen." },
  { id: "spar", title: "Sparsam", text: "Kleinerer, auf die Hälfte komprimierter Gesprächsspeicher. Freigabe nach 3 Minuten Pause." },
  { id: "extra", title: "Extra sparsam", text: "Kurzer, stark komprimierter Gesprächsspeicher. Freigabe nach 1 Minute; danach braucht die erste Antwort ein paar Sekunden länger." },
];

export function asMemoryMode(value: unknown): MemoryMode {
  return value === "spar" || value === "extra" ? value : "normal";
}

/** So viel GB spart ein Sparmodus gegenüber „Normal“, solange das Modell geladen ist. */
export function memorySaving(mode: MemoryMode): number {
  return OVERHEAD.normal - OVERHEAD[mode];
}

/** Platzbedarf beim Rechnen: Datei plus 8 % und Gesprächsspeicher samt Puffer je nach Sparmodus. */
export function memoryNeed(size: number, mode: MemoryMode = "normal"): number {
  return size * 1.08 + OVERHEAD[mode] * GB;
}

/** Arbeitsspeicher, den ein Modell nutzen darf: Windows, James und andere Programme behalten 4 GB plus 10 %. */
export function usableRam(ram: number): number {
  return Math.max(0, ram * 0.9 - 4 * GB);
}

/** Grafik- und Arbeitsspeicher zusammen, den ein Modell nutzen darf. */
export function usableMemory(system: SystemLike): number {
  return Math.max(0, system.vram || 0) + usableRam(system.ram);
}

/**
 * Wie gut passt ein Modell auf diesen PC?
 * gpu = ganz auf die Grafikkarte (schnell), mixed = Grafikkarte und Arbeitsspeicher (langsamer),
 * cpu = nur Arbeitsspeicher (langsam), too_big = passt nicht.
 */
export function modelFit(size: number, system: SystemLike | null | undefined, mode: MemoryMode = "normal"): Fit {
  if (!system || !(size > 0) || !(system.ram > 0)) return "unknown";
  const need = memoryNeed(size, mode);
  const vram = Math.max(0, system.vram || 0);
  if (vram > 0 && need <= vram) return "gpu";
  if (need <= usableMemory(system)) return vram > 0 ? "mixed" : "cpu";
  return "too_big";
}

/** Das Modell passt, belegt aber fast den ganzen freien Speicher: andere Programme werden langsam. */
export function isTight(size: number, system: SystemLike | null | undefined, mode: MemoryMode = "normal"): boolean {
  const fit = modelFit(size, system, mode);
  return (fit === "mixed" || fit === "cpu") && memoryNeed(size, mode) > usableMemory(system!) * 0.85;
}

export const FIT_LABEL: Record<Fit, string> = {
  gpu: "Läuft schnell",
  mixed: "Läuft, etwas langsamer",
  cpu: "Läuft langsam",
  too_big: "Zu groß für diesen PC",
  unknown: "",
};

/**
 * Wie das Modell läuft, in Worten. Mixture-of-Experts-Modelle rechnen je Wort nur mit einem kleinen Teil
 * ihrer Gewichte; liegen die im Arbeitsspeicher, bleiben sie trotzdem flüssig.
 */
export function fitLabel(fit: Fit, moe = false): string {
  if (moe && fit === "mixed") return "Läuft flüssig";
  if (moe && fit === "cpu") return "Läuft ordentlich";
  return FIT_LABEL[fit];
}

/** Ein Modell aus Ollamas Bibliothek, das James empfiehlt. */
export interface FeaturedModel {
  /** Name für Ollama, z. B. `gpt-oss:20b`. */
  model: string;
  name: string;
  maker: string;
  /** Downloadgröße in Bytes, wie Ollama sie nennt. */
  size: number;
  /** Alle Parameter, z. B. „21 Mrd.“. */
  params: string;
  /** Pro Wort aktive Parameter bei Mixture of Experts. */
  active?: string;
  vision: boolean;
  /** Kurze Beschreibung für die Karte. */
  about: string;
  /** Höher = stärker. Bestimmt die Empfehlung. */
  strength: number;
}

const DGB = 1e9;

/** Starke offene Modelle aus Ollamas Bibliothek, von groß nach klein. Größen laut ollama.com (Dezember 2026). */
export const FEATURED: FeaturedModel[] = [
  { model: "gpt-oss:120b", name: "GPT-OSS 120B", maker: "OpenAI", size: 65 * DGB, params: "117 Mrd.", active: "5,1 Mrd.", vision: false, strength: 10,
    about: "OpenAIs großes offenes Modell. Denkt gründlich, nutzt Werkzeuge sehr zuverlässig." },
  { model: "qwen3.5:122b-a10b", name: "Qwen 3.5 122B", maker: "Alibaba", size: 81 * DGB, params: "122 Mrd.", active: "10 Mrd.", vision: true, strength: 10,
    about: "Sehr stark in Deutsch, Code und Bildern. Braucht einen großen Rechner." },
  { model: "qwen3.5:35b-a3b", name: "Qwen 3.5 35B", maker: "Alibaba", size: 22 * DGB, params: "35 Mrd.", active: "3 Mrd.", vision: true, strength: 8,
    about: "Fast so klug wie die Großen, aber schnell. Versteht auch Bilder." },
  { model: "gemma4:31b", name: "Gemma 4 31B", maker: "Google", size: 20 * DGB, params: "31 Mrd.", vision: true, strength: 8,
    about: "Googles stärkstes offenes Modell. Gut in Sprache und Bildern, braucht eine starke Grafikkarte." },
  { model: "gemma4:26b", name: "Gemma 4 26B", maker: "Google", size: 18 * DGB, params: "25 Mrd.", active: "3,8 Mrd.", vision: true, strength: 7,
    about: "Mixture of Experts von Google: klug und trotzdem flott." },
  { model: "gpt-oss:20b", name: "GPT-OSS 20B", maker: "OpenAI", size: 14 * DGB, params: "21 Mrd.", active: "3,6 Mrd.", vision: false, strength: 6,
    about: "Die kleine Schwester von GPT-OSS 120B. Läuft schon mit 16 GB Speicher." },
  { model: "gemma4:12b", name: "Gemma 4 12B", maker: "Google", size: 8 * DGB, params: "12 Mrd.", vision: true, strength: 5,
    about: "Ausgewogen für Grafikkarten mit 8 bis 12 GB." },
  { model: "qwen3.5:9b", name: "Qwen 3.5 9B", maker: "Alibaba", size: 6.6 * DGB, params: "9 Mrd.", vision: true, strength: 5,
    about: "Klug und schnell auf Mittelklasse-Grafikkarten." },
  { model: "qwen3.5:4b", name: "Qwen 3.5 4B", maker: "Alibaba", size: 3.4 * DGB, params: "4 Mrd.", vision: true, strength: 3,
    about: "James' Standard: klein, schnell und sparsam. Gut für kurze Antworten per Sprache." },
  { model: "qwen3.5:2b", name: "Qwen 3.5 2B", maker: "Alibaba", size: 2.7 * DGB, params: "2 Mrd.", vision: true, strength: 2,
    about: "Die leichteste Wahl für PCs mit wenig Speicher. Antwortet blitzschnell, aber einfacher." },
];

/** James' Standardmodell und die leichte Fassung für PCs, auf denen es nicht läuft. */
export const STANDARD_MODEL = "qwen3.5:4b";
export const LIGHT_MODEL = "qwen3.5:2b";

/** Standard für diesen PC: Qwen 3.5 4B; passt es nicht, Qwen 3.5 2B. */
export function standardModel(system: SystemLike | null | undefined, mode: MemoryMode = "normal"): string {
  const standard = FEATURED.find(m => m.model === STANDARD_MODEL)!;
  return modelFit(standard.size, system, mode) === "too_big" ? LIGHT_MODEL : STANDARD_MODEL;
}

/** Läuft das Modell so, dass man gern damit spricht? Ganz auf der Grafikkarte oder als Mixture of Experts. */
function runsSmoothly(entry: FeaturedModel, system: SystemLike | null | undefined, mode: MemoryMode): boolean {
  const fit = modelFit(entry.size, system, mode);
  return fit === "gpu" || (!!entry.active && (fit === "mixed" || fit === "cpu"));
}

/** Das stärkste Modell, das auf diesem PC flüssig läuft; sonst das stärkste, das überhaupt läuft. */
export function featuredPick(list: FeaturedModel[], system: SystemLike | null | undefined, mode: MemoryMode = "normal"): FeaturedModel | null {
  if (!system || !(system.ram > 0)) return null;
  const byStrength = [...list].sort((a, b) => b.strength - a.strength || a.size - b.size);
  return byStrength.find(m => runsSmoothly(m, system, mode))
    ?? byStrength.find(m => modelFit(m.size, system, mode) !== "too_big") ?? null;
}

const RAM_STEPS = [16, 32, 48, 64, 96, 128, 192, 256, 384, 512];

/**
 * Was dem PC für ein zu großes Modell fehlt: so viel Arbeitsspeicher (übliche Größe in GB) bräuchte er
 * bei gleicher Grafikkarte. `null`, wenn es passt oder mehr als 512 GB nötig wären.
 */
export function ramNeeded(size: number, system: SystemLike | null | undefined, mode: MemoryMode = "normal"): number | null {
  if (!system || modelFit(size, system, mode) !== "too_big") return null;
  const ram = (memoryNeed(size, mode) - Math.max(0, system.vram || 0) + 4 * GB) / 0.9;
  return RAM_STEPS.find(step => step * GB >= ram) ?? null;
}

/** Nur ungepackte Modelle (F16, BF16, F32) lassen sich mit Ollama komprimieren. */
export function compressible(quant: string): boolean {
  return /^(F16|FP16|BF16|F32|FP32)$/i.test(quant.trim());
}

/** Stufen zum Komprimieren mit geschätzter Größe danach (Verhältnis zu F16; F32 ist doppelt so groß). */
export function compressOptions(size: number, quant: string): { quant: string; label: string; size: number }[] {
  if (!compressible(quant) || !(size > 0)) return [];
  const f16 = /32/.test(quant) ? size / 2 : size;
  return [
    { quant: "q8_0", label: "Q8_0 · fast gleich gut", size: f16 * 0.53 },
    { quant: "q4_K_M", label: "Q4_K_M · am kleinsten", size: f16 * 0.3 },
  ];
}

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
export function recommendedVariant<T extends VariantLike>(variants: T[], system: SystemLike | null | undefined, mode: MemoryMode = "normal"): T | null {
  if (!variants.length) return null;
  const byRank = [...variants].sort((a, b) => rank(a.quant) - rank(b.quant) || a.size - b.size);
  const fits = (wanted: Fit[]) => byRank.find(v => wanted.includes(modelFit(v.size, system, mode)) && rank(v.quant) < PREFERENCE.length);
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

/** Anzeigename: empfohlene Modelle mit ihrem Namen („GPT-OSS 20B“), sonst der kurze Name. */
export function modelTitle(name: string): string {
  return FEATURED.find(m => m.model === name)?.name ?? shortName(name);
}

/** Autor eines Hugging-Face-Repos („Beispiel/Chat-4B“ → „Beispiel“). */
export function authorOf(repo: string): string {
  return repo.includes("/") ? repo.split("/")[0] : "";
}
