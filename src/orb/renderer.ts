// Geometrie, Farbwerte und Wellen aus der James-Stitch-Vorlage.
// Alle Koordinaten sind in CSS-Pixeln relativ zur Kugelmitte.
type RGB = readonly [number, number, number];
type Style = {
  primary: RGB; secondary: RGB; highlight: RGB;
  rotation: number; wave: number; amplitude: number; orbit: number; glow: number;
};
const light: RGB = [226, 229, 255], lavender: RGB = [154, 165, 255], indigo: RGB = [107, 123, 255], mint: RGB = [94, 211, 196];
const styles = {
  idle: { primary: indigo, secondary: lavender, highlight: light, rotation: .22, wave: .9, amplitude: .045, orbit: .25, glow: .2 },
  listening: { primary: mint, secondary: [154,235,224], highlight: [226,255,250], rotation: .42, wave: 2.1, amplitude: .11, orbit: .55, glow: .28 },
  thinking: { primary: [122,98,230], secondary: lavender, highlight: light, rotation: .78, wave: 2.6, amplitude: .07, orbit: 1.05, glow: .3 },
  speaking: { primary: [91,156,255], secondary: mint, highlight: light, rotation: .52, wave: 3.1, amplitude: .135, orbit: .68, glow: .32 },
  loading: { primary: lavender, secondary: indigo, highlight: light, rotation: .45, wave: 1.2, amplitude: .03, orbit: .85, glow: .18 },
} satisfies Record<string, Style>;
type Mode = keyof typeof styles;
export function orbMode(state: string): Mode {
  switch (state) {
    case "hearing": case "live": case "listening": return "listening";
    case "thinking": case "transcribing": return "thinking";
    case "opening": case "loading": return "loading";
    case "speaking": return "speaking";
    default: return "idle";
  }
}

const tau = 2 * Math.PI;
const maxSegments = 96;
const contourCount = 60;
const mix = (a: number, b: number, t: number) => a + (b - a) * t;
const blend = (a: RGB, b: RGB, t: number): RGB => [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)];
const rgb = (c: RGB) => `rgb(${Math.round(c[0])},${Math.round(c[1])},${Math.round(c[2])})`;
const rgba = (c: RGB, a: number) => `rgba(${Math.round(c[0])},${Math.round(c[1])},${Math.round(c[2])},${a.toFixed(3)})`;

export function createMotion(mode: Mode) {
  return { points: new Float32Array(contourCount * (maxSegments + 1) * 3), style: { ...styles[mode] } as Style, phase: 1.4, angle: 0, orbit: .7, energy: 0, tilt: .42, axial: -.28 };
}
type Motion = ReturnType<typeof createMotion>;

export function advance(m: Motion, mode: Mode, seconds: number, level: number, reduced: boolean) {
  const t = reduced ? 1 : 1 - Math.exp(-4.5 * seconds);
  const target = styles[mode], s = m.style;
  for (const key of ["primary", "secondary", "highlight"] as const) s[key] = blend(s[key], target[key], t);
  for (const key of ["rotation", "wave", "amplitude", "orbit", "glow"] as const) s[key] = mix(s[key], target[key], t);
  m.tilt = mix(m.tilt, mode === "thinking" ? .65 : .42, t);
  m.axial = mix(m.axial, mode === "speaking" ? 0 : -.28, t);
  const input = Number.isFinite(level) ? Math.min(1, Math.max(level, 0)) : 0;
  m.energy = reduced ? 0 : mix(m.energy, input, 1 - Math.exp(-seconds * (input > m.energy ? 18 : 6)));
  if (!reduced) {
    m.phase += seconds * s.wave;
    m.angle += seconds * s.rotation;
    m.orbit += seconds * s.wave * s.orbit;
  }
}

type Ctx = CanvasRenderingContext2D;
function circle(ctx: Ctx, r: number, x = 0, y = 0) {
  ctx.beginPath();
  ctx.arc(x, y, r, 0, tau);
}

