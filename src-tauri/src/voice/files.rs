//! Modelldateien der nativen Stimme: feste Versionen von Hugging Face, gespeichert unter
//! `%LOCALAPPDATA%\James\voice\<modell>`. Jede Datei hat eine bekannte Größe; eine unvollständige
//! oder fremde Datei wird nicht benutzt.

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;

pub struct ModelFiles {
    pub name: &'static str,
    pub repo: &'static str,
    pub revision: &'static str,
    /// Pfad im Repository und erwartete Größe in Bytes.
    pub files: &'static [(&'static str, u64)],
    /// Wo die Weboberfläche dieselben Dateien früher abgelegt hat (Cache-Name und Revision in der URL).
    pub web_cache: (&'static str, &'static str),
}

/// Eigene Stimme „James“: Supertonic 3 (Supertone, OpenRAIL-M) und die drei Grundstimmen der Mischung.
pub const JAMES: ModelFiles = ModelFiles {
    name: "james",
    repo: "Supertone/supertonic-3",
    revision: "3cadd1ee6394adea1bd021217a0e650ede09a323",
    files: &[
        ("onnx/tts.json", 8_253),
        ("onnx/unicode_indexer.json", 277_676),
        ("onnx/duration_predictor.onnx", 3_700_147),
        ("onnx/text_encoder.onnx", 36_416_150),
        ("onnx/vector_estimator.onnx", 256_534_781),
        ("onnx/vocoder.onnx", 101_424_195),
        ("voice_styles/M4.json", 291_522),
        ("voice_styles/M1.json", 291_748),
        ("voice_styles/M5.json", 291_469),
    ],
    web_cache: (
        "james-eigene-stimme",
        "3cadd1ee6394adea1bd021217a0e650ede09a323",
    ),
};

/// Spracherkennung: Whisper Base, 8-Bit (dieselben Dateien wie früher im Fenster).
pub const WHISPER: ModelFiles = ModelFiles {
    name: "whisper",
    repo: "onnx-community/whisper-base",
    revision: "27a07b4b52b3a4c5886134bb4320e93e1a4bbc7c",
    files: &[
        ("onnx/encoder_model_quantized.onnx", 23_201_314),
        ("onnx/decoder_model_merged_quantized.onnx", 53_693_315),
        ("vocab.json", 1_036_584),
        ("added_tokens.json", 34_604),
        ("generation_config.json", 3_832),
    ],
    web_cache: ("transformers-cache", "main"),
};

/// Genauere Spracherkennung: Whisper Small, 8-Bit (rund 250 MB). Versteht Deutsch deutlich besser als Base;
/// James lädt es im Hintergrund und erkennt bis dahin mit Base.
pub const WHISPER_SMALL: ModelFiles = ModelFiles {
    name: "whisper-small",
    repo: "onnx-community/whisper-small",
    revision: "36050c46d777d46dc4b5f43f6d90574fc38f8732",
    files: &[
        ("onnx/encoder_model_quantized.onnx", 92_326_160),
        ("onnx/decoder_model_merged_quantized.onnx", 156_750_845),
        ("vocab.json", 1_036_584),
        ("added_tokens.json", 34_604),
        ("generation_config.json", 3_893),
    ],
    web_cache: ("transformers-cache", "main"),
};

pub fn model(name: &str) -> Result<&'static ModelFiles> {
    match name {
        "james" => Ok(&JAMES),
        "whisper" => Ok(&WHISPER),
        "whisper-small" => Ok(&WHISPER_SMALL),
        _ => bail!("Unbekanntes Stimmmodell: {name}"),
    }
}

pub fn dir(model: &ModelFiles) -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("James")
        .join("voice")
        .join(model.name)
}

pub fn path(model: &ModelFiles, file: &str) -> PathBuf {
    dir(model).join(file)
}

fn size(model: &ModelFiles, file: &str) -> Option<u64> {
    model
        .files
        .iter()
        .find(|(name, _)| *name == file)
        .map(|(_, size)| *size)
}

fn present(model: &ModelFiles, file: &str, expected: u64) -> bool {
    std::fs::metadata(path(model, file)).is_ok_and(|meta| meta.len() == expected)
}

