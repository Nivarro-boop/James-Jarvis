//! Spracherkennung nativ: Whisper (Base oder Small, 8-Bit) mit ONNX Runtime auf der CPU.
//! Ablauf wie bei Whisper: 30-Sekunden-Fenster als Log-Mel-Spektrogramm, Encoder, dann der Decoder
//! Token für Token (gierig) mit Zwischenspeicher. Sprache fest Deutsch, ohne Zeitmarken.

use super::files::{self, ModelFiles};
use super::supertonic::{ort_err, session};
use anyhow::{anyhow, bail, Context, Result};
use ort::session::{Session, SessionInputValue};
use ort::value::{DynValue, Tensor};
use rustfft::{num_complex::Complex, FftPlanner};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashMap;

pub const SAMPLE_RATE: usize = 16_000;
const N_FFT: usize = 400;
const HOP: usize = 160;
const N_MELS: usize = 80;
const WINDOW_SAMPLES: usize = SAMPLE_RATE * 30;
const FRAMES: usize = WINDOW_SAMPLES / HOP;

/// Mel-Filterbank wie librosa (Slaney-Skala und -Normierung), 80 × 201.
fn mel_filters() -> Vec<Vec<f32>> {
    let f_sp = 200.0 / 3.0;
    let min_log_hz = 1000.0;
    let min_log_mel = min_log_hz / f_sp;
    let logstep = (6.4f64).ln() / 27.0;
    let hz_to_mel = |f: f64| {
        if f < min_log_hz {
            f / f_sp
        } else {
            min_log_mel + (f / min_log_hz).ln() / logstep
        }
    };
    let mel_to_hz = |m: f64| {
        if m < min_log_mel {
            m * f_sp
        } else {
            min_log_hz * ((m - min_log_mel) * logstep).exp()
        }
    };
    let (low, high) = (hz_to_mel(0.0), hz_to_mel(SAMPLE_RATE as f64 / 2.0));
    let mel_f: Vec<f64> = (0..N_MELS + 2)
        .map(|i| mel_to_hz(low + (high - low) * i as f64 / (N_MELS + 1) as f64))
        .collect();
    let bins = N_FFT / 2 + 1;
    let fft_freqs: Vec<f64> = (0..bins)
        .map(|k| k as f64 * SAMPLE_RATE as f64 / N_FFT as f64)
        .collect();
    (0..N_MELS)
        .map(|i| {
            let enorm = 2.0 / (mel_f[i + 2] - mel_f[i]);
            fft_freqs
                .iter()
                .map(|f| {
                    let lower = (f - mel_f[i]) / (mel_f[i + 1] - mel_f[i]);
                    let upper = (mel_f[i + 2] - f) / (mel_f[i + 2] - mel_f[i + 1]);
                    (lower.min(upper).max(0.0) * enorm) as f32
                })
                .collect()
        })
        .collect()
}

