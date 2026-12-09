// Misst Pegel (RMS) und Spitzenwert des Mikrofons in Blöcken von 10 ms.
// Läuft im Audio-Thread und damit auch dann weiter, wenn das Fenster verdeckt ist.
// Es werden nur diese zwei Zahlen weitergegeben, nie Audiodaten.
class LevelMeter extends AudioWorkletProcessor {
  constructor() {
    super();
    this.size = Math.max(64, Math.round(sampleRate / 100));
    this.sum = 0;
    this.peak = 0;
    this.count = 0;
  }

  process(inputs) {
    const channel = inputs[0] && inputs[0][0];
    if (channel) {
      for (let i = 0; i < channel.length; i++) {
        const value = channel[i];
        const level = value < 0 ? -value : value;
        this.sum += value * value;
        if (level > this.peak) this.peak = level;
        if (++this.count >= this.size) {
          this.port.postMessage([Math.sqrt(this.sum / this.count), this.peak, currentTime]);
          this.sum = 0;
          this.peak = 0;
          this.count = 0;
        }
      }
    }
    return true;
  }
}

registerProcessor("level-meter", LevelMeter);
