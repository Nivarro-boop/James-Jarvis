//! Modelldateien der eingebauten Engine: auflisten, von Hugging Face laden, komprimieren, löschen.
//! Alles liegt in `models_dir()`; große Modelle bestehen aus mehreren Teilen (`-00001-of-00003.gguf`).

use super::{loaded, models_dir, unload, valid_file_name, Loaded};
use crate::models_hub::{self, Pulling, SystemInfo};
use crate::network::ResponseExt;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// Ein Modell auf diesem PC. Bei mehrteiligen Modellen steht hier der erste Teil.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct EngineFile {
    pub file: String,
    pub size: u64,
    /// Variante aus dem Dateinamen, z. B. `Q4_K_M`; leer, wenn unbekannt.
    pub quant: String,
    /// Bei mehrteiligen Modellen: fehlen noch Teile?
    pub incomplete: bool,
}

/// Stand der eingebauten Engine für das Modelle-Fenster.
#[derive(Clone, Debug, Serialize)]
pub struct EngineState {
    pub files: Vec<EngineFile>,
    pub loaded: Option<Loaded>,
    pub pulling: Option<Pulling>,
    pub system: SystemInfo,
    /// Rechnet die Engine auf der Grafikkarte? Das gilt nur, wenn ein passendes Gerät gefunden
    /// wurde; sonst rechnet sie auf dem Prozessor.
    pub gpu: bool,
    pub folder: String,
}

static SPLIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(.+)-(\d{5})-of-(\d{5})\.gguf$").unwrap());

/// Ohne Lebenszeichen von Hugging Face so lange warten, dann abbrechen.
const SILENCE: Duration = Duration::from_secs(60);

/// GGUF-Dateien im Ordner, als Modelle zusammengefasst (Teile großer Modelle zählen als eines).
pub fn list_in(dir: &Path) -> Vec<EngineFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut single = Vec::new();
    // Präfix → (Teile gesamt, gefundene Teile, Größe, Name des ersten Teils)
    let mut split: BTreeMap<String, (u32, u32, u64, String)> = BTreeMap::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !valid_file_name(&name) || models_hub::is_extra(&name) {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if let Some(found) = SPLIT.captures(&name) {
            let total: u32 = found[3].parse().unwrap_or(0);
            let group = split
                .entry(format!("{}-of-{}", &found[1], &found[3]))
                .or_insert((total, 0, 0, String::new()));
            group.1 += 1;
            group.2 += size;
            if &found[2] == "00001" {
                group.3 = name;
            }
        } else {
            single.push(EngineFile {
                quant: models_hub::quant_of(&name).unwrap_or_default(),
                file: name,
                size,
                incomplete: false,
            });
        }
    }
    single.extend(split.into_values().filter(|group| !group.3.is_empty()).map(
        |(total, parts, size, file)| EngineFile {
            quant: models_hub::quant_of(&file).unwrap_or_default(),
            incomplete: parts < total,
            file,
            size,
        },
    ));
    single.sort_by_key(|f| f.file.to_lowercase());
    single
}

/// Alle Dateien eines Modells: bei mehrteiligen Modellen jeder Teil, sonst die Datei selbst.
pub(super) fn parts_of(dir: &Path, file: &str) -> Vec<PathBuf> {
    match SPLIT.captures(file) {
        Some(found) => {
            let total: u32 = found[3].parse().unwrap_or(0);
            (1..=total)
                .map(|n| dir.join(format!("{}-{n:05}-of-{}.gguf", &found[1], &found[3])))
                .collect()
        }
        None => vec![dir.join(file)],
    }
}

pub fn state() -> EngineState {
    let dir = models_dir();
    let mut system = models_hub::system_info();
    let _ = std::fs::create_dir_all(&dir);
    system.disk_free = models_hub::free_space(&dir);
    EngineState {
        files: list_in(&dir),
        loaded: loaded(),
        pulling: models_hub::pulling(),
        system,
        gpu: super::gpu_available(),
        folder: dir.to_string_lossy().into_owned(),
    }
}

