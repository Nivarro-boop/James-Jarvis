import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Cloud, FileSpreadsheet, FileText, Image as ImageIcon, LoaderCircle, Monitor, X } from "lucide-react";
import { getBackend } from "./backend";
import { useStore } from "./store";
import {
  MAX_ATTACHMENTS_PER_MESSAGE, attachmentCountProblem, attachmentDetail, extractedBytes, formatFileSize, toSendAttachment, validateAttachmentFile,
  type AttachmentSummary, type ExtractedAttachment, type RoutePreview, type SendAttachment,
} from "./attachmentLogic";

/** Liest eine Datei als Base64 ohne Data-URL-Präfix. */
export function fileBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
    reader.onerror = () => reject(new Error(`„${file.name}“ konnte nicht gelesen werden.`));
    reader.readAsDataURL(file);
  });
}

export interface PendingFile {
  id: number;
  name: string;
  size: number;
  state: "reading" | "ready" | "error";
  result?: ExtractedAttachment;
  error?: string;
}

/** Dateien für die nächste Nachricht: auswählen, lokal auslesen, entfernen. */
export function useAttachments() {
  const [files, setFiles] = useState<PendingFile[]>([]);
  const [notice, setNotice] = useState("");
  const nextId = useRef(1);
  // Nach clear() kommen späte Ergebnisse nicht mehr zurück in die Liste.
  const generation = useRef(0);

  // Aktuelle Liste auch zwischen zwei Renderings, damit schnelle Zugaben richtig zählen.
  const list = useRef<PendingFile[]>([]);
  const commit = (next: PendingFile[]) => { list.current = next; setFiles(next); };

  const add = useCallback((incoming: File[]) => {
    if (incoming.length === 0) return;
    const problem = attachmentCountProblem(list.current.length, incoming.length);
    setNotice(problem ?? "");
    const accepted = incoming.slice(0, Math.max(0, MAX_ATTACHMENTS_PER_MESSAGE - list.current.length));
    const fresh = accepted.map((file): PendingFile => {
      const error = validateAttachmentFile(file.name, file.size);
      return { id: nextId.current++, name: file.name, size: file.size, state: error ? "error" : "reading", error: error ?? undefined };
    });
    commit([...list.current, ...fresh]);
    fresh.forEach((entry, i) => { if (entry.state === "reading") void read(entry.id, accepted[i]); });
  }, []);

  const read = async (id: number, file: File) => {
    const started = generation.current;
    const update = (change: Partial<PendingFile>) => {
      if (generation.current !== started) return;
      commit(list.current.map(entry => entry.id === id ? { ...entry, ...change } : entry));
    };
    try {
      const result = await (await getBackend()).extractAttachment(file.name, await fileBase64(file));
      update({ state: "ready", result });
    } catch (error) {
      update({ state: "error", error: error instanceof Error ? error.message : String(error) });
    }
  };

  const remove = useCallback((id: number) => {
    setNotice("");
    commit(list.current.filter(entry => entry.id !== id));
  }, []);

  const clear = useCallback(() => {
    generation.current += 1;
    setNotice("");
    commit([]);
  }, []);

  const consumeSent = useCallback((ids: ReadonlySet<number>) => {
    const remaining = list.current.filter(entry => !ids.has(entry.id));
    if (remaining.length === 0) setNotice("");
    commit(remaining);
  }, []);

  const ready = useMemo(() =>
    files.flatMap(entry => entry.state === "ready" && entry.result ? [toSendAttachment(entry.result)] : []),
  [files]);
  const reading = files.some(entry => entry.state === "reading");
  const failed = files.some(entry => entry.state === "error");
  return { files, ready, reading, failed, notice, setNotice, add, remove, clear, consumeSent };
}

function KindIcon({ kind }: { kind: string }) {
  if (kind === "png" || kind === "jpeg") return <ImageIcon aria-hidden="true" />;
  if (kind === "xlsx" || kind === "csv") return <FileSpreadsheet aria-hidden="true" />;
  return <FileText aria-hidden="true" />;
}

