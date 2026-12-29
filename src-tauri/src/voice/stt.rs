//! Native Spracherkennung für die Oberfläche: Whisper (Small, sonst Base) über ONNX Runtime im Rust-Kern.
//! Rund zehnmal schneller als dieselbe Erkennung im WebView (WebAssembly) und ohne eigenen Worker.
//! Das Modell bleibt geladen, solange James im Hintergrund zuhört; sonst wird es nach drei Minuten frei.

use super::files::{self, ModelFiles, WHISPER, WHISPER_SMALL};
use super::threads;
use super::whisper::Model;
use anyhow::{bail, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Nach so langer Ruhe gibt James das Modell frei (außer beim Zuhören im Hintergrund).
const IDLE: Duration = Duration::from_secs(180);
/// Hört James auf „Hey James“, bleibt auch das genaue Modell länger: Der nächste Befehl kommt oft erst nach Minuten.
const IDLE_LISTENING: Duration = Duration::from_secs(15 * 60);
/// Längste Aufnahme: 30 Sekunden, mit etwas Spielraum.
const MAX_SAMPLES: usize = super::whisper::SAMPLE_RATE * 31;

struct Loaded {
    model: Model,
    files: &'static ModelFiles,
    used: Instant,
}

/// Welche Erkennung gebraucht wird.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Die genaueste vorhandene (Small, sonst Base): für Befehle und Diktate.
    Best,
    /// Die leichteste (Base, etwa ein Viertel der Rechenzeit von Small): für das Warten auf „Hey James“.
    Quick,
}

fn slot() -> &'static Mutex<Option<Loaded>> {
    static SLOT: OnceLock<Mutex<Option<Loaded>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// Zweiter Platz für Base, wenn Small das genaueste Modell ist.
fn quick_slot() -> &'static Mutex<Option<Loaded>> {
    static SLOT: OnceLock<Mutex<Option<Loaded>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// Modell und Platz für `kind`. Ist Base ohnehin das genaueste Modell, teilen sich beide den Platz.
fn choose(kind: Kind) -> Option<(&'static ModelFiles, &'static Mutex<Option<Loaded>>)> {
    let best = best()?;
    Some(
        match quick_files(kind, best.name, files::stored(&WHISPER)) {
            Some(quick) => (quick, quick_slot()),
            None => (best, slot()),
        },
    )
}

/// Base als eigenes, leichtes Modell, wenn `kind` Quick ist, Small das beste ist und Base vorliegt.
fn quick_files(kind: Kind, best: &str, base_stored: bool) -> Option<&'static ModelFiles> {
    (kind == Kind::Quick && best != WHISPER.name && base_stored).then_some(&WHISPER)
}

static KEEP: AtomicBool = AtomicBool::new(false);
static DOWNLOADING: AtomicBool = AtomicBool::new(false);
/// Small ließ sich in diesem Start nicht laden (beschädigt oder zu wenig Speicher): Base nehmen.
static SMALL_BROKEN: AtomicBool = AtomicBool::new(false);

/// Das beste vorhandene Modell: Small (versteht Deutsch viel besser), sonst Base.
fn best() -> Option<&'static ModelFiles> {
    let small = !SMALL_BROKEN.load(Ordering::SeqCst);
    [&WHISPER_SMALL, &WHISPER]
        .into_iter()
        .filter(|model| small || model.name != WHISPER_SMALL.name)
        .find(|model| files::stored(model))
}

/// Fehlende Base-Dateien samt der Adresse, unter der die Weboberfläche sie zwischengespeichert hat.
pub fn missing() -> Vec<(String, String)> {
    if best().is_some() {
        return Vec::new();
    }
    files::missing(&WHISPER)
}

/// Übernimmt eine Datei aus dem Zwischenspeicher der Weboberfläche (kein erneuter Download).
pub fn import(file: &str, bytes: &[u8]) -> Result<bool> {
    files::import(&WHISPER, file, bytes)
}

/// Sorgt für ein nutzbares Modell (notfalls Base, rund 77 MB) und lädt Small im Hintergrund nach.
pub async fn prepare() -> Result<()> {
    if best().is_none() {
        files::download(&WHISPER, |_| {}).await?;
    }
    if !files::stored(&WHISPER_SMALL) && !DOWNLOADING.swap(true, Ordering::SeqCst) {
        crate::runtime::spawn(async move {
            match files::download(&WHISPER_SMALL, |_| {}).await {
                // Hört James gerade zu, gleich das bessere Modell laden.
                // Small lädt erst beim nächsten Befehl; beim Warten auf „Hey James“ reicht Base.
                Ok(()) => {}
                Err(error) => eprintln!("Whisper Small konnte nicht geladen werden: {error:#}"),
            }
            DOWNLOADING.store(false, Ordering::SeqCst);
        });
    }
    Ok(())
}

pub fn ready() -> bool {
    best().is_some()
}

