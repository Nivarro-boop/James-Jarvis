//! Eigene Stimme „James“ nativ: Supertonic 3 mit ONNX Runtime auf der CPU.
//! Gleicher Ablauf wie früher im Fenster (jamesVoice.ts): Dauer schätzen, Text kodieren,
//! Rauschen in mehreren Schritten zu Sprache formen, Vocoder. Der Text kommt fertig aufbereitet
//! (deutsche Aussprache, Abschnitte, `<de>`-Kennzeichen) aus der Oberfläche.

use super::files::{self, JAMES};
use anyhow::{anyhow, bail, Context, Result};
use ort::session::Session;
use ort::value::Tensor;
use serde_json::Value;
use std::path::Path;

/// Mischung der Grundstimmen (Summe 1): James liegt warm in mittlerer Lage. Der negative Anteil
/// nimmt das Flache von M4 heraus; vom Nutzer nach Hörproben gewählt. Gleich wie in `jamesVoice.ts`.
const MIX: &[(&str, f32)] = &[("M1", 0.9), ("M5", 0.3), ("M4", -0.2)];
/// Grundtempo des Modells (Empfehlung von Supertone); das Sprechtempo der Einstellungen wirkt darauf.
pub const BASE_SPEED: f32 = 1.05;
/// Schritte der Rauschformung auf der CPU (mehr klingt sauberer, kostet aber Zeit).
const STEPS: usize = 8;
/// Feiner geformt, doppelte Rechenzeit: für Sätze, auf die niemand wartet.
const FINE_STEPS: usize = 16;

pub struct Model {
    dp: Session,
    encoder: Session,
    estimator: Session,
    vocoder: Session,
    indexer: Vec<i64>,
    pub sample_rate: u32,
    chunk_size: usize,
    latent_dim: usize,
    ttl: (Vec<i64>, Vec<f32>),
    dp_style: (Vec<i64>, Vec<f32>),
}

pub fn ort_err<R>(error: ort::Error<R>) -> anyhow::Error {
    anyhow!("ONNX Runtime: {error}")
}

pub fn session(path: &Path, threads: usize) -> Result<Session> {
    static ENV: std::sync::OnceLock<Result<ort::environment::Environment, String>> =
        std::sync::OnceLock::new();
    let env = ENV
        .get_or_init(|| ort::init().build().map_err(|error| error.to_string()))
        .as_ref()
        .map_err(|error| anyhow!("ONNX Runtime: {error}"))?;
    Session::builder(env)
        .map_err(ort_err)?
        .with_intra_threads(threads)
        .map_err(ort_err)?
        .commit_from_file(path)
        .map_err(ort_err)
        .with_context(|| format!("{} laden", path.display()))
}

fn flatten(value: &Value, out: &mut Vec<f32>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| flatten(item, out)),
        Value::Number(n) => out.push(n.as_f64().unwrap_or(0.0) as f32),
        _ => {}
    }
}

/// Stil-Tensor einer Grundstimme: Form und flache Daten.
fn style_tensor(json: &Value, key: &str) -> Result<(Vec<i64>, Vec<f32>)> {
    let tensor = json
        .get(key)
        .ok_or_else(|| anyhow!("Stimmprofil ohne {key}"))?;
    let dims: Vec<i64> = tensor
        .get("dims")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Stimmprofil ohne Form"))?
        .iter()
        .map(|d| d.as_i64().unwrap_or(1))
        .collect();
    let mut data = Vec::new();
    flatten(tensor.get("data").unwrap_or(&Value::Null), &mut data);
    Ok((dims, data))
}

