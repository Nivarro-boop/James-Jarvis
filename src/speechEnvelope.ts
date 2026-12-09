// Lautstärkeverlauf eines vorgelesenen Satzes. Die Kugel bewegt sich damit im Takt der Stimme,
// ohne dass das Audio über einen eigenen AudioContext laufen muss.

/** Abstand der Messpunkte in Sekunden. */
export const ENVELOPE_STEP = 0.04;

/** RMS je Fenster, auf den lautesten Punkt des Satzes bezogen (0 bis 1). */
export function envelope(samples: Float32Array, sampleRate: number, step = ENVELOPE_STEP): Float32Array {
  const size = Math.max(1, Math.round(sampleRate * step));
  const out = new Float32Array(Math.ceil(samples.length / size));
  let loudest = 0;
  for (let i = 0; i < out.length; i++) {
    let sum = 0;
    const end = Math.min(samples.length, (i + 1) * size);
    for (let j = i * size; j < end; j++) sum += samples[j] * samples[j];
    out[i] = Math.sqrt(sum / Math.max(1, end - i * size));
    loudest = Math.max(loudest, out[i]);
  }
  // Leise Sätze nicht künstlich aufblasen: Stille bleibt Stille.
  if (loudest < 1e-4) return out.fill(0);
  for (let i = 0; i < out.length; i++) out[i] = Math.min(1, out[i] / loudest);
  return out;
}

/** Pegel an Stelle `time` (Sekunden), linear zwischen den Messpunkten. */
export function levelAt(values: Float32Array, time: number, step = ENVELOPE_STEP): number {
  if (!values.length || !(time >= 0)) return 0;
  const position = time / step;
  const index = Math.floor(position);
  if (index >= values.length) return 0;
  const next = index + 1 < values.length ? values[index + 1] : 0;
  return values[index] + (next - values[index]) * (position - index);
}