/// Gibt das Modell frei und wartet kurz darauf; Windows löscht keine Datei, die noch offen ist.
async fn release(file: &str) {
    if loaded().is_some_and(|l| l.file == file) {
        unload();
        for _ in 0..50 {
            if loaded().is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

/// Löscht ein Modell (alle Teile).
pub async fn delete(file: &str) -> Result<(), String> {
    if !valid_file_name(file) {
        return Err("Ungültiger Dateiname.".into());
    }
    release(file).await;
    let mut removed = false;
    for path in parts_of(&models_dir(), file) {
        match std::fs::remove_file(&path) {
            Ok(()) => removed = true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                return Err(
                    "Das Modell ist noch in Benutzung. Bitte gleich nochmal versuchen.".into(),
                )
            }
        }
    }
    if removed {
        Ok(())
    } else {
        Err("Dieses Modell ist nicht (mehr) auf diesem PC.".into())
    }
}

/// Dateien einer Variante aus der Dateiliste des Repos, in Reihenfolge der Teile.
pub fn files_for(tree: &Value, quant: &str) -> Vec<(String, u64)> {
    let mut found: Vec<(String, u64)> = tree
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["type"] == "file")
        .filter_map(|entry| {
            let path = entry["path"].as_str()?;
            let name = models_hub::file_name(path);
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".gguf") || models_hub::is_extra(name) {
                return None;
            }
            let matches = match models_hub::quant_of(path) {
                Some(q) => q.eq_ignore_ascii_case(quant),
                None => quant.is_empty(),
            };
            let size = entry["lfs"]["size"]
                .as_u64()
                .or(entry["size"].as_u64())
                .unwrap_or(0);
            matches.then(|| (path.to_string(), size))
        })
        .collect();
    found.sort();
    found
}

/// Lädt eine Variante eines GGUF-Repos von Hugging Face in den Modell-Ordner.
/// Gibt den Dateinamen zurück, mit dem James das Modell startet (bei Teilen: der erste).
pub async fn download(
    http: &reqwest::Client,
    repo: &str,
    quant: &str,
    progress: impl Fn(f32),
) -> Result<String, String> {
    if !models_hub::valid_repo(repo) || quant.len() > 40 {
        return Err("Ungültiger Modellname.".into());
    }
    let label = if quant.is_empty() {
        repo.to_string()
    } else {
        format!("{repo}:{quant}")
    };
    let _slot = models_hub::claim(&label, "pull")?;
    let response = http
        .get(format!("{}/{repo}/tree/main", models_hub::HF_API))
        .query(&[("recursive", "true")])
        .send()
        .await
        .map_err(models_hub::offline)?;
    match response.status().as_u16() {
        200..=299 => {}
        401 | 403 | 404 => {
            return Err("Dieses Modell gibt es nicht (mehr) oder es ist privat.".into())
        }
        code => return Err(format!("Hugging Face meldet HTTP {code}.")),
    }
    let tree = response.bounded_json().await.map_err(|e| e.to_string())?;
    let files = files_for(&tree, quant);
    let first = files
        .first()
        .map(|(path, _)| models_hub::file_name(path).to_string())
        .ok_or("Diese Variante gibt es in dem Modell nicht.")?;
    if files
        .iter()
        .any(|(path, _)| !valid_file_name(models_hub::file_name(path)))
    {
        return Err("Die Dateinamen dieses Modells werden nicht unterstützt.".into());
    }
    let dir = models_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Ordner für Modelle fehlt: {e}"))?;
    let total: u64 = files.iter().map(|(_, size)| size).sum();
    let free = models_hub::free_space(&dir);
    if free > 0 && total + (1 << 30) > free {
        return Err("Auf der Festplatte ist zu wenig Platz für dieses Modell.".into());
    }
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|e| e.to_string())?;
    let mut done: u64 = 0;
    let mut last = Instant::now() - models_hub::PROGRESS_EVERY;
    for (path, size) in &files {
        let target = dir.join(models_hub::file_name(path));
        if target
            .metadata()
            .is_ok_and(|m| m.len() == *size && *size > 0)
        {
            done += size;
            continue;
        }
        let url = format!("https://huggingface.co/{repo}/resolve/main/{path}");
        let mut response = client.get(url).send().await.map_err(models_hub::offline)?;
        if !response.status().is_success() {
            return Err(format!(
                "Hugging Face meldet HTTP {} beim Laden.",
                response.status().as_u16()
            ));
        }
        let partial = target.with_extension("gguf.part");
        let mut out = tokio::fs::File::create(&partial)
            .await
            .map_err(|e| format!("Die Datei konnte nicht angelegt werden: {e}"))?;
        let mut written: u64 = 0;
        loop {
            if models_hub::cancel_requested() {
                drop(out);
                let _ = tokio::fs::remove_file(&partial).await;
                return Err(models_hub::CANCELLED.into());
            }
            let chunk = match tokio::time::timeout(SILENCE, response.chunk()).await {
                Err(_) | Ok(Err(_)) => {
                    drop(out);
                    let _ = tokio::fs::remove_file(&partial).await;
                    return Err(
                        "Die Verbindung zu Hugging Face ist abgebrochen. Bitte erneut versuchen."
                            .into(),
                    );
                }
                Ok(Ok(None)) => break,
                Ok(Ok(Some(chunk))) => chunk,
            };
            if let Err(e) = out.write_all(&chunk).await {
                drop(out);
                let _ = tokio::fs::remove_file(&partial).await;
                return Err(format!("Die Datei konnte nicht gespeichert werden: {e}"));
            }
            written += chunk.len() as u64;
            let part = if total > 0 {
                ((done + written) as f64 / total as f64).min(1.0) as f32
            } else {
                0.0
            };
            models_hub::set_progress(part);
            if last.elapsed() >= models_hub::PROGRESS_EVERY {
                last = Instant::now();
                progress(part);
            }
        }
        out.flush().await.map_err(|e| e.to_string())?;
        drop(out);
        if *size > 0 && written != *size {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err("Der Download ist unvollständig. Bitte erneut versuchen.".into());
        }
        tokio::fs::rename(&partial, &target)
            .await
            .map_err(|e| format!("Die Datei konnte nicht gespeichert werden: {e}"))?;
        done += written;
    }
    progress(1.0);
    Ok(first)
}

