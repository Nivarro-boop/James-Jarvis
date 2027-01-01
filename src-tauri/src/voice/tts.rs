//! Native Stimme „James“ für die Oberfläche: Supertonic über ONNX Runtime im Rust-Kern statt WebAssembly im Fenster.
//! Die Oberfläche bereitet den Text auf und schickt ihn in Abschnitten; hier entstehen nur die Audiodaten.
//! Nach einer Pause wird das Modell frei; es lädt in rund einer Sekunde neu.

use super::files::{self, JAMES};
use super::supertonic::{Model, BASE_SPEED};
use anyhow::{bail, Result};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Nach so langer Ruhe gibt James die Stimme frei; im Modus „Extra sparsam“ schon früher.
const IDLE: Duration = Duration::from_secs(180);
const IDLE_SAVING: Duration = Duration::from_secs(60);
/// Mehr Threads sprechen nicht schneller (gemessen mit 4 bis 16: immer rund eine Sekunde für 3,9 Sekunden Ton).
const MAX_THREADS: usize = 4;
/// Längster Abschnitt (Bytes). Die Oberfläche teilt schon bei 180 Zeichen.
const MAX_TEXT: usize = 2_000;

struct Loaded {
    model: Model,
    used: Instant,
}

fn slot() -> MutexGuard<'static, Option<Loaded>> {
    static SLOT: OnceLock<Mutex<Option<Loaded>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn missing() -> Vec<(String, String)> {
    files::missing(&JAMES)
}

/// Übernimmt eine Datei aus dem Zwischenspeicher der Weboberfläche, Stück für Stück.
/// `true`, sobald sie vollständig ist.
pub fn import(file: &str, offset: u64, bytes: &[u8]) -> Result<bool> {
    files::import_part(&JAMES, file, offset, bytes)
}

pub async fn download(progress: impl Fn(f32)) -> Result<()> {
    // Zwei Downloads zugleich würden in dieselben Teildateien schreiben.
    static ONE: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    let _one = ONE.get_or_init(|| tokio::sync::Mutex::new(())).lock().await;
    files::download(&JAMES, progress).await
}

/// Lädt das Modell bei Bedarf. `true` = es war noch nicht geladen.
fn ensure(slot: &mut Option<Loaded>) -> Result<bool> {
    if let Some(loaded) = slot {
        loaded.used = Instant::now();
        return Ok(false);
    }
    *slot = Some(Loaded {
        model: Model::load(super::threads().min(MAX_THREADS))?,
        used: Instant::now(),
    });
    Ok(true)
}

/// Spricht einen aufbereiteten Abschnitt (`<de>…</de>`). Liefert die Abtastrate (u32) und danach die
/// Mono-Samples (f32), alles Little Endian. Blockiert: nur über `spawn_blocking` aufrufen.
pub fn speak(text: &str, speed: f32, fine: bool) -> Result<Vec<u8>> {
    if text.len() > MAX_TEXT {
        bail!("Der Sprachabschnitt ist zu lang.");
    }
    let mut slot = slot();
    let _computing = crate::priority::prompt();
    ensure(&mut slot)?;
    let loaded = slot.as_mut().expect("eben geladen");
    let samples = loaded.model.speak(text, speed, fine)?;
    loaded.used = Instant::now();
    Ok(pack(loaded.model.sample_rate, &samples))
}

fn pack(rate: u32, samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + samples.len() * 4);
    out.extend_from_slice(&rate.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Lädt die Stimme vor und rechnet einmal einen kurzen Satz, damit die erste Antwort nicht wartet.
pub fn warm() -> Result<()> {
    let mut slot = slot();
    let _computing = crate::priority::prompt();
    if ensure(&mut slot)? {
        let loaded = slot.as_mut().expect("eben geladen");
        loaded.model.speak("<de>Hallo.</de>", BASE_SPEED, false)?;
    }
    Ok(())
}

pub fn remove() -> Result<()> {
    let mut slot = slot();
    *slot = None;
    files::remove(&JAMES)
}

/// Gibt die Stimme nach einer Pause frei. Läuft einmal pro Minute.
pub fn release_when_idle(saving: bool) {
    let idle = if saving { IDLE_SAVING } else { IDLE };
    let mut slot = slot();
    if slot
        .as_ref()
        .is_some_and(|loaded| loaded.used.elapsed() > idle)
    {
        *slot = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_starts_with_the_sample_rate() {
        let bytes = pack(44_100, &[0.5, -1.0]);
        assert_eq!(bytes[..4], 44_100u32.to_le_bytes());
        assert_eq!(bytes[4..8], 0.5f32.to_le_bytes());
        assert_eq!(bytes.len(), 12);
    }

    #[test]
    fn too_long_passages_are_refused_before_loading() {
        let error = speak(&"a".repeat(MAX_TEXT + 1), 1.0, false).unwrap_err();
        assert!(error.to_string().contains("zu lang"));
    }

    /// Erster Satz nach dem Start und nach dem Vorladen. Braucht die geladene Stimme James.
    #[test]
    #[ignore]
    fn first_sentence_timing() {
        let text = "<de>Morgen wird es in Wien sonnig, bei bis zu achtzehn Grad.</de>";
        for warmed in [false, true] {
            *slot() = None;
            if warmed {
                warm().unwrap();
            }
            let start = Instant::now();
            let audio = speak(text, BASE_SPEED, false).unwrap();
            println!(
                "vorgeladen: {warmed}, {:.1} s Audio in {:?}",
                (audio.len() - 4) as f32 / 4.0 / 44_100.0,
                start.elapsed()
            );
        }
    }
}