/// Log-Mel-Spektrogramm eines 30-Sekunden-Fensters: [80 × 3000], wie Whispers Merkmalsextraktion.
pub fn log_mel(audio: &[f32]) -> Vec<f32> {
    let n = audio.len().min(WINDOW_SAMPLES);
    let half = N_FFT / 2;
    // Das Modell erwartet immer 3000 Rahmen. Hinter dem letzten überlappenden
    // Fenster ist nur Stille, deren logarithmische Energie bereits feststeht.
    let frames = (n + half).div_ceil(HOP).min(FRAMES);
    let mut signal = vec![0.0; (frames - 1) * HOP + N_FFT];
    signal[half..half + n].copy_from_slice(&audio[..n]);
    // Am 30-Sekunden-Fenster spiegeln, nicht am Ende einer kürzeren Aufnahme.
    for i in 0..half {
        signal[half - i - 1] = signal[half + i + 1];
    }
    for i in half + WINDOW_SAMPLES..signal.len() {
        signal[i] = signal[2 * (half + WINDOW_SAMPLES - 1) - i];
    }
    let window: Vec<f32> = (0..N_FFT)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N_FFT as f32).cos())
        .collect();
    // Nur die tatsächlich belegten Frequenzbereiche der Dreiecksfilter multiplizieren.
    static FILTERS: std::sync::LazyLock<Vec<(usize, Vec<f32>)>> = std::sync::LazyLock::new(|| {
        mel_filters()
            .into_iter()
            .map(|weights| {
                let start = weights.iter().position(|&w| w > 0.0).unwrap();
                let end = weights.iter().rposition(|&w| w > 0.0).unwrap();
                (start, weights[start..=end].to_vec())
            })
            .collect()
    });
    let fft = FftPlanner::<f32>::new().plan_fft_forward(N_FFT);
    let bins = N_FFT / 2 + 1;
    let mut mel = vec![1e-10f32.log10(); N_MELS * FRAMES];
    let mut buffer = vec![Complex::new(0.0f32, 0.0); N_FFT];
    let mut power = vec![0.0f32; bins];
    let mut scratch = vec![Complex::default(); fft.get_inplace_scratch_len()];
    for frame in 0..frames {
        let start = frame * HOP;
        for i in 0..N_FFT {
            buffer[i] = Complex::new(signal[start + i] * window[i], 0.0);
        }
        fft.process_with_scratch(&mut buffer, &mut scratch);
        for k in 0..bins {
            power[k] = buffer[k].norm_sqr();
        }
        for (m, (first, filter)) in FILTERS.iter().enumerate() {
            let energy: f32 = filter
                .iter()
                .zip(&power[*first..])
                .map(|(w, p)| w * p)
                .sum();
            mel[m * FRAMES + frame] = energy.max(1e-10).log10();
        }
    }
    let max = mel.iter().cloned().fold(f32::MIN, f32::max);
    mel.iter_mut()
        .for_each(|v| *v = ((*v).max(max - 8.0) + 4.0) / 4.0);
    mel
}

/// Token-Text zurück in Bytes (Byte-BPE wie GPT-2).
fn byte_decoder() -> HashMap<char, u8> {
    let mut bytes: Vec<u32> = (b'!' as u32..=b'~' as u32)
        .chain(0xA1..=0xAC)
        .chain(0xAE..=0xFF)
        .collect();
    let mut chars = bytes.clone();
    let mut extra = 0;
    for b in 0..256u32 {
        if !bytes.contains(&b) {
            bytes.push(b);
            chars.push(256 + extra);
            extra += 1;
        }
    }
    bytes
        .iter()
        .zip(chars)
        .filter_map(|(b, c)| char::from_u32(c).map(|c| (c, *b as u8)))
        .collect()
}

pub struct Model {
    encoder: Session,
    decoder: Session,
    tokens: Vec<String>,
    bytes: HashMap<char, u8>,
    prompt: Vec<i64>,
    eos: i64,
    /// Erstes Sondertoken; alles ab hier (Sprachen, Zeitmarken) wird nie erzeugt.
    first_special: usize,
    suppress: Vec<usize>,
    begin_suppress: Vec<usize>,
    layers: usize,
    heads: usize,
    head_dim: usize,
}

fn read_json(model: &ModelFiles, file: &str) -> Result<Value> {
    let path = files::path(model, file);
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("{} lesen", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

fn id_list(config: &Value, key: &str) -> Vec<usize> {
    config
        .get(key)
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_u64())
                .map(|v| v as usize)
                .collect()
        })
        .unwrap_or_default()
}