/// Ziele beim Komprimieren: Name im Dateinamen und llama.cpp-Dateityp.
/// Der Cast bleibt: Unter Linux und macOS sind C-Enums `u32`, unter Windows `i32`.
#[allow(clippy::unnecessary_cast)]
const TARGETS: [(&str, i32); 2] = [
    ("Q8_0", llama_cpp_sys_2::LLAMA_FTYPE_MOSTLY_Q8_0 as i32),
    ("Q4_K_M", llama_cpp_sys_2::LLAMA_FTYPE_MOSTLY_Q4_K_M as i32),
];

/// Name der komprimierten Datei: `Chat-4B-F16.gguf` wird `Chat-4B-Q4_K_M.gguf`.
pub fn compressed_file(file: &str, quant: &str) -> Option<String> {
    let stem = file.strip_suffix(".gguf")?;
    let source = models_hub::quant_of(file)?;
    if !matches!(
        source.to_ascii_uppercase().as_str(),
        "F16" | "BF16" | "F32" | "FP16" | "FP32"
    ) || SPLIT.is_match(file)
    {
        return None;
    }
    let base = stem.get(..stem.len().checked_sub(source.len())?)?;
    let base = base.trim_end_matches(['-', '_', '.']);
    let name = format!("{base}-{quant}.gguf");
    valid_file_name(&name).then_some(name)
}

/// Legt eine kleinere Fassung eines ungepackten Modells (F16, BF16, F32) an.
pub async fn compress(file: &str, quant: &str) -> Result<String, String> {
    let ftype = TARGETS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(quant))
        .map(|(_, ftype)| *ftype)
        .ok_or("Unbekannte Stufe.")?;
    if !valid_file_name(file) {
        return Err("Ungültiger Dateiname.".into());
    }
    let target_quant = TARGETS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(quant))
        .map(|(name, _)| *name)
        .unwrap_or(quant);
    let out_name = compressed_file(file, target_quant)
        .ok_or("Komprimieren geht nur bei einteiligen Modellen in F16, BF16 oder F32.")?;
    let dir = models_dir();
    let input = dir.join(file);
    let output = dir.join(&out_name);
    if !input.is_file() {
        return Err("Dieses Modell ist nicht (mehr) auf diesem PC.".into());
    }
    if output.exists() {
        return Err(format!("„{out_name}“ gibt es schon."));
    }
    let _slot = models_hub::claim(file, "compress")?;
    let partial = output.with_extension("gguf.part");
    let (from, to) = (input.clone(), partial.clone());
    let code = tokio::task::spawn_blocking(move || quantize(&from, &to, ftype))
        .await
        .map_err(|e| e.to_string())??;
    if code != 0 {
        let _ = std::fs::remove_file(&partial);
        return Err("Komprimieren ist fehlgeschlagen. Ist genug Platz auf der Festplatte?".into());
    }
    std::fs::rename(&partial, &output).map_err(|e| e.to_string())?;
    Ok(out_name)
}