fn with_model<T>(kind: Kind, work: impl FnOnce(&mut Model) -> Result<T>) -> Result<T> {
    let Some((_, place)) = choose(kind) else {
        bail!("Die Spracherkennung ist noch nicht geladen.");
    };
    let mut slot = place
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    loop {
        let Some((files, _)) = choose(kind) else {
            bail!("Die Spracherkennung ist noch nicht geladen.");
        };
        if slot
            .as_ref()
            .is_some_and(|loaded| loaded.files.name == files.name)
        {
            break;
        }
        // Ist inzwischen Small da, ersetzt es das geladene Base-Modell – aber erst, wenn es lädt.
        match Model::load(files, threads()) {
            Ok(model) => {
                *slot = Some(Loaded {
                    model,
                    files,
                    used: Instant::now(),
                });
                break;
            }
            Err(error) if files.name == WHISPER_SMALL.name => {
                eprintln!("Whisper Small lässt sich nicht laden, James nimmt Base: {error:#}");
                SMALL_BROKEN.store(true, Ordering::SeqCst);
            }
            Err(error) => return Err(error),
        }
    }
    let loaded = slot.as_mut().expect("eben geladen");
    loaded.used = Instant::now();
    let result = work(&mut loaded.model);
    loaded.used = Instant::now();
    result
}

/// Erkennt 16-kHz-Mono-Audio. Blockiert: nur über `spawn_blocking` aufrufen.
pub fn recognize(audio: &[f32], kind: Kind) -> Result<String> {
    if audio.len() > MAX_SAMPLES {
        bail!("Die Aufnahme ist länger als 30 Sekunden.");
    }
    let _computing = crate::priority::prompt();
    with_model(kind, |model| model.recognize(audio))
}

/// Beim Zuhören im Hintergrund: das leichte Modell sofort laden und geladen lassen. Blockiert beim Laden.
/// Das genaue Modell lädt erst beim ersten Befehl und geht nach längerer Ruhe wieder.
pub fn keep(on: bool) -> Result<()> {
    KEEP.store(on, Ordering::SeqCst);
    if on && ready() {
        with_model(Kind::Quick, |_| Ok(()))?;
    }
    Ok(())
}

/// Lädt das genaue Modell vor, während die Aufnahme noch läuft. Blockiert beim Laden.
pub fn warm() -> Result<()> {
    let _computing = crate::priority::prompt();
    with_model(Kind::Best, |_| Ok(()))
}

/// Gibt Modelle frei, die lange nicht gebraucht wurden. Läuft einmal pro Minute.
/// Beim Zuhören im Hintergrund bleibt das Modell für „Hey James“ immer, das genaue eine Weile
/// (nicht bei `saving`, dem sparsamsten Speichermodus).
pub fn release_when_idle(saving: bool) {
    let keep = KEEP.load(Ordering::SeqCst);
    let idle = if keep && !saving {
        IDLE_LISTENING
    } else {
        IDLE
    };
    for place in [slot(), quick_slot()] {
        let Ok(mut slot) = place.try_lock() else {
            continue;
        };
        let held = slot.as_ref().is_some_and(|loaded| {
            keep && choose(Kind::Quick).is_some_and(|(files, _)| files.name == loaded.files.name)
        });
        if !held
            && slot
                .as_ref()
                .is_some_and(|loaded| loaded.used.elapsed() > idle)
        {
            *slot = None;
        }
    }
}

/// PCM als Base64 (32-Bit-Gleitkomma, Little Endian), wie die Oberfläche es schickt.
pub fn decode_pcm(base64: &str) -> Result<Vec<f32>> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(base64)?;
    let (samples, rest) = bytes.as_chunks::<4>();
    if !rest.is_empty() {
        bail!("Ungültige Audiodaten.");
    }
    Ok(samples
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .filter(|sample| sample.is_finite())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_round_trips_and_rejects_broken_data() {
        use base64::Engine as _;
        let samples = [0.0f32, 0.5, -1.0, 0.25];
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        assert_eq!(decode_pcm(&encoded).unwrap(), samples);
        assert!(decode_pcm("AAA=").is_err());
        assert!(decode_pcm("kein base64!").is_err());
    }

    #[test]
    fn too_long_recordings_are_refused_before_loading() {
        let audio = vec![0.0; MAX_SAMPLES + 1];
        assert!(recognize(&audio, Kind::Best)
            .unwrap_err()
            .to_string()
            .contains("30 Sekunden"));
    }

    #[test]
    fn quick_uses_base_only_beside_small() {
        assert_eq!(
            quick_files(Kind::Quick, WHISPER_SMALL.name, true).map(|f| f.name),
            Some(WHISPER.name)
        );
        // Ohne Base-Dateien oder mit Base als bestem Modell: ein gemeinsamer Platz.
        assert!(quick_files(Kind::Quick, WHISPER_SMALL.name, false).is_none());
        assert!(quick_files(Kind::Quick, WHISPER.name, true).is_none());
        assert!(quick_files(Kind::Best, WHISPER_SMALL.name, true).is_none());
    }

    #[test]
    fn threads_leave_room_for_the_rest() {
        assert!((1..=12).contains(&threads()));
    }
}
