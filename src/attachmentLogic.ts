// Reine Hilfsfunktionen für Dateianhänge im Chat (ohne Browser-/Tauri-Abhängigkeiten, testbar mit node --test).

export type AttachmentKind = "pdf" | "docx" | "xlsx" | "txt" | "csv" | "png" | "jpeg";

export interface ExtractedAttachment {
  name: string;
  kind: AttachmentKind;
  size_bytes: number;
  text: string;
  pages?: number | null;
  sheets: string[];
  ocr_used: boolean;
  truncated: boolean;
  location_hint: string;
}

export interface SendAttachment {
  name: string;
  kind: AttachmentKind;
  text: string;
  pages?: number | null;
  sheets: string[];
  ocr_used: boolean;
  truncated: boolean;
}

export interface AttachmentSummary {
  name: string;
  kind: string;
  location_hint: string;
  ocr_used: boolean;
}

export interface RoutePreview {
  cloud: boolean;
  provider: string;
  provider_label: string;
  model: string;
  reason: string;
}

export const MAX_IMAGE_BYTES = 8 * 1024 * 1024;
export const MAX_DOC_BYTES = 20 * 1024 * 1024;
export const MAX_ATTACHMENTS_PER_MESSAGE = 8;
export const MAX_TOTAL_EXTRACTED_BYTES = 140_000;
export const ACCEPTED_EXTENSIONS = ["pdf", "docx", "xlsx", "txt", "csv", "png", "jpg", "jpeg"] as const;
export const ACCEPTED_ATTR =
  ".pdf,.docx,.xlsx,.txt,.csv,.png,.jpg,.jpeg,application/pdf,application/vnd.openxmlformats-officedocument.wordprocessingml.document,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet,text/plain,text/csv,image/png,image/jpeg";

const PROVIDER_LABELS: Record<string, string> = {
  chatgpt: "ChatGPT",
  openai: "OpenAI",
  anthropic: "Claude",
  gemini: "Gemini",
  lmstudio: "LM Studio",
  ollama: "Ollama",
  mock: "Demo",
};

const CLOUD_PROVIDERS = new Set(["chatgpt", "openai", "anthropic", "gemini"]);

export function detectAttachmentKind(name: string): AttachmentKind | null {
  const idx = name.lastIndexOf(".");
  if (idx < 0 || idx === name.length - 1) return null;
  const ext = name.slice(idx + 1).toLowerCase();
  if (ext === "jpg" || ext === "jpeg") return "jpeg";
  if (ext === "pdf" || ext === "docx" || ext === "xlsx" || ext === "txt" || ext === "csv" || ext === "png") {
    return ext;
  }
  return null;
}

export function validateAttachmentFile(name: string, sizeBytes: number): string | null {
  const kind = detectAttachmentKind(name);
  if (!kind) {
    const ext = name.includes(".") ? `.${name.split(".").pop()?.toLowerCase() ?? ""}` : "ohne Endung";
    return `Das Format „${ext}“ von „${name}“ wird nicht unterstützt. Unterstützt werden PDF, DOCX, XLSX, TXT, CSV, PNG und JPEG.`;
  }
  if (sizeBytes === 0) {
    return `Die Datei „${name}“ ist leer.`;
  }
  const maxBytes = kind === "png" || kind === "jpeg" ? MAX_IMAGE_BYTES : MAX_DOC_BYTES;
  if (sizeBytes > maxBytes) {
    const maxMiB = Math.round(maxBytes / (1024 * 1024));
    return `Die Datei „${name}“ ist zu groß (${formatFileSize(sizeBytes)}). Maximal erlaubt sind ${maxMiB} MiB.`;
  }
  return null;
}

export function formatFileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1).replace(".", ",")} MiB`;
}

export function toSendAttachment(item: ExtractedAttachment): SendAttachment {
  return {
    name: item.name,
    kind: item.kind,
    text: item.text,
    pages: item.pages ?? null,
    sheets: item.sheets ?? [],
    ocr_used: item.ocr_used,
    truncated: item.truncated,
  };
}

/** Spiegelt die Routing-Regeln von src-tauri/src/router.rs für die sofortige Vorschau. */
export function localRoutePreview(
  settings: any,
  secrets: Record<string, boolean>,
  text: string,
  attachmentBytes: number,
  previousCloud = false,
): RoutePreview {
  const provider = String(settings?.provider ?? "lmstudio");
  const model = String(settings?.models?.[provider] ?? "");
  if (provider === "mock") {
    return { cloud: false, provider: "mock", provider_label: "Demo", model: "", reason: "Demo-Modus (lokal)" };
  }
  if (CLOUD_PROVIDERS.has(provider)) {
    return {
      cloud: true,
      provider,
      provider_label: PROVIDER_LABELS[provider] ?? provider,
      model,
      reason: "Aktiver Cloud-Anbieter",
    };
  }
  const autoCloud = String(settings?.auto_cloud ?? "");
  if ((provider === "ollama" || provider === "lmstudio") && CLOUD_PROVIDERS.has(autoCloud)) {
    const cloudReason = autoCloudReason(text, attachmentBytes, previousCloud);
    if (cloudReason) {
      const cloudModel = String(settings?.models?.[autoCloud] ?? "");
      const ready = autoCloud === "chatgpt"
        ? !!secrets.chatgpt && !!cloudModel
        : !!secrets[autoCloud] && !!cloudModel.trim();
      if (ready) {
        return {
          cloud: true,
          provider: autoCloud,
          provider_label: PROVIDER_LABELS[autoCloud] ?? autoCloud,
          model: cloudModel,
          reason: `Automatik · ${cloudReason}`,
        };
      }
    }
  }
  return {
    cloud: false,
    provider,
    provider_label: PROVIDER_LABELS[provider] ?? provider,
    model,
    reason: "Auf diesem PC",
  };
}

function autoCloudReason(text: string, attachmentBytes: number, previousCloud: boolean): string | null {
  const lower = text.trim().toLowerCase();
  const bare = lower.replace(/[.!? ]+$/, "");
  const words = lower.split(/[^a-z0-9äöüß]+/).filter(Boolean);
  const everyday = words.some((w) =>
    ["spät", "uhr", "datum", "wetter", "timer", "wecker", "erinner", "notier", "notiz", "lauter", "leiser", "musik", "spiel", "öffne", "stopp", "pause", "hallo", "danke"].some((e) => w.startsWith(e)),
  );
  if (previousCloud && !everyday && bare.length <= 12) return "Fortsetzung";
  if (lower.includes("```") || lower.split("\n").length >= 4) return "Code oder langer Text";
  if (lower.length >= 280) return "Lange Frage";
  if (["();", "=>", "fn ", "def ", "{ ", "</", "::"].some((s) => lower.includes(s))) return "Programmieren";
  if (["programmier", "debug", "analysier", "analyse", "vergleich", "bewert", "recherch", "zusammenfass", "fasse", "übersetz"].some((h) => words.some((w) => w.startsWith(h)))) {
    return "Vergleich oder Analyse";
  }
  if (attachmentBytes >= 280) return "Dateianhänge";
  return null;
}