/// Gewichteter Mittelwert der Stil-Vektoren: eine eigene Klangfarbe zwischen den Grundstimmen.
fn mix_profile(styles: &[(Value, f32)], key: &str) -> Result<(Vec<i64>, Vec<f32>)> {
    let total: f32 = styles.iter().map(|(_, w)| w).sum::<f32>().max(f32::EPSILON);
    let mut mixed: Option<(Vec<i64>, Vec<f32>)> = None;
    for (json, weight) in styles {
        let (dims, data) = style_tensor(json, key)?;
        let share = weight / total;
        match &mut mixed {
            None => mixed = Some((dims, data.iter().map(|v| v * share).collect())),
            Some((_, acc)) => {
                if acc.len() != data.len() {
                    bail!("Die Grundstimmen passen nicht zusammen.");
                }
                acc.iter_mut().zip(&data).for_each(|(a, v)| *a += v * share);
            }
        }
    }
    let (mut dims, data) = mixed.ok_or_else(|| anyhow!("Kein Stimmprofil."))?;
    if let Some(first) = dims.first_mut() {
        *first = 1;
    }
    Ok((dims, data))
}

fn read_json(path: &Path) -> Result<Value> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("{} lesen", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

impl Model {
    pub fn load(threads: usize) -> Result<Model> {
        if !files::stored(&JAMES) {
            bail!("Die Stimme James ist noch nicht geladen.");
        }
        let file = |name: &str| files::path(&JAMES, name);
        let config = read_json(&file("onnx/tts.json"))?;
        let indexer: Vec<i64> = read_json(&file("onnx/unicode_indexer.json"))?
            .as_array()
            .ok_or_else(|| anyhow!("unicode_indexer.json ist keine Liste"))?
            .iter()
            .map(|v| v.as_i64().unwrap_or(-1))
            .collect();
        let styles: Vec<(Value, f32)> = MIX
            .iter()
            .map(|(name, weight)| {
                Ok((
                    read_json(&file(&format!("voice_styles/{name}.json")))?,
                    *weight,
                ))
            })
            .collect::<Result<_>>()?;
        let number = |path: &[&str], default: f64| {
            path.iter()
                .try_fold(&config, |v, key| v.get(key))
                .and_then(Value::as_f64)
                .unwrap_or(default)
        };
        let compress = number(&["ttl", "chunk_compress_factor"], 6.0) as usize;
        Ok(Model {
            dp: session(&file("onnx/duration_predictor.onnx"), threads)?,
            encoder: session(&file("onnx/text_encoder.onnx"), threads)?,
            estimator: session(&file("onnx/vector_estimator.onnx"), threads)?,
            vocoder: session(&file("onnx/vocoder.onnx"), threads)?,
            indexer,
            sample_rate: number(&["ae", "sample_rate"], 44_100.0) as u32,
            chunk_size: number(&["ae", "base_chunk_size"], 512.0) as usize * compress,
            latent_dim: number(&["ttl", "latent_dim"], 24.0) as usize * compress,
            ttl: mix_profile(&styles, "style_ttl")?,
            dp_style: mix_profile(&styles, "style_dp")?,
        })
    }

    /// Zeichen-IDs (UTF-16-Einheiten wie im Fenster). Zeichen ohne ID fallen weg.
    fn ids(&self, text: &str) -> Vec<i64> {
        text.encode_utf16()
            .filter_map(|unit| self.indexer.get(unit as usize).copied())
            .filter(|id| *id >= 0)
            .collect()
    }

    /// Spricht einen aufbereiteten Abschnitt (`<de>…</de>`); liefert Mono-Samples.
    pub fn speak(&mut self, text: &str, speed: f32, fine: bool) -> Result<Vec<f32>> {
        self.speak_in(text, speed, if fine { FINE_STEPS } else { STEPS })
    }

    fn speak_in(&mut self, text: &str, speed: f32, steps: usize) -> Result<Vec<f32>> {
        if !speed.is_finite() || !(0.5..=2.0).contains(&speed) {
            bail!("Ungültiges Sprechtempo.");
        }
        let ids = self.ids(text);
        if ids.len() < 10 {
            bail!("Kein sprechbarer Text.");
        }
        let n = ids.len();
        let id_tensor = || Tensor::from_array(([1usize, n], ids.clone())).map_err(ort_err);
        let text_mask = || Tensor::from_array(([1usize, 1, n], vec![1.0f32; n])).map_err(ort_err);
        let style = |(dims, data): &(Vec<i64>, Vec<f32>)| {
            Tensor::from_array((dims.clone(), data.clone())).map_err(ort_err)
        };

        let seconds = {
            let outputs = self
                .dp
                .run(ort::inputs![
                    "text_ids" => id_tensor()?,
                    "style_dp" => style(&self.dp_style)?,
                    "text_mask" => text_mask()?,
                ])
                .map_err(ort_err)?;
            let (_, duration) = outputs
                .get("duration")
                .context("Supertonic lieferte keine Sprechdauer.")?
                .try_extract_tensor::<f32>()
                .map_err(ort_err)?;
            let seconds = duration.first().copied().unwrap_or(0.0) / speed;
            if !seconds.is_finite() || seconds > 60.0 {
                bail!("Supertonic meldete eine ungültige Sprechdauer.");
            }
            seconds.max(0.2)
        };
        let (emb_shape, emb) = {
            let outputs = self
                .encoder
                .run(ort::inputs![
                    "text_ids" => id_tensor()?,
                    "style_ttl" => style(&self.ttl)?,
                    "text_mask" => text_mask()?,
                ])
                .map_err(ort_err)?;
            let (shape, data) = outputs["text_emb"]
                .try_extract_tensor::<f32>()
                .map_err(ort_err)?;
            (shape.to_vec(), data.to_vec())
        };
        let rate = self.sample_rate as f32;
        let frames = (((seconds * rate).floor() as usize).div_ceil(self.chunk_size)).max(1);
        let mut latent = seeded_noise(self.latent_dim * frames);
        for step in 0..steps {
            let outputs = self
                .estimator
                .run(ort::inputs![
                    "noisy_latent" => Tensor::from_array(([1usize, self.latent_dim, frames], latent)).map_err(ort_err)?,
                    "text_emb" => Tensor::from_array((emb_shape.clone(), emb.clone())).map_err(ort_err)?,
                    "style_ttl" => style(&self.ttl)?,
                    "latent_mask" => Tensor::from_array(([1usize, 1, frames], vec![1.0f32; frames])).map_err(ort_err)?,
                    "text_mask" => text_mask()?,
                    "current_step" => Tensor::from_array(([1usize], vec![step as f32])).map_err(ort_err)?,
                    "total_step" => Tensor::from_array(([1usize], vec![steps as f32])).map_err(ort_err)?,
                ])
                .map_err(ort_err)?;
            let (_, data) = outputs["denoised_latent"]
                .try_extract_tensor::<f32>()
                .map_err(ort_err)?;
            latent = data.to_vec();
        }
        let outputs = self
            .vocoder
            .run(ort::inputs![
                "latent" => Tensor::from_array(([1usize, self.latent_dim, frames], latent)).map_err(ort_err)?,
            ])
            .map_err(ort_err)?;
        let (_, wav) = outputs["wav_tts"]
            .try_extract_tensor::<f32>()
            .map_err(ort_err)?;
        // Nur die vorhergesagte Sprechdauer behalten; dahinter liegt höchstens Rauschen.
        let keep =
            ((seconds * rate).ceil() as usize + (rate * 0.05).round() as usize).min(wav.len());
        Ok(wav[..keep].to_vec())
    }
}

/// Gleichbleibendes Startrauschen (wie im Fenster), damit derselbe Satz gleich klingt.
pub fn seeded_noise(length: usize) -> Vec<f32> {
    let mut state: u32 = 0x4a41_4d45;
    let mut next = || {
        state = state.wrapping_add(0x6d2b_79f5);
        let mut t = state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64) / 4_294_967_296.0
    };
    let mut out = vec![0.0f32; length];
    let mut i = 0;
    while i < length {
        let r = (-2.0 * next().max(1e-4).ln()).sqrt();
        let angle = 2.0 * std::f64::consts::PI * next();
        out[i] = (r * angle.cos()) as f32;
        if i + 1 < length {
            out[i + 1] = (r * angle.sin()) as f32;
        }
        i += 2;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_repeatable_and_roughly_normal() {
        let a = seeded_noise(10_000);
        assert_eq!(a, seeded_noise(10_000));
        let mean = a.iter().sum::<f32>() / a.len() as f32;
        let var = a.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / a.len() as f32;
        assert!(mean.abs() < 0.05, "mean {mean}");
        assert!((var - 1.0).abs() < 0.1, "var {var}");
    }

    #[test]
    fn profiles_mix_by_weight() {
        let a = serde_json::json!({"style_ttl": {"dims": [1, 2], "data": [[1.0, 3.0]]}});
        let b = serde_json::json!({"style_ttl": {"dims": [1, 2], "data": [[3.0, 5.0]]}});
        let (dims, data) = mix_profile(&[(a, 0.5), (b, 0.5)], "style_ttl").unwrap();
        assert_eq!(dims, vec![1, 2]);
        assert_eq!(data, vec![2.0, 4.0]);
    }

    /// Spricht mit den echten Modelldateien. Braucht die geladene Stimme James.
    #[test]
    #[ignore]
    fn speaks_with_real_model() {
        let mut model = Model::load(4).unwrap();
        let start = std::time::Instant::now();
        let wav = model
            .speak(
                "<de>Hallo, ich bin James. Wie kann ich helfen?</de>",
                BASE_SPEED,
                false,
            )
            .unwrap();
        let secs = wav.len() as f32 / model.sample_rate as f32;
        println!("{secs:.2} s Audio in {:?}", start.elapsed());
        assert!(secs > 1.0);
    }

    /// Wie nah kommen wenige Schritte an das fertig geformte Ergebnis (48 Schritte), und was kosten sie?
    /// Braucht die geladene Stimme James.
    #[test]
    #[ignore]
    fn steps_quality() {
        use rustfft::{num_complex::Complex, FftPlanner};
        let fft = FftPlanner::<f32>::new().plan_fft_forward(1024);
        let spectrum = |wav: &[f32]| -> Vec<f32> {
            wav.chunks_exact(1024)
                .flat_map(|frame| {
                    let mut buffer: Vec<Complex<f32>> = frame
                        .iter()
                        .enumerate()
                        .map(|(i, v)| {
                            let window =
                                0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / 1024.0).cos();
                            Complex::new(v * window, 0.0)
                        })
                        .collect();
                    fft.process(&mut buffer);
                    buffer[..512]
                        .iter()
                        .map(|c| 20.0 * c.norm().max(1e-2).log10())
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        let mut model = Model::load(4).unwrap();
        for text in [
            "<de>Morgen wird es in Wien sonnig, bei bis zu achtzehn Grad.</de>",
            "<de>Oh nein, das klingt anstrengend. Was war denn los?</de>",
        ] {
            let best = spectrum(&model.speak_in(text, BASE_SPEED, 48).unwrap());
            for steps in [5, 8, 10, 12, 16, 24] {
                let start = std::time::Instant::now();
                let wav = model.speak_in(text, BASE_SPEED, steps).unwrap();
                let took = start.elapsed().as_millis();
                let now = spectrum(&wav);
                let distance = now
                    .iter()
                    .zip(&best)
                    .map(|(a, b)| (a - b).abs())
                    .sum::<f32>()
                    / best.len() as f32;
                println!("{steps} Schritte: {took} ms, Abstand {distance:.2} dB");
            }
        }
    }

    /// Misst Laden und Sprechen mit verschieden vielen Threads. Braucht die geladene Stimme James.
    #[test]
    #[ignore]
    fn timing() {
        for threads in [4, 8, 12, 16] {
            let start = std::time::Instant::now();
            let mut model = Model::load(threads).unwrap();
            let load = start.elapsed();
            let mut times = Vec::new();
            for _ in 0..3 {
                let start = std::time::Instant::now();
                let wav = model
                    .speak(
                        "<de>Morgen wird es in Wien sonnig, bei bis zu achtzehn Grad.</de>",
                        BASE_SPEED,
                        false,
                    )
                    .unwrap();
                times.push(start.elapsed().as_millis());
                if times.len() == 1 {
                    println!("{:.2} s Audio", wav.len() as f32 / model.sample_rate as f32);
                }
            }
            println!("{threads} Threads: laden {load:?}, sprechen {times:?} ms");
        }
    }
}