pub fn stored(model: &ModelFiles) -> bool {
    model
        .files
        .iter()
        .all(|(file, size)| present(model, file, *size))
}

/// Dateien, die noch fehlen, samt der URLs, unter denen die Weboberfläche sie zwischengespeichert hat.
pub fn missing(model: &ModelFiles) -> Vec<(String, String)> {
    let (_, revision) = model.web_cache;
    model
        .files
        .iter()
        .filter(|(file, size)| !present(model, file, *size))
        .map(|(file, _)| {
            (
                file.to_string(),
                format!(
                    "https://huggingface.co/{}/resolve/{revision}/{file}",
                    model.repo
                ),
            )
        })
        .collect()
}

fn write_atomic(target: &PathBuf, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let part = target.with_extension("part");
    {
        use std::io::Write as _;
        let mut out = std::fs::File::create(&part)?;
        out.write_all(bytes)?;
        // Erst auf der Platte, dann umbenennen: Sonst kann nach einem Absturz eine Datei mit
        // richtiger Größe, aber ohne Inhalt liegen bleiben, die James für vollständig hält.
        out.sync_all()?;
    }
    std::fs::rename(&part, target)?;
    Ok(())
}

/// Übernimmt eine Datei aus dem Zwischenspeicher der Weboberfläche, wenn Name und Größe stimmen.
pub fn import(model: &ModelFiles, file: &str, bytes: &[u8]) -> Result<bool> {
    let Some(expected) = size(model, file) else {
        bail!("Diese Datei gehört nicht zum Stimmmodell.");
    };
    if bytes.len() as u64 != expected {
        return Ok(false);
    }
    write_atomic(&path(model, file), bytes)?;
    Ok(true)
}

/// Wie `import`, aber in Stücken für sehr große Dateien. `offset` ist die Stelle des Stücks in der Datei;
/// ein Stück am Anfang beginnt neu. `true`, sobald die Datei vollständig ist.
pub fn import_part(model: &ModelFiles, file: &str, offset: u64, bytes: &[u8]) -> Result<bool> {
    let Some(expected) = size(model, file) else {
        bail!("Diese Datei gehört nicht zum Stimmmodell.");
    };
    append(&path(model, file), expected, offset, bytes)
}

fn append(target: &std::path::Path, expected: u64, offset: u64, bytes: &[u8]) -> Result<bool> {
    use std::io::Write as _;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let part = target.with_extension("import");
    let mut out = if offset == 0 {
        std::fs::File::create(&part)?
    } else {
        std::fs::OpenOptions::new().append(true).open(&part)?
    };
    let end = offset + bytes.len() as u64;
    if out.metadata()?.len() != offset || end > expected {
        drop(out);
        let _ = std::fs::remove_file(&part);
        bail!("Die zwischengespeicherte Stimmdatei passt nicht.");
    }
    out.write_all(bytes)?;
    if end < expected {
        return Ok(false);
    }
    out.sync_all()?;
    drop(out);
    std::fs::rename(&part, target)?;
    Ok(true)
}

pub fn remove(model: &ModelFiles) -> Result<()> {
    let dir = dir(model);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).context("Stimmdateien löschen")?;
    }
    Ok(())
}

/// Ohne neue Daten so lange bricht ein Download ab. Eine feste Gesamtzeit gibt es nicht:
/// Auf langsamen Leitungen dauern 250 MB eben länger.
const SILENCE: std::time::Duration = std::time::Duration::from_secs(60);

/// Eigener Client: Hugging Face leitet Modelldateien auf sein CDN weiter (HTTP 302), und der
/// gemeinsame Client von James folgt absichtlich keiner Weiterleitung und bricht nach 120 s ab.
fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent("James (lokaler Assistent)")
        .connect_timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(5))
        .https_only(true)
        .build()?)
}