impl Model {
    pub fn load(model: &ModelFiles, threads: usize) -> Result<Model> {
        if !files::stored(model) {
            bail!("Die Spracherkennung ist noch nicht geladen.");
        }
        let generation = read_json(model, "generation_config.json")?;
        let id = |path: &[&str]| {
            path.iter()
                .try_fold(&generation, |v, key| v.get(key))
                .and_then(Value::as_i64)
                .ok_or_else(|| anyhow!("generation_config.json ohne {}", path.join(".")))
        };
        let prompt = vec![
            id(&["decoder_start_token_id"])?,
            id(&["lang_to_id", "<|de|>"])?,
            id(&["task_to_id", "transcribe"])?,
            id(&["no_timestamps_token_id"])?,
        ];
        let eos = id(&["eos_token_id"])?;
        let mut tokens: Vec<String> = Vec::new();
        let mut put = |text: &str, id: u64| {
            let id = id as usize;
            if tokens.len() <= id {
                tokens.resize(id + 1, String::new());
            }
            tokens[id] = text.to_string();
        };
        for file in ["vocab.json", "added_tokens.json"] {
            if let Some(map) = read_json(model, file)?.as_object() {
                for (text, id) in map {
                    if let Some(id) = id.as_u64() {
                        put(text, id);
                    }
                }
            }
        }
        let encoder = session(
            &files::path(model, "onnx/encoder_model_quantized.onnx"),
            threads,
        )?;
        let decoder = session(
            &files::path(model, "onnx/decoder_model_merged_quantized.onnx"),
            threads,
        )?;
        let past: Vec<&ort::value::Outlet> = decoder
            .inputs()
            .iter()
            .filter(|i| {
                i.name().starts_with("past_key_values.") && i.name().ends_with(".decoder.key")
            })
            .collect();
        let layers = past.len();
        if layers == 0 {
            bail!("Unbekanntes Whisper-Modell (kein Zwischenspeicher).");
        }
        let shape: Vec<i64> = past[0]
            .dtype()
            .tensor_shape()
            .map(|s| s.to_vec())
            .unwrap_or_default();
        let dim = |i: usize, default: usize| {
            shape
                .get(i)
                .filter(|v| **v > 0)
                .map(|v| *v as usize)
                .unwrap_or(default)
        };
        // Breite des Modells aus dem Encoder (Base 512, Small 768); Whisper rechnet mit 64 je Kopf.
        let width = encoder
            .outputs()
            .iter()
            .find(|o| o.name() == "last_hidden_state")
            .and_then(|o| o.dtype().tensor_shape().map(|s| s.to_vec()))
            .and_then(|s| s.last().copied())
            .filter(|v| *v > 0)
            .map(|v| v as usize)
            .unwrap_or(512);
        Ok(Model {
            encoder,
            decoder,
            tokens,
            bytes: byte_decoder(),
            first_special: eos as usize + 1,
            eos,
            prompt,
            suppress: id_list(&generation, "suppress_tokens"),
            begin_suppress: id_list(&generation, "begin_suppress_tokens"),
            layers,
            heads: dim(1, width / 64),
            head_dim: dim(3, 64),
        })
    }

    fn text(&self, ids: &[i64]) -> String {
        let mut bytes = Vec::new();
        for id in ids {
            if let Some(token) = self.tokens.get(*id as usize) {
                if token.starts_with("<|") {
                    continue;
                }
                bytes.extend(token.chars().filter_map(|c| self.bytes.get(&c)));
            }
        }
        String::from_utf8_lossy(&bytes).trim().to_string()
    }

