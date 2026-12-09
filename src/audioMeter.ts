// Mikrofonpegel für Sprachende, Freihändig-Modus und Klatschen.
// Bevorzugt ein AudioWorklet: Es misst lückenlos alle 10 ms und wird nicht gedrosselt,
// wenn das Fenster im Hintergrund liegt. Ohne Worklet misst ein Intervall im Fenster.

export interface Meter {
  /** true, wenn die Messung auch im Hintergrund zuverlässig weiterläuft. */
  background: boolean;
  close(): void;
}

/** `onBlock` erhält RMS, Spitzenwert (0 bis 1) und die Zeit in Millisekunden. */
export async function startMeter(stream: MediaStream, onBlock: (rms: number, peak: number, time: number) => void): Promise<Meter> {
  const context = new AudioContext();
  const close = () => { void context.close().catch(() => {}); };
  try {
    // Ohne Nutzergeste kann resume() hängen; die Messung startet dann, sobald es geht.
    await Promise.race([context.resume().catch(() => {}), new Promise(resolve => setTimeout(resolve, 500))]);
    const source = context.createMediaStreamSource(stream);
    try {
      await context.audioWorklet.addModule("/level-meter.js");
      const node = new AudioWorkletNode(context, "level-meter", { numberOfInputs: 1, numberOfOutputs: 1, outputChannelCount: [1] });
      node.port.onmessage = ({ data }: MessageEvent<[number, number, number]>) => onBlock(data[0], data[1], data[2] * 1000);
      // Stumm an den Ausgang gehängt, damit der Browser den Knoten sicher berechnet.
      const mute = context.createGain();
      mute.gain.value = 0;
      source.connect(node).connect(mute).connect(context.destination);
      return { background: true, close: () => { node.port.onmessage = null; close(); } };
    } catch {
      const analyser = context.createAnalyser();
      analyser.fftSize = 1024;
      source.connect(analyser);
      const samples = new Float32Array(analyser.fftSize);
      const timer = setInterval(() => {
        analyser.getFloatTimeDomainData(samples);
        let sum = 0;
        let peak = 0;
        for (const value of samples) {
          sum += value * value;
          peak = Math.max(peak, Math.abs(value));
        }
        onBlock(Math.sqrt(sum / samples.length), peak, performance.now());
      }, 20);
      return { background: false, close: () => { clearInterval(timer); close(); } };
    }
  } catch (error) {
    close();
    throw error;
  }
}
