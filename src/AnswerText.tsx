import { useMemo, type MouseEventHandler } from "react";
import { renderMarkdown } from "./markdown";

const COPY_BUTTON = '<button type="button" class="code-copy">Kopieren</button>';

export default function AnswerText({ text, onInteract }: { text: string; onInteract: MouseEventHandler<HTMLDivElement> }) {
  // Die Schaltfläche kommt erst nach der Bereinigung hinzu.
  const html = useMemo(() => renderMarkdown(text).replaceAll("<pre>", "<pre>" + COPY_BUTTON), [text]);
  return <div className="jarvis" onClick={onInteract} onAuxClick={onInteract} dangerouslySetInnerHTML={{ __html: html }} />;
}
