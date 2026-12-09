/** Kurzer, leiser Zweiklang über WebAudio; still, wenn das Fenster keinen Ton ausgeben darf. `notes` = Anzahl Töne. */
export function chime(high: boolean, notes = 2) {
  try {
    const audio = new AudioContext();
    Array.from({ length: notes }, (_, i) => i * 0.18).forEach((delay, i) => {
      const osc = audio.createOscillator();
      const gain = audio.createGain();
      osc.frequency.value = (high ? 880 : 660) * (i % 2 ? 1.5 : 1);
      gain.gain.setValueAtTime(0.0001, audio.currentTime + delay);
      gain.gain.exponentialRampToValueAtTime(0.12, audio.currentTime + delay + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, audio.currentTime + delay + 0.5);
      osc.connect(gain).connect(audio.destination);
      osc.start(audio.currentTime + delay);
      osc.stop(audio.currentTime + delay + 0.55);
    });
    setTimeout(() => void audio.close(), 600 + notes * 200);
  } catch { /* kein Ton verfügbar */ }
}