/// Lädt alle fehlenden Dateien. `progress` erhält 0 bis 1 über alle Dateien.
pub async fn download(model: &ModelFiles, progress: impl Fn(f32)) -> Result<()> {
    let total: u64 = model.files.iter().map(|(_, size)| size).sum();
    let mut done: u64 = model
        .files
        .iter()
        .filter(|(file, size)| present(model, file, *size))
        .map(|(_, size)| size)
        .sum();
    progress(done as f32 / total as f32);
    if done == total {
        return Ok(());
    }
    let folder = dir(model);
    tokio::fs::create_dir_all(&folder).await?;
    let free = crate::models_hub::free_space(&folder);
    if free > 0 && total - done + (256 << 20) > free {
        bail!("Auf der Festplatte ist zu wenig Platz für das Sprachmodell.");
    }
    let http = client()?;
    for (file, expected) in model.files {
        if present(model, file, *expected) {
            continue;
        }
        let url = format!(
            "https://huggingface.co/{}/resolve/{}/{file}",
            model.repo, model.revision
        );
        let target = path(model, file);
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let part = target.with_extension("part");
        let result = fetch(&http, &url, file, &part, *expected, |loaded| {
            progress(((done + loaded) as f32 / total as f32).min(1.0))
        })
        .await;
        if let Err(error) = result {
            // Kein halber Rest bleibt liegen.
            let _ = tokio::fs::remove_file(&part).await;
            return Err(error);
        }
        tokio::fs::rename(&part, &target).await?;
        done += expected;
        progress(done as f32 / total as f32);
    }
    Ok(())
}

/// Eine Datei nach `part`; prüft die Größe und schreibt sie fest auf die Platte.
async fn fetch(
    http: &reqwest::Client,
    url: &str,
    file: &str,
    part: &std::path::Path,
    expected: u64,
    progress: impl Fn(u64),
) -> Result<()> {
    let response = http
        .get(url)
        .send()
        .await
        .with_context(|| format!("{file} laden"))?;
    if !response.status().is_success() {
        bail!(
            "Download von {file} fehlgeschlagen (HTTP {}).",
            response.status().as_u16()
        );
    }
    let mut out = tokio::fs::File::create(part).await?;
    let mut stream = response.bytes_stream();
    let mut loaded: u64 = 0;
    let mut last = std::time::Instant::now();
    loop {
        let chunk = match tokio::time::timeout(SILENCE, stream.next()).await {
            Err(_) => bail!("Download von {file} abgebrochen: keine Daten mehr."),
            Ok(None) => break,
            Ok(Some(chunk)) => {
                chunk.map_err(|e| anyhow!("Download von {file} abgebrochen: {e}"))?
            }
        };
        loaded += chunk.len() as u64;
        if loaded > expected {
            bail!("{file} ist größer als erwartet.");
        }
        out.write_all(&chunk).await?;
        if last.elapsed().as_millis() > 150 {
            last = std::time::Instant::now();
            progress(loaded);
        }
    }
    out.flush().await?;
    out.sync_all().await?;
    drop(out);
    if loaded != expected {
        bail!("{file} ist unvollständig ({loaded} von {expected} Bytes).");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_models_list_their_files() {
        assert_eq!(model("james").unwrap().name, "james");
        assert_eq!(model("whisper").unwrap().name, "whisper");
        assert!(model("anders").is_err());
        assert!(JAMES.files.iter().any(|(f, _)| *f == "onnx/vocoder.onnx"));
    }

    #[test]
    fn import_rejects_foreign_or_wrong_size_files() {
        assert!(import(&WHISPER, "../secrets.bin", b"x").is_err());
        assert!(!import(&WHISPER, "generation_config.json", b"zu kurz").unwrap());
        assert!(import_part(&JAMES, "../secrets.bin", 0, b"x").is_err());
    }

    #[test]
    fn parts_are_joined_and_gaps_refused() {
        let dir = std::env::temp_dir().join(format!("james-teile-{}", std::process::id()));
        let target = dir.join("modell.onnx");
        assert!(!append(&target, 6, 0, b"abc").unwrap());
        assert!(!target.exists());
        assert!(append(&target, 6, 3, b"def").unwrap());
        assert_eq!(std::fs::read(&target).unwrap(), b"abcdef");
        // Lücke und Überlänge brechen ab, die fertige Datei bleibt.
        assert!(!append(&target, 6, 0, b"abc").unwrap());
        assert!(append(&target, 6, 4, b"ef").is_err());
        assert!(append(&target, 6, 0, b"abcdefg").is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"abcdef");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
