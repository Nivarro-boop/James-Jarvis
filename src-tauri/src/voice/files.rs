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

pub fn model(name: &str) -> Result<&'static ModelFiles> {
    match name {
        "james" => Ok(&JAMES),
        "whisper" => Ok(&WHISPER),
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
    std::fs::write(&part, bytes)?;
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

pub fn remove(model: &ModelFiles) -> Result<()> {
    let dir = dir(model);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).context("Stimmdateien löschen")?;
    }
    Ok(())
}

/// Lädt alle fehlenden Dateien. `progress` erhält 0 bis 1 über alle Dateien.
pub async fn download(
    http: &reqwest::Client,
    model: &ModelFiles,
    progress: impl Fn(f32),
) -> Result<()> {
    let total: u64 = model.files.iter().map(|(_, size)| size).sum();
    let mut done: u64 = model
        .files
        .iter()
        .filter(|(file, size)| present(model, file, *size))
        .map(|(_, size)| size)
        .sum();
    progress(done as f32 / total as f32);
    for (file, expected) in model.files {
        if present(model, file, *expected) {
            continue;
        }
        let url = format!(
            "https://huggingface.co/{}/resolve/{}/{file}",
            model.repo, model.revision
        );
        let response = http
            .get(&url)
            .send()
            .await
            .with_context(|| format!("{file} laden"))?;
        if !response.status().is_success() {
            bail!(
                "Download von {file} fehlgeschlagen (HTTP {}).",
                response.status().as_u16()
            );
        }
        let target = path(model, file);
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let part = target.with_extension("part");
        let mut out = tokio::fs::File::create(&part).await?;
        let mut stream = response.bytes_stream();
        let mut loaded: u64 = 0;
        let mut last = std::time::Instant::now();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| anyhow!("Download von {file} abgebrochen: {e}"))?;
            out.write_all(&chunk).await?;
            loaded += chunk.len() as u64;
            if last.elapsed().as_millis() > 150 {
                last = std::time::Instant::now();
                progress(((done + loaded) as f32 / total as f32).min(1.0));
            }
        }
        out.flush().await?;
        drop(out);
        if loaded != *expected {
            let _ = tokio::fs::remove_file(&part).await;
            bail!("{file} ist unvollständig ({loaded} von {expected} Bytes).");
        }
        tokio::fs::rename(&part, &target).await?;
        done += expected;
        progress(done as f32 / total as f32);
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
    }
}