function rings(ctx: Ctx, m: Motion, radius: number, mode: Mode, large: boolean, front: boolean) {
  const { style: s } = m;
  const thinking = mode === "thinking";
  const orbits = thinking ? [[.92,1.15,1.20,1],[-.88,1.22,1.32,-.72],[.08,1.28,1.4,1.35]]
    : [[.64,1.15,1.26,1],[-.52,1.22,1.36,-.72]];
  for (const [tilt, pitch, scale, speed] of orbits) {
    const rx = radius * scale, ry = rx * Math.cos(pitch), angle = m.orbit * speed;
    ctx.save();
    ctx.rotate(tilt + (thinking ? Math.sin(angle * .45) * .16 : Math.sin(angle * .25) * .05));
    if (mode === "loading") {
      ctx.setLineDash(large ? [10,8] : [6,5]);
      ctx.lineDashOffset = -m.phase * 18 * Math.sign(speed);
    }
    ctx.beginPath();
    ctx.ellipse(0, 0, rx, ry, 0, front ? 0 : Math.PI, front ? Math.PI : tau);
    ctx.strokeStyle = front ? rgba(s.highlight, thinking ? .65 : .42) : rgba(s.secondary, thinking ? .28 : .16);
    ctx.lineWidth = front ? (large ? 1.15 : .85) : (large ? .9 : .7);
    ctx.stroke();
    if (front) for (let i = 0; i < (thinking ? 2 : 1); i++) {
      const a = angle + Math.PI * i;
      if (Math.sin(a) < 0) continue;
      const x = Math.cos(a) * rx, y = Math.sin(a) * ry, glow = large ? 9 : 5.5;
      const gradient = ctx.createRadialGradient(x, y, 0, x, y, glow);
      gradient.addColorStop(0, rgba(s.highlight, .88));
      gradient.addColorStop(1, rgba(s.highlight, 0));
      ctx.fillStyle = gradient;
      circle(ctx, glow, x, y);
      ctx.fill();
      ctx.fillStyle = rgb(s.highlight);
      circle(ctx, large ? 2.2 : 1.5, x, y);
      ctx.fill();
    }
    ctx.restore();
  }
}

function latitudes(n: number) {
  return Array.from({ length: n }, (_, i) => {
    const ratio = i / (n - 1), lat = (ratio - .5) * Math.PI * .94;
    const eq = Math.cos(lat);
    return { ratio, lat, fade: Math.cos(lat * .75), peak: eq ** 2.2, boost: eq * eq * .38 };
  });
}
const full = latitudes(contourCount), mini = latitudes(24);

