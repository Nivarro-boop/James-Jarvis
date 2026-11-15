// Der Orb: ruhige, leuchtende Kugel auf Canvas. Zustand bestimmt Farbe und Bewegung.
// Animation pausiert, wenn das Fenster nicht sichtbar ist (spart Leistung).

import { useEffect, useRef } from "react";

interface Props {
  state: string;
  level: number;
  size?: number;
  onClick?: () => void;
}

const PALETTE: Record<string, [number, number, number][]> = {
  idle: [[96, 132, 255], [150, 110, 255]],
  listening: [[70, 220, 255], [90, 150, 255]],
  hearing: [[90, 240, 220], [70, 200, 255]],
  transcribing: [[120, 200, 255], [150, 130, 255]],
  thinking: [[170, 120, 255], [255, 120, 210]],
  speaking: [[110, 190, 255], [120, 255, 220]],
};

export function Orb({ state, level, size = 260, onClick }: Props) {
  const ref = useRef<HTMLCanvasElement>(null);
  const live = useRef({ state, level });
  live.current = { state, level };

  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = size * dpr;
    canvas.height = size * dpr;
    ctx.scale(dpr, dpr);

    let raf = 0;
    let energy = 0;
    // Wellenringe laufen nach außen, solange Jarvis hört oder spricht.
    const ripples: number[] = [];
    let lastRipple = 0;
    const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    const start = performance.now();

    const draw = (now: number) => {
      raf = requestAnimationFrame(draw);
      if (document.hidden) return;
      const t = (now - start) / 1000;
      const { state: s, level: l } = live.current;
      const colors = PALETTE[s] ?? PALETTE.idle;
      const target = s === "speaking" || s === "hearing" ? 0.35 + l * 0.9 : s === "thinking" ? 0.45 : s === "listening" ? 0.25 : 0.1;
      energy += (target - energy) * 0.08;

      const c = size / 2;
      const base = size * 0.27;
      const pulse = 1 + Math.sin(t * (s === "thinking" ? 3.2 : 1.3)) * 0.025 + energy * 0.12;
      const r = base * pulse;
      ctx.clearRect(0, 0, size, size);

      // weicher Schein
      const glow = ctx.createRadialGradient(c, c, r * 0.6, c, c, size * 0.5);
      glow.addColorStop(0, rgba(colors[0], 0.28 + energy * 0.25));
      glow.addColorStop(1, rgba(colors[0], 0));
      ctx.fillStyle = glow;
      ctx.fillRect(0, 0, size, size);

      // wandernde Farbflecken im Kern
      ctx.save();
      ctx.beginPath();
      ctx.arc(c, c, r, 0, Math.PI * 2);
      ctx.clip();
      ctx.fillStyle = "#0a0d16";
      ctx.fillRect(0, 0, size, size);
      const speed = s === "thinking" ? 1.6 : 0.5 + energy;
      for (let i = 0; i < 4; i++) {
        const a = t * speed * (0.6 + i * 0.23) + i * 1.7;
        const x = c + Math.cos(a) * r * 0.45;
        const y = c + Math.sin(a * 1.3) * r * 0.45;
        const blob = ctx.createRadialGradient(x, y, 0, x, y, r * 1.1);
        blob.addColorStop(0, rgba(colors[i % 2], 0.85));
        blob.addColorStop(1, rgba(colors[i % 2], 0));
        ctx.fillStyle = blob;
        ctx.fillRect(0, 0, size, size);
      }
      // Glanzlicht
      const hl = ctx.createRadialGradient(c - r * 0.35, c - r * 0.4, 0, c - r * 0.35, c - r * 0.4, r * 0.9);
      hl.addColorStop(0, "rgba(255,255,255,0.35)");
      hl.addColorStop(1, "rgba(255,255,255,0)");
      ctx.fillStyle = hl;
      ctx.fillRect(0, 0, size, size);
      ctx.restore();

      // Wellenringe
      const active = s === "speaking" || s === "hearing" || s === "thinking";
      if (active && !reduced && t - lastRipple > (s === "thinking" ? 1.4 : 0.9 - Math.min(0.5, energy * 0.5))) {
        ripples.push(t);
        lastRipple = t;
      }
      for (let i = ripples.length - 1; i >= 0; i--) {
        const age = (t - ripples[i]) / 2.2;
        if (age >= 1) { ripples.splice(i, 1); continue; }
        ctx.beginPath();
        ctx.arc(c, c, r + 8 + age * (size * 0.5 - r - 8), 0, Math.PI * 2);
        ctx.strokeStyle = rgba(colors[i % 2], (1 - age) * 0.35);
        ctx.lineWidth = 1.5 * (1 - age) + 0.4;
        ctx.stroke();
      }

      // kleine Funken, die die Kugel umkreisen
      if (!reduced) {
        for (let i = 0; i < 7; i++) {
          const a = t * (0.25 + i * 0.05 + energy * 0.5) + i * 0.9;
          const dist = r + 22 + Math.sin(t * 0.8 + i * 2.1) * 10 + energy * 16;
          const x = c + Math.cos(a) * dist;
          const y = c + Math.sin(a) * dist * 0.92;
          ctx.beginPath();
          ctx.arc(x, y, 1.1 + (i % 3) * 0.5, 0, Math.PI * 2);
          ctx.fillStyle = rgba(colors[i % 2], 0.25 + 0.4 * Math.abs(Math.sin(t * 1.3 + i)));
          ctx.fill();
        }
      }

      // feiner Ring
      ctx.beginPath();
      ctx.arc(c, c, r + 10 + energy * 14, 0, Math.PI * 2);
      ctx.strokeStyle = rgba(colors[1], 0.18 + energy * 0.3);
      ctx.lineWidth = 1.2;
      ctx.stroke();
    };
    raf = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(raf);
  }, [size]);

  return (
    <canvas
      ref={ref}
      className={onClick ? "orb orb-interactive" : "orb"}
      style={{ width: size, height: size }}
      onClick={onClick}
      onKeyDown={onClick ? (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); e.stopPropagation(); onClick(); } } : undefined}
      tabIndex={onClick ? 0 : undefined}
      role={onClick ? "button" : "img"}
      aria-label={onClick ? "Jarvis – sprechen oder stoppen" : "Jarvis"}
    />
  );
}

function rgba(c: [number, number, number], a: number) {
  return `rgba(${c[0]},${c[1]},${c[2]},${Math.max(0, Math.min(1, a))})`;
}
