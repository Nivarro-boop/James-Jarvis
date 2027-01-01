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
  return value === "normal" || value === "extra" ? value : "spar";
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

/** Speicherplan für installierte GGUFs. Reserve für Desktop und Vulkan wie in der Engine. */
export function localPlan(size: number, system: SystemLike | null) {
  if (!system || !Number.isFinite(size) || size <= 0 || !system.ram) return null;
  const gpu = Math.max(0, system.vram - 768 * 1024 ** 2);
  const ram = usableRam(system.ram);
  // Erst vollständig auf die GPU zielen, sonst möglichst viel Kontext behalten.
  const modes = ["spar", "extra"] as const;
  const mode = modes.find(m => memoryNeed(size, m) <= gpu)
    ?? modes.find(m => memoryNeed(size, m) <= (gpu + ram) * 0.85)
    ?? "extra";
  const need = memoryNeed(size, mode);
  return { mode, gpu: Math.min(gpu, need), ram: Math.max(0, need - gpu), fits: need <= gpu + ram };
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

/** Größe und Tempo eines Modells, das Bionic oder LM Studio rechnet. Zu große liest es laufend von der Festplatte nach. */
export function serverModelNote(size: number, system: SystemLike | null | undefined): string {
  const fit = modelFit(size, system);
  const label = fit === "too_big" ? "Größer als dein freier Speicher, startet langsam" : FIT_LABEL[fit];
  return formatBytes(size) + (label ? ` · ${label}` : "");
}

/** Ein Modell, das James empfiehlt: eine GGUF-Datei von Hugging Face für die eingebaute Engine. */
export interface FeaturedModel {
  /** Dateiname auf diesem PC (bei mehrteiligen Modellen der erste Teil), z. B. `Qwen3.5-2B-Q4_K_M.gguf`. */
  model: string;
  /** Repo auf Hugging Face, z. B. `unsloth/Qwen3.5-2B-GGUF`. */
  repo: string;
  /** Variante im Repo, z. B. `Q4_K_M`. */
  quant: string;
  name: string;
  maker: string;
  /** Downloadgröße in Bytes, laut Hugging Face. */
  size: number;
  /** Alle Parameter, z. B. „21 Mrd.“. */
  params: string;
  /** Pro Wort aktive Parameter bei Mixture of Experts. */
  active?: string;
  /** Kurze Beschreibung für die Karte. */
  about: string;
  /** Höher = stärker. Bestimmt die Empfehlung. */
  strength: number;
}

/** Starke offene Modelle als GGUF (Q4_K_M von unsloth), von groß nach klein. Größen laut Hugging Face (Dezember 2026). */
export const FEATURED: FeaturedModel[] = [
  { model: "gpt-oss-120b-Q4_K_M-00001-of-00002.gguf", repo: "unsloth/gpt-oss-120b-GGUF", quant: "Q4_K_M", name: "GPT-OSS 120B", maker: "OpenAI", size: 62_768_723_552, params: "117 Mrd.", active: "5,1 Mrd.", strength: 10,
    about: "OpenAIs großes offenes Modell. Denkt gründlich. Braucht einen großen Rechner." },
  { model: "Qwen3.5-122B-A10B-Q4_K_M-00001-of-00003.gguf", repo: "unsloth/Qwen3.5-122B-A10B-GGUF", quant: "Q4_K_M", name: "Qwen 3.5 122B", maker: "Alibaba", size: 76_536_964_608, params: "122 Mrd.", active: "10 Mrd.", strength: 10,
    about: "Sehr stark in Deutsch und Code. Braucht einen großen Rechner." },
  { model: "Qwen3.5-35B-A3B-Q4_K_M.gguf", repo: "unsloth/Qwen3.5-35B-A3B-GGUF", quant: "Q4_K_M", name: "Qwen 3.5 35B", maker: "Alibaba", size: 22_016_023_168, params: "35 Mrd.", active: "3 Mrd.", strength: 8,
    about: "Fast so klug wie die Großen, aber schnell." },
  { model: "gemma-4-31B-it-Q4_K_M.gguf", repo: "unsloth/gemma-4-31B-it-GGUF", quant: "Q4_K_M", name: "Gemma 4 31B", maker: "Google", size: 18_323_733_440, params: "31 Mrd.", strength: 8,
    about: "Googles stärkstes offenes Modell. Gut in Sprache, braucht viel Speicher." },
  { model: "gemma-4-26B-A4B-it-UD-Q4_K_M.gguf", repo: "unsloth/gemma-4-26B-A4B-it-GGUF", quant: "UD-Q4_K_M", name: "Gemma 4 26B", maker: "Google", size: 16_947_541_728, params: "25 Mrd.", active: "3,8 Mrd.", strength: 7,
    about: "Mixture of Experts von Google: klug und trotzdem flott." },
  { model: "gpt-oss-20b-Q4_K_M.gguf", repo: "unsloth/gpt-oss-20b-GGUF", quant: "Q4_K_M", name: "GPT-OSS 20B", maker: "OpenAI", size: 11_624_759_488, params: "21 Mrd.", active: "3,6 Mrd.", strength: 6,
    about: "Die kleine Schwester von GPT-OSS 120B." },
  { model: "gemma-4-12b-it-Q4_K_M.gguf", repo: "unsloth/gemma-4-12b-it-GGUF", quant: "Q4_K_M", name: "Gemma 4 12B", maker: "Google", size: 7_121_861_440, params: "12 Mrd.", strength: 5,
    about: "Ausgewogen für PCs mit 16 GB und mehr." },
  { model: "Qwen3.5-9B-Q4_K_M.gguf", repo: "unsloth/Qwen3.5-9B-GGUF", quant: "Q4_K_M", name: "Qwen 3.5 9B", maker: "Alibaba", size: 5_680_522_464, params: "9 Mrd.", strength: 5,
    about: "Klug und noch gut zu Fuß auf Mittelklasse-PCs." },
  { model: "Qwen3.5-4B-Q4_K_M.gguf", repo: "unsloth/Qwen3.5-4B-GGUF", quant: "Q4_K_M", name: "Qwen 3.5 4B", maker: "Alibaba", size: 2_740_937_888, params: "4 Mrd.", strength: 3,
    about: "Stärker als 2B, braucht aber rund doppelt so viel Speicher." },
  { model: "Qwen3.5-2B-Q4_K_M.gguf", repo: "unsloth/Qwen3.5-2B-GGUF", quant: "Q4_K_M", name: "Qwen 3.5 2B", maker: "Alibaba", size: 1_280_835_840, params: "2 Mrd.", strength: 2,
    about: "James' Standard: läuft auf fast jedem PC, auch ohne Grafikkarte. Schnell und sparsam." },
];

/** James' Standardmodell: klein genug für jeden PC. Stärkere Modelle wählt der Nutzer selbst. */
export const STANDARD_MODEL = "Qwen3.5-2B-Q4_K_M.gguf";
export const JAMES_MODELS = [
  { file: STANDARD_MODEL, tier: "Standard", size: "2B", detail: "Schnelle Antworten" },
  { file: "Qwen3.5-4B-Q4_K_M.gguf", tier: "Standard", size: "4B", detail: "Ausgewogen" },
  { file: "Qwen3.5-9B-Q4_K_M.gguf", tier: "Pro", size: "9B", detail: "Komplexe Aufgaben" },
].map(item => ({ ...item, entry: FEATURED.find(m => m.model === item.file)! }));

export function jamesLabel(file: string) {
  const option = JAMES_MODELS.find(m => m.file === file);
  return option ? option.tier + " · " + option.size : modelTitle(file);
}

/** Standard für jeden PC: Qwen 3.5 2B. */
export function standardModel(_system?: SystemLike | null, _mode: MemoryMode = "spar"): string {
  return STANDARD_MODEL;
}

/** Ohne Grafikbeschleunigung zählt die Grafikkarte beim Abschätzen nicht mit. */
export function engineSystem<T extends SystemLike>(system: T | null | undefined, gpu: boolean): T | null {
  if (!system) return null;
  return gpu ? system : { ...system, vram: 0 };
}

/** Datei einer Hugging-Face-Variante auf diesem PC, z. B. `unsloth/Qwen3.5-2B-GGUF` + `Q4_K_M` → `Qwen3.5-2B-Q4_K_M.gguf`. */
export function variantFile<T extends { file: string; quant: string; incomplete?: boolean }>(repo: string, quant: string, files: T[]): T | null {
  if (!quant) return null;
  const base = (repo.split("/").pop() ?? repo).replace(/[-_.]?gguf$/i, "").toLowerCase();
  return files.find(f => !f.incomplete && f.quant.toLowerCase() === quant.toLowerCase() && f.file.toLowerCase().startsWith(base)) ?? null;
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

/** Nur ungepackte Modelle (F16, BF16, F32) lassen sich komprimieren. */
export function compressible(quant: string): boolean {
  return /^(F16|FP16|BF16|F32|FP32)$/i.test(quant.trim());
}

/** Stufen zum Komprimieren mit geschätzter Größe danach (Verhältnis zu F16; F32 ist doppelt so groß). */
export function compressOptions(size: number, quant: string): { quant: string; label: string; size: number }[] {
  if (!compressible(quant) || !(size > 0)) return [];
  const f16 = /32/.test(quant) ? size / 2 : size;
  return [
    { quant: "Q8_0", label: "Q8_0 · fast gleich gut", size: f16 * 0.53 },
    { quant: "Q4_K_M", label: "Q4_K_M · am kleinsten", size: f16 * 0.3 },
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

/** Lesbarer Name: `hf.co/autor/Modell-GGUF:Q4_K_M` und `Modell-Q4_K_M.gguf` werden „Modell · Q4_K_M“; `qwen3.5:4b` bleibt. */
export function shortName(name: string): string {
  const file = /^(.+?)[-_.]((?:UD-)?I?Q\d[A-Z0-9_]*|BF16|F16|F32|MXFP4)(?:-\d{5}-of-\d{5})?\.gguf$/i.exec(name);
  if (file) return `${file[1]} · ${file[2]}`;
  if (/\.gguf$/i.test(name)) return name.replace(/\.gguf$/i, "");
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

/**
 * Was nach dem Abmelden von einem Online-Anbieter (oder dem Entfernen seines Schlüssels) gespeichert wird.
 * War er das Hauptmodell, antwortet James wieder auf dem PC. Die Automatik geht dabei aus: Ein früher
 * gewählter API-Anbieter soll nicht unbemerkt wieder schwere Fragen bekommen.
 * Zeigt nur die Automatik auf den entfernten Anbieter, wird nur sie ausgeschaltet.
 */
export function autoCloudReset(provider: unknown, autoCloud: unknown, removed: string): { provider?: string; auto_cloud?: string } | null {
  const patch: { provider?: string; auto_cloud?: string } = {};
  if (provider === removed) { patch.provider = "local"; if (autoCloud) patch.auto_cloud = ""; }
  else if (autoCloud === removed) patch.auto_cloud = "";
  return Object.keys(patch).length ? patch : null;
}
