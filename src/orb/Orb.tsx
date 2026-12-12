import { useEffect, useRef, useState } from "react";
import { advance, createMotion, drawOrb, orbMode } from "./renderer";

/** `levelSource` wird in jedem Bild gelesen, zum Beispiel der Pegel der eigenen Stimme. */
type Props = { state: string; level: number; levelSource?: () => number; size?: number; onClick?: () => void; label?: string; paused?: boolean };

export function Orb({ state, level, levelSource, size = 300, onClick, label = "James", paused = false }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const signal = useRef({ level, levelSource });
  signal.current = { level, levelSource };
  const interactive = !!onClick;

  const mode = orbMode(state);
  const [motion] = useState(() => createMotion(mode));

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    let frame = 0, timer = 0, last = 0, side = 0;
    let visible = true, focused = document.hasFocus();
    const cancel = () => {
      clearTimeout(timer);
      cancelAnimationFrame(frame);
    };
    const paint = (time: number) => {
      if (!side || document.hidden || !visible) return;
      const still = paused || reduced.matches;
      const dt = last ? Math.min((time - last) / 1000, .3) : 0;
      last = time;
      const { levelSource: source, level: fixed } = signal.current;
      advance(motion, mode, dt, source ? source() : fixed, still);
      drawOrb(ctx, motion, mode, side, still);
      if (still) return;
      // Auch bei ständig aktivem „Hey James“ nur bei Sprache schneller zeichnen.
      // Zwischen Bildern schlafen, statt jeden Bildschirmtakt abzurufen.
      const quiet = mode === "idle" || (mode === "listening" && motion.energy < .03);
      const interval = !focused ? 250 : quiet ? 83 : 36;
      timer = window.setTimeout(() => {
        frame = requestAnimationFrame(paint);
      }, Math.max(0, interval - 8 - (performance.now() - time)));
    };
    const restart = () => {
      cancel();
      last = 0;
      paint(performance.now());
    };
    const focusChanged = (event: Event) => {
      focused = event.type === "focus";
      if (!paused && !reduced.matches) restart();
    };
    const resize = () => {
      const next = Math.min(canvas.clientWidth, canvas.clientHeight);
      if (!next) { side = 0; cancel(); return; }
      // Feine Konturen auch auf Bildschirmen mit 100 % Skalierung glätten.
      const pixels = Math.round(next * Math.min(Math.max(devicePixelRatio || 1, 1.5), 2));
      if (next === side && canvas.width === pixels && canvas.height === pixels) return;
      side = next;
      if (canvas.width !== pixels || canvas.height !== pixels) canvas.width = canvas.height = pixels;
      ctx.setTransform(pixels / side, 0, 0, pixels / side, pixels / 2, pixels / 2);
      restart();
    };
    const bounds = new ResizeObserver(resize);
    bounds.observe(canvas);
    const observer = new IntersectionObserver(([entry]) => {
      if (visible === entry.isIntersecting) return;
      visible = entry.isIntersecting;
      restart();
    });
    observer.observe(canvas);
    window.addEventListener("focus", focusChanged);
    window.addEventListener("blur", focusChanged);
    window.addEventListener("resize", resize);
    document.addEventListener("visibilitychange", restart);
    reduced.addEventListener("change", restart);
    resize();
    return () => {
      bounds.disconnect();
      observer.disconnect();
      cancel();
      window.removeEventListener("focus", focusChanged);
      window.removeEventListener("blur", focusChanged);
      window.removeEventListener("resize", resize);
      document.removeEventListener("visibilitychange", restart);
      reduced.removeEventListener("change", restart);
    };
  }, [motion, mode, paused, interactive, size]);

  const canvas = <canvas ref={canvasRef} aria-hidden="true" />;
  return onClick
    ? <button type="button" className="orb orb-interactive" style={{ width: size }} aria-label={label} onClick={onClick}>{canvas}</button>
    : <div className="orb" style={{ width: size }} role="img" aria-label={label}>{canvas}</div>;
}
