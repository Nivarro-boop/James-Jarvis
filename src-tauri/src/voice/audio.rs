//! Audio-Hilfen der nativen Stimme: Abschnitte glätten (wie früher `polishedWav`), Lautstärkeverlauf
//! für die Kugel und Dekodieren fertiger Audiodaten (WAV, MP3) zu Samples.

use anyhow::{anyhow, Result};

/// Ziel-Lautheit (RMS) jedes Abschnitts: gleich laut von Satz zu Satz.
const TARGET_RMS: f32 = 0.085;
/// Abstand der Messpunkte des Lautstärkeverlaufs in Sekunden.
pub const ENVELOPE_STEP: f32 = 0.04;

/// Weiche Begrenzung: leise Teile bleiben linear, Spitzen werden sanft abgerundet.
fn limit(x: f32) -> f32 {
    if x.abs() <= 0.7 {
        x
    } else {
        x.signum() * (0.7 + 0.28 * ((x.abs() - 0.7) / 0.28).tanh())
    }
}

/// Schneidet Stille ab, blendet weich ein und aus, gleicht die Lautheit an und hängt die Pause an.
/// None, wenn der Abschnitt nur Stille enthält.
pub fn polish(part: &[f32], rate: u32, pause: f32) -> Option<Vec<f32>> {
    let threshold = 0.004;
    let rate_f = rate as f32;
    let lead = (rate_f * 0.025).round() as usize;
    let tail = (rate_f * 0.11).round() as usize;
    let fade = (rate_f * 0.006).round() as usize;
    let start = part.iter().position(|v| v.abs() >= threshold)?;
    let end = part.len()
        - part
            .iter()
            .rev()
            .position(|v| v.abs() >= threshold)
            .unwrap_or(0);
    let left = start.saturating_sub(lead);
    let right = (end + tail).min(part.len());
    let mut piece = part[left..right].to_vec();
    let edge = fade.min(piece.len() / 2);
    for i in 0..edge {
        let blend = (1.0 - (std::f32::consts::PI * i as f32 / edge as f32).cos()) / 2.0;
        piece[i] *= blend;
        let last = piece.len() - 1 - i;
        piece[last] *= blend;
    }
    let (sum, count) = piece
        .iter()
        .filter(|v| v.abs() >= threshold)
        .fold((0.0f64, 0usize), |(s, c), v| {
            (s + (*v as f64) * (*v as f64), c + 1)
        });
    let rms = if count > 0 {
        (sum / count as f64).sqrt() as f32
    } else {
        0.0
    };
    let gain = if rms > 0.0 {
        (TARGET_RMS / rms).min(4.0)
    } else {
        1.0
    };
    for v in piece.iter_mut() {
        *v = limit(*v * gain);
    }
    let gap = ((rate_f * pause).round() as usize).saturating_sub(right - end);
    piece.extend(std::iter::repeat_n(0.0, gap));
    Some(piece)
}

/// RMS je Fenster, auf den lautesten Punkt bezogen (0 bis 1). Bei mehreren Kanälen über alle gemittelt.
pub fn envelope(samples: &[f32], rate: u32, channels: u16) -> Vec<f32> {
    let channels = channels.max(1) as usize;
    let size = ((rate as f32 * ENVELOPE_STEP).round() as usize).max(1) * channels;
    let mut out: Vec<f32> = samples
        .chunks(size)
        .map(|w| (w.iter().map(|v| v * v).sum::<f32>() / w.len() as f32).sqrt())
        .collect();
    let loudest = out.iter().cloned().fold(0.0f32, f32::max);
    if loudest < 1e-4 {
        out.iter_mut().for_each(|v| *v = 0.0);
    } else {
        out.iter_mut().for_each(|v| *v = (*v / loudest).min(1.0));
    }
    out
}

/// Pegel an Stelle `time` (Sekunden), linear zwischen den Messpunkten.
pub fn level_at(values: &[f32], time: f32) -> f32 {
    if values.is_empty() || !time.is_finite() || time < 0.0 {
        return 0.0;
    }
    let position = time / ENVELOPE_STEP;
    let index = position.floor() as usize;
    if index >= values.len() {
        return 0.0;
    }
    let next = values.get(index + 1).copied().unwrap_or(0.0);
    values[index] + (next - values[index]) * (position - index as f32)
}

/// Dekodiertes Audio: verschachtelte Samples, Abtastrate, Kanäle.
pub struct Pcm {
    pub samples: Vec<f32>,
    pub rate: u32,
    pub channels: u16,
}

/// Dekodiert WAV oder MP3.
pub fn decode(bytes: Vec<u8>) -> Result<Pcm> {
    use rodio::Source;
    let decoder = rodio::Decoder::try_from(std::io::Cursor::new(bytes))
        .map_err(|e| anyhow!("Audio unlesbar: {e}"))?;
    let rate = decoder.sample_rate().get();
    let channels = decoder.channels().get();
    let samples: Vec<f32> = decoder.collect();
    if samples.is_empty() {
        return Err(anyhow!("Die Stimme hat keine Audiodaten geliefert."));
    }
    Ok(Pcm {
        samples,
        rate,
        channels,
    })
}

pub fn resample_mono(pcm: &Pcm, target_rate: u32) -> Vec<f32> {
    use std::num::NonZero;
    let (Some(rate), Some(target), Some(channels)) = (
        NonZero::new(pcm.rate),
        NonZero::new(target_rate),
        NonZero::new(pcm.channels),
    ) else {
        return Vec::new();
    };
    let mono = pcm
        .samples
        .chunks_exact(channels.get() as usize)
        .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32);
    rodio::conversions::SampleRateConverter::new(mono, rate, target, rodio::math::nz!(1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polish_trims_silence_and_adds_the_pause() {
        let rate = 1000;
        let mut part = vec![0.0; 200];
        part.extend((0..300).map(|i| ((i as f32) * 0.3).sin() * 0.2));
        part.extend(vec![0.0; 400]);
        let out = polish(&part, rate, 0.5).unwrap();
        // Vorlauf 25 ms + Ton 300 + Nachlauf 110 + Pause (500 - 110).
        assert!(out.len() < part.len());
        assert!(out.len() >= 300 + 500);
        assert!(out.iter().all(|v| v.abs() <= 1.0));
        assert!(polish(&vec![0.0; 100], rate, 0.2).is_none());
    }

    #[test]
    fn envelope_is_relative_to_the_loudest_window() {
        let mut samples = vec![0.1; 400];
        samples.extend(vec![0.5; 400]);
        let env = envelope(&samples, 10_000, 1);
        assert_eq!(env.len(), 2);
        assert!((env[1] - 1.0).abs() < 1e-6);
        assert!((env[0] - 0.2).abs() < 1e-3);
        assert_eq!(level_at(&env, 10.0), 0.0);
    }
}