    /// Erkennt 16-kHz-Mono-Audio (höchstens 30 Sekunden werden gelesen).
    pub fn recognize(&mut self, audio: &[f32]) -> Result<String> {
        let seconds = audio.len() as f32 / SAMPLE_RATE as f32;
        if seconds < 0.2 {
            return Ok(String::new());
        }
        let features =
            Tensor::from_array(([1usize, N_MELS, FRAMES], log_mel(audio))).map_err(ort_err)?;
        let hidden: DynValue = {
            let mut outputs = self
                .encoder
                .run(ort::inputs!["input_features" => features])
                .map_err(ort_err)?;
            outputs
                .remove("last_hidden_state")
                .ok_or_else(|| anyhow!("Whisper-Encoder ohne Ausgabe"))?
        };
        let max_new = ((seconds.min(30.0) * 12.0) as usize + 16).min(220);
        let mut ids = self.prompt.clone();
        let mut generated: Vec<i64> = Vec::new();
        let mut decoder_kv: Vec<DynValue> = Vec::new();
        let mut encoder_kv: Vec<DynValue> = Vec::new();
        for step in 0..max_new {
            let first = step == 0;
            let input: Vec<i64> = if first {
                ids.clone()
            } else {
                vec![*ids.last().unwrap()]
            };
            let len = input.len();
            let mut inputs: Vec<(Cow<'_, str>, SessionInputValue<'_>)> = vec![
                (
                    "input_ids".into(),
                    Tensor::from_array(([1usize, len], input))
                        .map_err(ort_err)?
                        .into(),
                ),
                ("encoder_hidden_states".into(), (&hidden).into()),
                (
                    "use_cache_branch".into(),
                    Tensor::from_array(([1usize], vec![!first]))
                        .map_err(ort_err)?
                        .into(),
                ),
            ];
            let empty = || {
                Tensor::from_array(([1usize, self.heads, 0, self.head_dim], Vec::<f32>::new()))
                    .map_err(ort_err)
            };
            let mut previous = std::mem::take(&mut decoder_kv).into_iter();
            for layer in 0..self.layers {
                for part in ["key", "value"] {
                    let decoder: SessionInputValue = match previous.next() {
                        Some(value) => value.into(),
                        None => empty()?.into(),
                    };
                    inputs.push((
                        format!("past_key_values.{layer}.decoder.{part}").into(),
                        decoder,
                    ));
                    let index = layer * 2 + usize::from(part == "value");
                    let encoder: SessionInputValue = match encoder_kv.get(index) {
                        Some(value) => value.into(),
                        None => empty()?.into(),
                    };
                    inputs.push((
                        format!("past_key_values.{layer}.encoder.{part}").into(),
                        encoder,
                    ));
                }
            }
            let mut outputs = self.decoder.run(inputs).map_err(ort_err)?;
            let next = {
                let (shape, logits) = outputs["logits"]
                    .try_extract_tensor::<f32>()
                    .map_err(ort_err)?;
                let vocab = *shape.last().ok_or_else(|| anyhow!("Whisper ohne Logits"))? as usize;
                let last = &logits[logits.len() - vocab..];
                let mut best = (self.eos as usize, f32::MIN);
                for (token, score) in last.iter().enumerate().take(self.first_special.min(vocab)) {
                    if self.suppress.contains(&token)
                        || (first && self.begin_suppress.contains(&token))
                    {
                        continue;
                    }
                    if *score > best.1 {
                        best = (token, *score);
                    }
                }
                best.0 as i64
            };
            for layer in 0..self.layers {
                for part in ["key", "value"] {
                    let value = outputs
                        .remove(format!("present.{layer}.decoder.{part}"))
                        .ok_or_else(|| anyhow!("Whisper-Decoder ohne Zwischenspeicher"))?;
                    decoder_kv.push(value);
                }
            }
            if first {
                for layer in 0..self.layers {
                    for part in ["key", "value"] {
                        let value = outputs
                            .remove(format!("present.{layer}.encoder.{part}"))
                            .ok_or_else(|| {
                                anyhow!("Whisper-Decoder ohne Encoder-Zwischenspeicher")
                            })?;
                        encoder_kv.push(value);
                    }
                }
            }
            drop(outputs);
            if next == self.eos {
                break;
            }
            ids.push(next);
            generated.push(next);
            // Schleifen abbrechen: dasselbe Token immer wieder ist kein Text mehr.
            if generated.len() >= 12 && generated[generated.len() - 12..].iter().all(|t| *t == next)
            {
                break;
            }
        }
        Ok(self.text(&generated))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mel_filters_match_librosa_shape_and_norm() {
        let filters = mel_filters();
        assert_eq!(filters.len(), 80);
        assert_eq!(filters[0].len(), 201);
        // Jeder Filter hat Gewicht, und das Maximum liegt in der Größenordnung von librosa (~0.02–0.03).
        for filter in &filters {
            let max = filter.iter().cloned().fold(0.0f32, f32::max);
            assert!(max > 0.0 && max < 0.05, "max {max}");
        }
    }

    #[test]
    fn log_mel_has_whisper_layout_and_range() {
        let audio: Vec<f32> = (0..SAMPLE_RATE)
            .map(|i| {
                (i as f32 * 440.0 * 2.0 * std::f32::consts::PI / SAMPLE_RATE as f32).sin() * 0.3
            })
            .collect();
        let mel = log_mel(&audio);
        assert_eq!(mel.len(), 80 * 3000);
        let max = mel.iter().cloned().fold(f32::MIN, f32::max);
        let min = mel.iter().cloned().fold(f32::MAX, f32::min);
        assert!(max < 3.0, "max {max}");
        assert!((max - min - 2.0).abs() < 1e-3, "range {}", max - min);
    }

    #[test]
    fn short_audio_matches_explicit_padding() {
        let mut audio = vec![0.0; 121];
        assert!(log_mel(&[]).iter().all(|&v| v == -1.5));
        audio[1] = 0.75;
        audio[120] = -0.5;
        let short = log_mel(&audio);
        audio.resize(WINDOW_SAMPLES, 0.0);
        assert_eq!(short, log_mel(&audio));
        audio[WINDOW_SAMPLES - 1] = 0.9;
        let full = log_mel(&audio);
        assert_ne!(short, full);
        audio.push(1.0);
        assert_eq!(full, log_mel(&audio));
    }

    #[test]
    fn byte_level_tokens_decode_umlauts() {
        let decoder = byte_decoder();
        // „ä“ ist UTF-8 C3 A4 und steht im Vokabular als „Ã¤“.
        let text: Vec<u8> = "Ã¤"
            .chars()
            .filter_map(|c| decoder.get(&c).copied())
            .collect();
        assert_eq!(String::from_utf8(text).unwrap(), "ä");
        let space: Vec<u8> = "Ġ"
            .chars()
            .filter_map(|c| decoder.get(&c).copied())
            .collect();
        assert_eq!(space, b" ");
    }

    /// Erkennt mit dem echten Modell eine Windows-Stimme. Braucht Whisper und eine Windows-Stimme.
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn recognizes_windows_voice() {
        // Satz und Wörter, die das beste Modell sicher erkennen muss.
        let sentences = [
            ("Wie wird das Wetter morgen in Wien?", &["wetter"][..]),
            ("Wie geht's dir, James?", &["geht", "dir"][..]),
            (
                "Hey James, mach das Licht im Wohnzimmer an.",
                &["licht"][..],
            ),
            (
                "Erinnere mich morgen um acht an den Zahnarzt.",
                &["zahnarzt"][..],
            ),
        ];
        let audio: Vec<_> = sentences
            .iter()
            .map(|(sentence, _)| {
                let wav = super::super::windows_tts::synthesize(sentence, "", "", 1.0).unwrap();
                let pcm = super::super::audio::decode(wav).unwrap();
                super::super::audio::resample_mono(&pcm, SAMPLE_RATE as u32)
            })
            .collect();
        for files in [&files::WHISPER, &files::WHISPER_SMALL] {
            if !files::stored(files) {
                println!("{} fehlt", files.name);
                continue;
            }
            let start = std::time::Instant::now();
            let mut model = Model::load(files, 4).unwrap();
            println!("{} geladen in {:?}", files.name, start.elapsed());
            for ((sentence, words), mono) in sentences.iter().zip(&audio) {
                let start = std::time::Instant::now();
                let text = model.recognize(mono).unwrap();
                println!("  {sentence:?} -> {text:?} in {:?}", start.elapsed());
                // Base versteht Deutsch schwächer; nur der erste Satz muss dort sitzen.
                if files.name == files::WHISPER_SMALL.name || words == &["wetter"] {
                    let lower = text.to_lowercase();
                    assert!(words.iter().all(|word| lower.contains(word)), "{text}");
                }
            }
        }
    }

    /// Misst Laden und Erkennen mit verschieden vielen Threads. Braucht Whisper und eine Windows-Stimme.
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn timing() {
        let clip = |text: &str| {
            let wav = super::super::windows_tts::synthesize(text, "", "", 1.0).unwrap();
            let pcm = super::super::audio::decode(wav).unwrap();
            super::super::audio::resample_mono(&pcm, SAMPLE_RATE as u32)
        };
        let short = clip("Wie wird das Wetter morgen in Wien?");
        let long = clip("Erinnere mich morgen um acht an den Zahnarzt, schreib danach eine E-Mail an Anna und sag ihr, dass ich erst am Nachmittag Zeit habe.");
        for files in [&files::WHISPER, &files::WHISPER_SMALL] {
            for threads in [4, 8, 12, 16] {
                let start = std::time::Instant::now();
                let mut model = Model::load(files, threads).unwrap();
                let load = start.elapsed();
                let mut times = Vec::new();
                for audio in [&short, &short, &short, &long, &long] {
                    let start = std::time::Instant::now();
                    model.recognize(audio).unwrap();
                    times.push(start.elapsed().as_millis());
                }
                let start = std::time::Instant::now();
                let mel = log_mel(&short);
                let mel_time = start.elapsed();
                let features = Tensor::from_array(([1usize, N_MELS, FRAMES], mel)).unwrap();
                let start = std::time::Instant::now();
                model
                    .encoder
                    .run(ort::inputs!["input_features" => features])
                    .unwrap();
                println!("{} {threads} Threads: laden {load:?}, kurz/kurz/kurz/lang/lang {times:?} ms, Mel {mel_time:?}, Encoder {:?}", files.name, start.elapsed());
            }
        }
    }
}
