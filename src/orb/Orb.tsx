import { useEffect, useRef } from "react";

type Palette = { light: string; mid: string; shade: string; rim: string };
const idle = { light: "#e2e5ff", mid: "#6b7bff", shade: "#2a3170", rim: "#5ed3c4" };
const colors: Record<string, Palette> = {
  idle, hearing: { light: "#dcfaf5", mid: "#5ed3c4", shade: "#16564f", rim: "#9aa5ff" },
  thinking: { light: "#ece4ff", mid: "#9a7bff", shade: "#3d2c7a", rim: "#7cc4ff" },
  speaking: { light: "#dcecff", mid: "#5b9cff", shade: "#23408a", rim: "#5ed3c4" },
};
const tau = Math.PI * 2;
// The same longitudes are projected along each contour.
const longitudes = Array.from({ length: 97 }, (_, i) => {
  const angle = i * tau / 96;
  return { cos: Math.cos(angle), sin: Math.sin(angle), cos2: Math.cos(2 * angle), sin2: Math.sin(2 * angle), ridge: Math.sin(3 * angle + 0.3) };
});

/** `levelSource` wird in jedem Bild gelesen, zum Beispiel der Pegel der eigenen Stimme. */
type Props = { state: string; level: number; levelSource?: () => number; size?: number; onClick?: () => void; label?: string; paused?: boolean };

export function Orb({ state, level, levelSource, size = 300, onClick, label = "James", paused = false }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const signal = useRef({ state, level, levelSource });
  signal.current = { state, level, levelSource };
  const interactive = !!onClick;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const density = Math.min(devicePixelRatio || 1, 2);
    canvas.width = canvas.height = size * density;
    ctx.setTransform(density, 0, 0, density, size / 2 * density, size / 2 * density);
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    const r = size * 0.31;
    const bands = size < 100 ? 20 : 60;
    const rows = Array.from({ length: bands - 1 }, (_, row) => {
      const lat = -Math.PI / 2 + Math.PI * (row + 1) / bands;
      return { lat, weight: Math.cos(lat) ** 1.6 };
    });
    let frame = 0;
    let last = 0;
    let phase = 0;
    let energy = 0;
    let visible = true;
    const paint = (time: number) => {
      const { state: mode, level: fixed, levelSource: source } = signal.current;
      const moving = !paused && !reduced.matches && !document.hidden && visible;
      if (moving) frame = requestAnimationFrame(paint);
      if (moving && last && time - last < (mode === "idle" ? 65 : 36)) return;
      const input = source ? source() : fixed;
      const palette = colors[mode] ?? (mode === "listening" || mode === "live" ? colors.hearing : mode === "transcribing" ? colors.thinking : idle);
      const elapsed = last ? Math.min(time - last, 100) / 1000 : 0;
      last = time;
      // Schnell anschwellen, langsamer abklingen: wirkt wie ein Atem statt wie ein Flackern.
      energy += (input - energy) * (input > energy ? 0.45 : 0.16);
      if (moving) phase += elapsed * (mode === "thinking" ? 0.85 : 0.32 + energy);
      const radius = r * (1 + (moving ? energy * 0.07 : 0));
      ctx.clearRect(-size / 2, -size / 2, size, size);
      ctx.save();
      ctx.scale(radius, radius);
      const orbit = (rx: number, ry: number, angle: number, start: number, end: number, stroke: string) => {
        ctx.beginPath(); ctx.ellipse(0, 0, rx, ry, angle, start, end);
        ctx.strokeStyle = stroke; ctx.lineWidth = 0.006; ctx.stroke();
      };
      orbit(1.52, 0.51, -0.39, 0, tau, "#9aa5ff40");
      orbit(1.33, 0.90, 0.66, 0, tau, "#5ed3c430");
      const halo = ctx.createRadialGradient(0, 0, 0.92, 0, 0, 1.34);
      const glow = Math.round(0x26 + energy * 0x50).toString(16).padStart(2, "0");
      halo.addColorStop(0, palette.mid + glow); halo.addColorStop(1, palette.mid + "00");
      ctx.fillStyle = halo; ctx.fillRect(-1.35, -1.35, 2.7, 2.7);
      ctx.save();
      ctx.beginPath(); ctx.arc(0, 0, 1, 0, tau); ctx.clip();
      const body = ctx.createRadialGradient(-0.50, -0.68, 0, 0.05, 0.04, 1.26);
      body.addColorStop(0, palette.mid); body.addColorStop(0.37, palette.shade);
      body.addColorStop(0.68, "#1f1b3a"); body.addColorStop(0.87, "#13183a"); body.addColorStop(1, "#0a0b1c");
      ctx.fillStyle = body; ctx.fillRect(-1, -1, 2, 2);
      const wire = ctx.createLinearGradient(-0.75, -0.85, 0.65, 0.83);
      wire.addColorStop(0, palette.light); wire.addColorStop(0.36, palette.mid); wire.addColorStop(0.64, "#7a62e6");
      wire.addColorStop(0.83, palette.rim); wire.addColorStop(1, "#d6f7ff");
      ctx.strokeStyle = wire; ctx.lineWidth = 0.007;
      const tilt = -0.47 + Math.sin(phase * 0.4) * 0.045;
      const cos = Math.cos(tilt), sin = Math.sin(tilt);
      ctx.beginPath();
      const pulse = 1 + energy * 0.9;
      for (const { lat, weight } of rows) {
        const amplitude = weight * pulse;
        const twist = lat * 2.5 + phase;
        const sinTwist = Math.sin(twist), cosTwist = Math.cos(twist);
        const ridge = 0.14 * Math.cos(lat * 3 - phase * 0.7);
        let front = false;
        for (const lon of longitudes) {
          const bend = amplitude * (0.24 * (lon.sin2 * cosTwist + lon.cos2 * sinTwist) + lon.ridge * ridge);
          const phi = lat + bend;
          const width = Math.cos(phi);
          const x = width * lon.cos, y = Math.sin(phi), z = width * lon.sin;
          const height = y * 0.954 - z * 0.30;
          const depth = y * 0.30 + z * 0.954;
          if (depth >= -0.015) {
            const px = x * cos - height * sin, py = x * sin + height * cos;
            if (front) ctx.lineTo(px, py); else ctx.moveTo(px, py);
          }
          front = depth >= -0.015;
        }
      }
      ctx.stroke();
      ctx.restore();
      orbit(1, 1, 0, 0, tau, palette.light + "80");
      orbit(1.52, 0.51, -0.39, 0.06, Math.PI - 0.03, "#c4b8ff95");
      ctx.restore();
    };
    const restart = () => {
      cancelAnimationFrame(frame);
      last = 0;
      if (!document.hidden && visible) paint(performance.now());
    };
    const observer = new IntersectionObserver(([entry]) => { visible = entry.isIntersecting; restart(); });
    observer.observe(canvas);
    document.addEventListener("visibilitychange", restart);
    reduced.addEventListener("change", restart);
    restart();
    return () => {
      observer.disconnect(); cancelAnimationFrame(frame);
      document.removeEventListener("visibilitychange", restart);
      reduced.removeEventListener("change", restart);
    };
  }, [size, paused, state, interactive]);

  const canvas = <canvas ref={canvasRef} aria-hidden="true" />;
  return onClick
    ? <button type="button" className="orb orb-interactive" style={{ width: size }} aria-label={label} onClick={onClick}>{canvas}</button>
    : <div className="orb" style={{ width: size }} role="img" aria-label={label}>{canvas}</div>;
}