function contours(ctx: Ctx, m: Motion, r: number, mode: Mode, size: number, still: boolean) {
  const { phase: p, energy, style: s } = m;
  const segments = size < 110 ? 40 : size > 260 && mode !== "idle" ? maxSegments : 64;
  const rows = size < 110 ? mini : full;
  const loading = mode === "loading", speaking = mode === "speaking";
  const progress = !loading ? 1 : still ? .46 : .2 + .8 * (.5 - .5 * Math.cos(p * .24 * tau));
  const stop = Math.floor(segments * progress);
  const cs = Math.cos(m.angle), sn = Math.sin(m.angle);
  const tiltC = Math.cos(m.tilt), tiltS = Math.sin(m.tilt);
  const axisC = Math.cos(m.axial), axisS = Math.sin(m.axial);
  let amp = s.amplitude;
  if (!still && mode === "listening") amp *= .65 + energy * 1.35 * (.6 + .4 * Math.sin(p * 2.1));
  if (!still && speaking) amp *= .75 + energy * 1.65 * (.55 + .45 * Math.abs(Math.sin(p * 3.1) * Math.cos(p * 1.7)));
  const line = size > 260 ? .88 : .68;
  ctx.save();
  circle(ctx, r * 1.06);
  ctx.clip();
  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  // Einmal projizieren. Zusammenhängende Abschnitte ähnlicher Tiefe gemeinsam zeichnen.
  const projected = m.points;
  for (const [i, row] of rows.entries()) {
    const { ratio, lat, peak } = row;
    const start = loading ? ratio * Math.PI * 2.2 + p * .5 : 0;
    let j = i * (segments + 1) * 3;
    for (let k = 0; k <= stop; k++) {
      const u = start + k / segments * tau;
      let radial: number, offset: number;
      if (speaking) {
        radial = Math.sin(u * 7 + p * 2.8) * .48 * peak;
        offset = Math.sin(u * 6 - p * 2.1) * 1.85 * peak;
      } else if (mode === "thinking") {
        radial = Math.sin(u * 5 + p * 1.6 + ratio * 10) * .28;
        offset = Math.cos(u * 6 - p * 1.4 + ratio * 8) * 1.05;
      } else {
        radial = Math.sin(u * 3 + p + ratio * 6.5) * .24 + Math.cos(u * 5 - p * .85 + ratio * 4) * .12;
        offset = Math.sin(u * 2 + p * .7 + ratio * 3) * .85 + Math.cos(u * 4 - p * .5) * .35;
      }
      const radius = .985 + amp * radial, latitude = lat + amp * offset;
      const w = radius * Math.cos(latitude), x = w * Math.cos(u), y = radius * Math.sin(latitude), z = w * Math.sin(u);
      const xr = x * cs - z * sn, zr = x * sn + z * cs;
      const yt = y * tiltC - zr * tiltS, depth = y * tiltS + zr * tiltC;
      const scale = r / (1 - depth / 4.5);
      projected[j++] = (xr * axisC - yt * axisS) * scale;
      projected[j++] = (xr * axisS + yt * axisC) * scale;
      projected[j++] = depth;
    }
  }
  for (const front of [false, true]) {
    // Auf der schwach sichtbaren Rückseite reichen zwei Helligkeitsstufen.
    const steps = front ? 6 : 2;
    ctx.globalCompositeOperation = front ? "lighter" : "source-over";
    for (const [i, row] of rows.entries()) {
      const color = blend(s.primary, s.secondary, .5 + .5 * Math.sin(row.ratio * tau + p * .35));
      const dim = rgb(color), bright = rgb(blend(color, s.highlight, .6));
      const boost = speaking ? row.boost : 0;
      let bucket = -1;
      let j = i * (segments + 1) * 3;
      for (let k = 1; k <= stop; k++) {
        j += 3;
        const z = (projected[j - 1] + projected[j + 2]) * .5;
        const group = (z >= 0) !== front ? -1 : Math.min(steps - 1, Math.floor(Math.abs(z) * steps));
        if (group !== bucket) {
          if (bucket !== -1) ctx.stroke();
          bucket = group;
          if (bucket === -1) continue;
          const depth = (bucket + .5) / steps;
          ctx.strokeStyle = front && (depth > .48 || boost > .14) ? bright : dim;
          ctx.globalAlpha = row.fade * (front ? Math.min(.92, .14 + depth * .44 + boost) : .11 - depth * .07);
          ctx.lineWidth = line * (front ? .8 + depth * .6 + boost * 1.4 : .7);
          ctx.beginPath();
          ctx.moveTo(projected[j-3], projected[j-2]);
        }
        if (bucket !== -1) ctx.lineTo(projected[j], projected[j+1]);
      }
      if (bucket !== -1) ctx.stroke();
      if (front && loading && i % 3 === 0 && projected[j+2] > -.25) {
        ctx.globalAlpha = .95;
        ctx.fillStyle = rgb(s.highlight);
        circle(ctx, size > 260 ? 2.1 : 1.4, projected[j], projected[j+1]);
        ctx.fill();
      }
    }
  }
  ctx.restore();
}

