import { useEffect, useRef } from "react";
import { useStore } from "./store";

/** Wartet beim ersten Öffnen auf eine laufende Freigabe und gibt den Fokus zurück. */
export function useWorkspaceDialog() {
  const dialog = useRef<HTMLDialogElement>(null);
  const previous = useRef<Element | null>(null);
  const confirming = useStore(s => s.confirms.length > 0);

  useEffect(() => {
    const element = dialog.current;
    return () => {
      if (!element?.open) return;
      element.close();
      if (previous.current instanceof HTMLElement && previous.current.isConnected) previous.current.focus();
    };
  }, []);

  useEffect(() => {
    const element = dialog.current;
    if (!element || element.open || confirming) return;
    previous.current = document.activeElement;
    element.showModal();
  }, [confirming]);

  return dialog;
}