fn quantize(input: &Path, output: &Path, ftype: i32) -> Result<u32, String> {
    use std::ffi::CString;
    let path = |p: &Path| {
        CString::new(p.to_string_lossy().into_owned()).map_err(|_| "Ungültiger Pfad.".to_string())
    };
    let (input, output) = (path(input)?, path(output)?);
    super::backend()?;
    // SAFETY: Die Zeiger zeigen auf CStrings und Parameter, die bis zum Ende des Aufrufs leben.
    unsafe {
        let mut params = llama_cpp_sys_2::llama_model_quantize_default_params();
        params.ftype = ftype as llama_cpp_sys_2::llama_ftype;
        params.nthread = super::threads();
        Ok(llama_cpp_sys_2::llama_model_quantize(
            input.as_ptr(),
            output.as_ptr(),
            &params,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lists_models_and_groups_parts() {
        let dir = std::env::temp_dir().join(format!("james-engine-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Qwen3.5-2B-Q4_K_M.gguf"), [0u8; 10]).unwrap();
        std::fs::write(dir.join("Big-Q4_K_M-00001-of-00002.gguf"), [0u8; 5]).unwrap();
        std::fs::write(dir.join("Big-Q4_K_M-00002-of-00002.gguf"), [0u8; 7]).unwrap();
        std::fs::write(dir.join("Half-Q8_0-00001-of-00003.gguf"), [0u8; 1]).unwrap();
        std::fs::write(dir.join("mmproj-F16.gguf"), [0u8; 3]).unwrap();
        std::fs::write(dir.join("Loading-Q4_K_M.gguf.part"), [0u8; 3]).unwrap();
        let files = list_in(&dir);
        let names: Vec<&str> = files.iter().map(|f| f.file.as_str()).collect();
        assert_eq!(
            names,
            [
                "Big-Q4_K_M-00001-of-00002.gguf",
                "Half-Q8_0-00001-of-00003.gguf",
                "Qwen3.5-2B-Q4_K_M.gguf"
            ]
        );
        assert_eq!(files[0].size, 12);
        assert!(!files[0].incomplete);
        assert!(files[1].incomplete);
        assert_eq!(files[2].quant, "Q4_K_M");
        assert_eq!(
            parts_of(&dir, "Big-Q4_K_M-00001-of-00002.gguf"),
            [
                dir.join("Big-Q4_K_M-00001-of-00002.gguf"),
                dir.join("Big-Q4_K_M-00002-of-00002.gguf")
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn picks_the_files_of_one_variant() {
        let tree = json!([
            {"type": "file", "path": "Qwen3.5-2B-Q4_K_M.gguf", "lfs": {"size": 1280835840u64}},
            {"type": "file", "path": "Qwen3.5-2B-Q8_0.gguf", "size": 5},
            {"type": "file", "path": "mmproj-F16.gguf", "size": 5},
            {"type": "file", "path": "Q4_K_M/Big-Q4_K_M-00002-of-00002.gguf", "size": 2},
            {"type": "file", "path": "Q4_K_M/Big-Q4_K_M-00001-of-00002.gguf", "size": 1},
            {"type": "directory", "path": "Q4_K_M"}
        ]);
        assert_eq!(
            files_for(&tree, "q4_k_m"),
            [
                ("Q4_K_M/Big-Q4_K_M-00001-of-00002.gguf".to_string(), 1),
                ("Q4_K_M/Big-Q4_K_M-00002-of-00002.gguf".to_string(), 2),
                ("Qwen3.5-2B-Q4_K_M.gguf".to_string(), 1280835840)
            ]
        );
        assert!(files_for(&tree, "Q2_K").is_empty());
    }

    #[test]
    fn names_compressed_files() {
        assert_eq!(
            compressed_file("Chat-4B-F16.gguf", "Q4_K_M").as_deref(),
            Some("Chat-4B-Q4_K_M.gguf")
        );
        assert_eq!(
            compressed_file("gemma-bf16.gguf", "Q8_0").as_deref(),
            Some("gemma-Q8_0.gguf")
        );
        assert_eq!(compressed_file("Chat-4B-Q4_K_M.gguf", "Q8_0"), None);
        assert_eq!(compressed_file("Big-F16-00001-of-00002.gguf", "Q8_0"), None);
    }
}