export function drawOrb(ctx: Ctx, m: Motion, mode: Mode, size: number, still: boolean) {
  const { phase: p, energy, style: s } = m;
  const large = size > 260, thinking = mode === "thinking", speaking = mode === "speaking";
  const pulse = speaking ? Math.sin(p * 2.2) * .032 * (.5 + energy)
    : mode === "listening" ? Math.sin(p * 1.4) * .024 * (.5 + energy)
    : thinking ? Math.sin(p * 1.8) * .014 : Math.sin(p * .65) * .012;
  const r = size * .34 * (still ? 1 : 1 + pulse);
  const half = size / 2;
  ctx.clearRect(-half, -half, size, size);
  const halo = ctx.createRadialGradient(0, 0, r * .18, 0, 0, half);
  halo.addColorStop(0, rgba(s.primary, s.glow * 1.25));
  halo.addColorStop(.55, rgba(s.secondary, s.glow * .36));
  halo.addColorStop(1, rgba(s.secondary, 0));
  ctx.fillStyle = halo;
  ctx.fillRect(-half, -half, size, size);

  if (mode === "listening") {
    for (let i = 0; i < 3; i++) {
      const t = still ? .25 + i * .2 : (p * .38 + i / 3) % 1;
      ctx.strokeStyle = rgba(s.primary, (1 - t) * (.58 + energy * .27));
      ctx.lineWidth = large ? 1.6 : 1.15;
      circle(ctx, mix(r * 1.08, half - 1, t));
      ctx.stroke();
    }
  } else if (mode === "loading") {
    ctx.strokeStyle = rgba(s.highlight, .52);
    ctx.lineWidth = large ? 1.6 : 1.1;
    ctx.beginPath();
    ctx.arc(0, 0, r * 1.14, -tau / 4, -tau / 4 + (still ? Math.PI * 1.15 : (p * .55) % tau));
    ctx.stroke();
  }
  rings(ctx, m, r, mode, large, false);
  const body = ctx.createRadialGradient(-r * .28, -r * .28, r * .08, 0, 0, r);
  body.addColorStop(0, "rgba(28,32,72,.72)");
  body.addColorStop(.45, "rgba(12,14,34,.88)");
  body.addColorStop(.85, "rgba(10,11,28,.96)");
  body.addColorStop(1, "rgba(10,11,28,.99)");
  ctx.fillStyle = body;
  circle(ctx, r);
  ctx.fill();
  contours(ctx, m, r, mode, size, still);

  const alpha = thinking ? .68 : speaking ? .32 : .12;
  const focus = ctx.createRadialGradient(0, 0, 0, 0, 0, r * (thinking ? .78 : .56));
  focus.addColorStop(0, rgba(s.highlight, alpha));
  focus.addColorStop(.4, rgba(s.primary, alpha * .52));
  focus.addColorStop(1, rgba(s.primary, 0));
  circle(ctx, r);
  ctx.fillStyle = focus;
  ctx.fill();
  const reflection = ctx.createRadialGradient(-r * .38, -r * .38, r * .02, -r * .32, -r * .32, r * .58);
  reflection.addColorStop(0, rgba(s.highlight, .22));
  reflection.addColorStop(.5, rgba(s.secondary, .06));
  reflection.addColorStop(1, rgba(s.secondary, 0));
  ctx.fillStyle = reflection;
  ctx.fill();
  const rim = ctx.createLinearGradient(-r, -r, r, r);
  rim.addColorStop(0, rgba(s.highlight, speaking || mode === "listening" ? .62 : .38));
  rim.addColorStop(.5, rgba(s.primary, .16));
  rim.addColorStop(1, rgba(s.secondary, .32));
  ctx.strokeStyle = rim;
  ctx.lineWidth = large ? 1.45 : 1.1;
  ctx.stroke();
  rings(ctx, m, r, mode, large, true);
}