function kindOf(name: string): string {
  return name.split(".").pop()?.toLowerCase().replace("jpg", "jpeg") ?? "";
}

/** Dateien über dem Eingabefeld, jede mit Status und Entfernen-Knopf. */
export function AttachmentTray({ files, onRemove }: { files: PendingFile[]; onRemove: (id: number) => void }) {
  if (files.length === 0) return null;
  return <ul className="attach-list" aria-label="Angehängte Dateien">
    {files.map(entry => <li key={entry.id} className={`attach-chip attach-${entry.state}`}>
      {entry.state === "reading" ? <LoaderCircle className="spin" aria-hidden="true" /> : <KindIcon kind={entry.result?.kind ?? kindOf(entry.name)} />}
      <span className="attach-text">
        <span className="attach-name" title={entry.name}>{entry.name}</span>
        <small role={entry.state === "error" ? "alert" : undefined}>
          {entry.state === "reading" && `${formatFileSize(entry.size)} · wird lokal ausgelesen …`}
          {entry.state === "ready" && entry.result && `${formatFileSize(entry.size)} · ${attachmentDetail(entry.result)}`}
          {entry.state === "error" && entry.error}
        </small>
      </span>
      <button type="button" className="attach-remove" onClick={() => onRemove(entry.id)} aria-label={`${entry.name} entfernen`} title="Entfernen"><X /></button>
    </li>)}
  </ul>;
}

/** Zeigt vor dem Senden, ob die Dateiinhalte diesen PC verlassen. */
export function RouteNote({ text, ready }: { text: string; ready: SendAttachment[] }) {
  const settings = useStore(s => s.settings);
  const secrets = useStore(s => s.secrets);
  const thinking = useStore(s => s.state === "thinking");
  const bytes = useMemo(() => extractedBytes(ready), [ready]);
  const prompt = text.trim() || "Bitte werte die angehängten Dateien aus.";
  const hasAttachments = ready.length > 0;
  // Nur die Auskunft für den aktuellen Text und Modellkontext anzeigen.
  const request = useMemo(() => ({ prompt, bytes }), [prompt, bytes, settings, secrets, thinking, hasAttachments]);
  const [result, setResult] = useState<{ request: typeof request; preview: RoutePreview | null } | null>(null);
  useEffect(() => {
    if (!hasAttachments) return;
    let stale = false;
    const timer = window.setTimeout(() => {
      void getBackend()
        .then(backend => backend.previewSendRoute(request.prompt, request.bytes))
        .then(preview => { if (!stale) setResult({ request, preview }); })
        .catch(() => { if (!stale) setResult({ request, preview: null }); });
    }, 250);
    return () => { stale = true; window.clearTimeout(timer); };
  }, [request, hasAttachments]);
  if (!hasAttachments) return null;
  if (result?.request !== request) return <p className="composer-note route-note" role="status">Ziel für die Dateiinhalte wird geprüft …</p>;
  const { preview } = result;
  if (!preview) return <p className="composer-note route-note" role="status">Das Ziel für die Dateiinhalte konnte nicht geprüft werden.</p>;
  const target = preview.model ? `${preview.provider_label} (${preview.model})` : preview.provider_label;
  return preview.cloud
    ? <p className="composer-note route-note route-cloud" role="status"><Cloud aria-hidden="true" />
      Geht an {target} · {preview.reason}. Die Dateiinhalte verlassen diesen PC.</p>
    : <p className="composer-note route-note" role="status"><Monitor aria-hidden="true" />
      Bleibt auf diesem PC · {target}.</p>;
}

/** Dateien unter einer gesendeten Nachricht. */
export function MessageAttachments({ items }: { items: AttachmentSummary[] }) {
  return <ul className="message-attachments" aria-label="Angehängte Dateien">
    {items.map((item, i) => <li key={`${item.name}-${i}`}>
      <KindIcon kind={item.kind} />
      <span className="attach-name" title={item.name}>{item.name}</span>
      <small>{attachmentDetail(item)}</small>
    </li>)}
  </ul>;
}
