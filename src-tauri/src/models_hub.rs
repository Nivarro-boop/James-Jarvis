//! Modell-Katalog: Sprachmodelle auf Hugging Face suchen und mit Ollama laden, auflisten und löschen.
//!
//! Ollama lädt GGUF-Dateien direkt von Hugging Face (`hf.co/{autor}/{repo}:{variante}`).
//! James zeigt dazu die Größe jeder Variante; die Oberfläche schätzt, ob sie auf diesen PC passt.

use crate::local_llm::{self, OLLAMA_PORT};
use crate::network::ResponseExt;
use futures_util::StreamExt;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub(crate) const HF_API: &str = "https://huggingface.co/api/models";
/// Höchstens so viele Treffer je Suche.
const SEARCH_LIMIT: usize = 60;
/// Ohne Lebenszeichen von Ollama gilt ein Download als hängen geblieben.
const PULL_SILENCE: Duration = Duration::from_secs(15 * 60);
/// So oft meldet ein laufender Download höchstens seinen Fortschritt.
pub(crate) const PROGRESS_EVERY: Duration = Duration::from_millis(300);
pub(crate) const CANCELLED: &str = "Download abgebrochen.";

/// Aufgaben, die Ollama nicht als Chatmodell ausführt.
const NOT_CHAT: &[&str] = &[
    "feature-extraction",
    "sentence-similarity",
    "text-ranking",
    "text-to-speech",
    "text-to-audio",
    "automatic-speech-recognition",
    "audio-to-audio",
    "audio-classification",
    "text-to-image",
    "image-to-image",
    "text-to-video",
    "image-to-video",
    "image-classification",
    "object-detection",
    "image-segmentation",
    "depth-estimation",
    "zero-shot-image-classification",
    "token-classification",
    "fill-mask",
    "unconditional-image-generation",
    "image-to-3d",
    "text-to-3d",
];

/// Ein Treffer der Suche.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct HubModel {
    pub id: String,
    pub downloads: u64,
    pub likes: u64,
    /// Letzte Änderung als YYYY-MM-DD.
    pub updated: String,
    /// Zugang nur nach Freigabe auf Hugging Face.
    pub gated: bool,
    pub task: String,
}

/// Eine ladbare Variante (Quantisierung) eines Modells.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct HubVariant {
    /// z. B. `Q4_K_M`; leer = die einzige Datei ohne erkennbare Variante.
    pub quant: String,
    /// Größe aller Teile in Bytes.
    pub size: u64,
    pub parts: u32,
    /// Name für Ollama: `hf.co/{repo}:{quant}`.
    pub model: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct HubDetails {
    pub id: String,
    pub gated: bool,
    pub license: String,
    pub task: String,
    pub variants: Vec<HubVariant>,
}

/// Ein Modell, das Ollama schon auf diesem PC hat.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Installed {
    pub name: String,
    pub size: u64,
    /// Zuletzt geändert als YYYY-MM-DD.
    pub modified: String,
    pub family: String,
    pub params: String,
    pub quant: String,
    /// Chatmodell; Einbettungsmodelle können nicht antworten.
    pub chat: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Pulling {
    pub model: String,
    pub progress: f32,
    /// pull = Download, compress = Komprimieren.
    pub kind: &'static str,
}

/// Was der PC für lokale Modelle hergibt (Bytes; 0 = unbekannt).
#[derive(Serialize, Debug, Clone, Default, PartialEq)]
pub struct SystemInfo {
    /// Größter Grafikspeicher einer Grafikkarte.
    pub vram: u64,
    pub ram: u64,
    /// Freier Platz dort, wo Ollama Modelle ablegt.
    pub disk_free: u64,
}

#[derive(Serialize, Debug, Clone)]
pub struct OllamaState {
    /// Ollama ist installiert oder antwortet.
    pub installed: bool,
    pub running: bool,
    pub models: Vec<Installed>,
    pub pulling: Option<Pulling>,
    pub system: SystemInfo,
}

/// Sortierung der Suche, wie die Hugging-Face-API sie nennt.
pub fn sort_key(sort: &str) -> Option<&'static str> {
    Some(match sort {
        "" | "trending" => "trendingScore",
        "downloads" => "downloads",
        "likes" => "likes",
        "updated" => "lastModified",
        _ => return None,
    })
}

/// Suchbegriff als eine Zeile; höchstens 100 Zeichen.
pub fn clean_query(query: &str) -> Result<String, String> {
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if query.chars().count() > 100 || query.chars().any(char::is_control) {
        return Err("Der Suchbegriff ist zu lang oder ungültig.".into());
    }
    Ok(query)
}

/// `autor/name` wie auf Hugging Face; nichts, was einen Pfad verlassen könnte.
pub fn valid_repo(id: &str) -> bool {
    let mut parts = id.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    [owner, name].iter().all(|part| {
        !part.is_empty()
            && part.len() <= 96
            && !part.starts_with(['.', '-'])
            && !part.contains("..")
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    })
}

fn is_gated(value: &Value) -> bool {
    match value {
        Value::Bool(gated) => *gated,
        Value::String(mode) => !mode.is_empty() && mode != "false",
        _ => false,
    }
}

pub(crate) fn offline(_: reqwest::Error) -> String {
    "Hugging Face ist nicht erreichbar. Bitte Internetverbindung prüfen.".into()
}

/// Treffer der Suche; Modelle für Bilder, Audio oder Einbettungen fallen weg.
pub fn parse_search(body: &Value) -> Vec<HubModel> {
    body.as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let id = row["id"].as_str()?;
            let task = row["pipeline_tag"].as_str().unwrap_or("");
            if !valid_repo(id)
                || NOT_CHAT.contains(&task)
                || id.to_ascii_lowercase().contains("embed")
            {
                return None;
            }
            Some(HubModel {
                id: id.to_string(),
                downloads: row["downloads"].as_u64().unwrap_or(0),
                likes: row["likes"].as_u64().unwrap_or(0),
                updated: row["lastModified"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(10)
                    .collect(),
                gated: is_gated(&row["gated"]),
                task: task.to_string(),
            })
        })
        .collect()
}

/// Sucht GGUF-Modelle, die Ollama laden kann.
pub async fn search(
    http: &reqwest::Client,
    query: &str,
    sort: &str,
) -> Result<Vec<HubModel>, String> {
    let query = clean_query(query)?;
    let sort = sort_key(sort).ok_or("Unbekannte Sortierung.")?;
    let mut params: Vec<(&str, String)> = vec![
        ("filter", "gguf".into()),
        ("sort", sort.into()),
        ("direction", "-1".into()),
        ("limit", SEARCH_LIMIT.to_string()),
    ];
    for field in [
        "downloads",
        "likes",
        "gated",
        "pipeline_tag",
        "lastModified",
    ] {
        params.push(("expand[]", field.into()));
    }
    if !query.is_empty() {
        params.push(("search", query));
    }
    let response = http
        .get(HF_API)
        .query(&params)
        .send()
        .await
        .map_err(offline)?;
    if !response.status().is_success() {
        return Err(format!(
            "Hugging Face meldet HTTP {}. Bitte später erneut versuchen.",
            response.status().as_u16()
        ));
    }
    let body = response.bounded_json().await.map_err(|e| e.to_string())?;
    Ok(parse_search(&body))
}

static QUANT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[-_.])((?:UD-)?(?:I?Q[1-8](?:_[A-Z0-9]+)*|BF16|F16|F32|MXFP4(?:_MOE)?|TQ[12]_0))$")
        .unwrap()
});
static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)-\d{5}-of-\d{5}$").unwrap());

pub(crate) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Zusatzdateien wie Bild-Projektoren oder Entwurfsmodelle, die keine eigene Variante sind.
pub(crate) fn is_extra(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    lower.contains("mmproj") || lower.starts_with("mtp-") || lower.contains("imatrix")
}

/// Variante aus dem Dateinamen, z. B. `Qwen-7B-Q4_K_M.gguf` → `Q4_K_M`.
/// Teile großer Modelle (`-00001-of-00003`) gehören zur selben Variante.
pub fn quant_of(path: &str) -> Option<String> {
    let file = file_name(path);
    let stem = file
        .len()
        .checked_sub(5)
        .and_then(|end| file.get(..end))
        .filter(|_| file.to_ascii_lowercase().ends_with(".gguf"))?;
    if is_extra(file) {
        return None;
    }
    let stem = PART.replace(stem, "");
    QUANT.captures(&stem).map(|found| found[1].to_string())
}

/// Varianten eines Repos aus seiner Dateiliste, kleinste zuerst.
pub fn variants(repo: &str, tree: &Value) -> Vec<HubVariant> {
    let mut groups: BTreeMap<String, HubVariant> = BTreeMap::new();
    let mut plain = Vec::new();
    for entry in tree.as_array().into_iter().flatten() {
        let Some(path) = entry["path"].as_str() else {
            continue;
        };
        if entry["type"] != "file" || !path.to_ascii_lowercase().ends_with(".gguf") {
            continue;
        }
        let size = entry["lfs"]["size"]
            .as_u64()
            .or(entry["size"].as_u64())
            .unwrap_or(0);
        match quant_of(path) {
            Some(quant) => {
                let variant =
                    groups
                        .entry(quant.to_ascii_uppercase())
                        .or_insert_with(|| HubVariant {
                            model: format!("hf.co/{repo}:{quant}"),
                            quant,
                            size: 0,
                            parts: 0,
                        });
                variant.size += size;
                variant.parts += 1;
            }
            None if !is_extra(file_name(path)) => plain.push(size),
            None => {}
        }
    }
    let mut list: Vec<HubVariant> = groups
        .into_values()
        .filter(|v| local_llm::valid_model_id(&v.model))
        .collect();
    if list.is_empty() && plain.len() == 1 && local_llm::valid_model_id(&format!("hf.co/{repo}")) {
        list.push(HubVariant {
            quant: String::new(),
            size: plain[0],
            parts: 1,
            model: format!("hf.co/{repo}"),
        });
    }
    list.sort_by(|a, b| a.size.cmp(&b.size).then_with(|| a.quant.cmp(&b.quant)));
    list
}

/// Lizenz, Zugang und ladbare Varianten eines Modells.
pub async fn details(http: &reqwest::Client, repo: &str) -> Result<HubDetails, String> {
    if !valid_repo(repo) {
        return Err("Ungültiger Modellname.".into());
    }
    let info = http
        .get(format!("{HF_API}/{repo}"))
        .query(&[
            ("expand[]", "gated"),
            ("expand[]", "cardData"),
            ("expand[]", "pipeline_tag"),
        ])
        .send();
    let tree = http
        .get(format!("{HF_API}/{repo}/tree/main"))
        .query(&[("recursive", "true")])
        .send();
    let (info, tree) = tokio::join!(info, tree);
    let (info, tree) = (info.map_err(offline)?, tree.map_err(offline)?);
    for response in [&info, &tree] {
        match response.status().as_u16() {
            200..=299 => {}
            401 | 403 | 404 => {
                return Err("Dieses Modell gibt es nicht (mehr) oder es ist privat.".into())
            }
            code => return Err(format!("Hugging Face meldet HTTP {code}.")),
        }
    }
    let info = info.bounded_json().await.map_err(|e| e.to_string())?;
    let tree = tree.bounded_json().await.map_err(|e| e.to_string())?;
    let license = info["cardData"]["license"]
        .as_str()
        .or_else(|| info["cardData"]["license_name"].as_str())
        .unwrap_or("")
        .chars()
        .take(60)
        .collect();
    Ok(HubDetails {
        id: repo.to_string(),
        gated: is_gated(&info["gated"]),
        license,
        task: info["pipeline_tag"].as_str().unwrap_or("").to_string(),
        variants: variants(repo, &tree),
    })
}

/// Installierte Modelle aus Ollamas `/api/tags`; James' Varianten mit großem Kontext bleiben verborgen.
pub fn parse_tags(body: &Value) -> Vec<Installed> {
    let text = |value: &Value| value.as_str().unwrap_or("").chars().take(60).collect();
    let mut list: Vec<Installed> = body["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let name = row["name"].as_str().or(row["model"].as_str())?;
            if local_llm::is_context_variant(name) || !local_llm::valid_model_id(name) {
                return None;
            }
            Some(Installed {
                name: name.to_string(),
                size: row["size"].as_u64().unwrap_or(0),
                modified: row["modified_at"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(10)
                    .collect(),
                family: text(&row["details"]["family"]),
                params: text(&row["details"]["parameter_size"]),
                quant: text(&row["details"]["quantization_level"]),
                chat: !name.to_ascii_lowercase().contains("embed"),
            })
        })
        .collect();
    list.sort_by_key(|m| m.name.to_lowercase());
    list
}

fn ollama_client(timeout: Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())
}

fn ollama_url(path: &str) -> String {
    format!("http://127.0.0.1:{OLLAMA_PORT}{path}")
}

/// Stand von Ollama auf diesem PC: installiert, läuft, Modelle, laufender Download.
pub async fn ollama_state() -> OllamaState {
    let system = tokio::task::spawn_blocking(system_info)
        .await
        .unwrap_or_default();
    let running = local_llm::wake_ollama().await;
    let mut models = Vec::new();
    if running {
        if let Ok(client) = ollama_client(Duration::from_secs(10)) {
            if let Ok(response) = client.get(ollama_url("/api/tags")).send().await {
                if let Ok(body) = response.bounded_json().await {
                    models = parse_tags(&body);
                }
            }
        }
    }
    OllamaState {
        installed: running || local_llm::ollama_installed(),
        running,
        models,
        pulling: pulling(),
        system,
    }
}

static PULL: Mutex<Option<Pulling>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);

/// Laufender Download, falls einer läuft.
pub fn pulling() -> Option<Pulling> {
    PULL.lock().unwrap().clone()
}

/// Bricht den laufenden Download ab; false = es lief keiner.
pub fn cancel_pull() -> bool {
    let active = PULL.lock().unwrap().is_some();
    if active {
        CANCEL.store(true, Ordering::SeqCst);
    }
    active
}

/// Gibt den Download-Platz frei, auch wenn der Download mit einem Fehler endet.
pub(crate) struct PullSlot;

/// Fortschritt des laufenden Downloads (0 bis 1) für ein wieder geöffnetes Fenster.
pub(crate) fn set_progress(part: f32) {
    if let Some(slot) = PULL.lock().unwrap().as_mut() {
        slot.progress = part;
    }
}

/// Hat der Nutzer den laufenden Download abgebrochen?
pub(crate) fn cancel_requested() -> bool {
    CANCEL.load(Ordering::SeqCst)
}

impl Drop for PullSlot {
    fn drop(&mut self) {
        *PULL.lock().unwrap() = None;
        CANCEL.store(false, Ordering::SeqCst);
    }
}

/// Fortschritt aus Ollamas Zeilen (`/api/pull` mit `stream: true`).
#[derive(Default)]
pub struct PullProgress {
    layers: BTreeMap<String, (u64, u64)>,
    best: f32,
}

#[derive(Debug, PartialEq)]
pub enum PullStep {
    Progress(f32),
    Status,
    Done,
}

impl PullProgress {
    pub fn feed(&mut self, line: &[u8]) -> Result<PullStep, String> {
        let text = String::from_utf8_lossy(line);
        let text = text.trim();
        if text.is_empty() {
            return Ok(PullStep::Status);
        }
        let value: Value = serde_json::from_str(text)
            .map_err(|_| "Ollama lieferte ungültige Daten.".to_string())?;
        if let Some(error) = value["error"].as_str() {
            return Err(pull_error(error));
        }
        if value["status"] == "success" {
            return Ok(PullStep::Done);
        }
        let (Some(digest), Some(total)) = (value["digest"].as_str(), value["total"].as_u64())
        else {
            return Ok(PullStep::Status);
        };
        if total == 0 {
            return Ok(PullStep::Status);
        }
        let completed = value["completed"].as_u64().unwrap_or(0).min(total);
        self.layers.insert(digest.to_string(), (completed, total));
        let (done, all) = self
            .layers
            .values()
            .fold((0u64, 0u64), |(d, a), (c, t)| (d + c, a + t));
        // Neue kleine Teile dürfen die Anzeige nicht zurückspringen lassen.
        self.best = self.best.max((done as f64 / all as f64) as f32);
        Ok(PullStep::Progress(self.best.min(0.999)))
    }
}

/// Fehler von Ollama in verständlichen Worten.
pub fn pull_error(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if lower.contains("file does not exist")
        || lower.contains("manifest unknown")
        || lower.contains("not found")
    {
        "Dieses Modell oder diese Variante gibt es nicht.".into()
    } else if lower.contains("unauthorized")
        || lower.contains("forbidden")
        || lower.contains("gated")
        || lower.contains("401")
        || lower.contains("403")
    {
        "Zugang beschränkt: Dieses Modell verlangt eine Freigabe auf Hugging Face.".into()
    } else if lower.contains("quantiz") {
        "Dieses Modell ist schon komprimiert. Komprimieren geht nur bei F16-, BF16- oder F32-Modellen."
            .into()
    } else if lower.contains("no space") || lower.contains("disk full") {
        "Nicht genug Speicherplatz für dieses Modell.".into()
    } else if lower.contains("shard") || lower.contains("split") {
        "Ollama kann dieses mehrteilige Modell nicht laden. Bitte eine kleinere Variante wählen."
            .into()
    } else {
        let short: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
        format!("Ollama meldet: {short}")
    }
}

/// Lädt ein Modell über Ollama und meldet den Fortschritt (0 bis 1). Es läuft höchstens ein Download.
pub async fn pull(model: &str, progress: impl Fn(f32)) -> Result<(), String> {
    if !local_llm::valid_model_id(model) || local_llm::is_context_variant(model) {
        return Err("Ungültiger Modellname.".into());
    }
    let _slot = claim(model, "pull")?;
    ensure_running().await?;
    stream_ollama(
        "/api/pull",
        json!({ "model": model, "stream": true }),
        PULL_SILENCE,
        progress,
    )
    .await
}

/// Belegt den einzigen Platz für Downloads und Komprimieren.
pub(crate) fn claim(model: &str, kind: &'static str) -> Result<PullSlot, String> {
    let mut slot = PULL.lock().unwrap();
    if slot.is_some() {
        return Err("Es lädt schon ein Modell. Bitte warten oder den Download abbrechen.".into());
    }
    *slot = Some(Pulling {
        model: model.to_string(),
        progress: 0.0,
        kind,
    });
    CANCEL.store(false, Ordering::SeqCst);
    Ok(PullSlot)
}

async fn ensure_running() -> Result<(), String> {
    if !local_llm::wake_ollama().await {
        return Err(if local_llm::ollama_installed() {
            "Ollama antwortet nicht. Bitte Ollama starten und erneut versuchen."
        } else {
            "Ollama ist nicht installiert."
        }
        .into());
    }
    if CANCEL.load(Ordering::SeqCst) {
        return Err(CANCELLED.into());
    }
    Ok(())
}

/// Schickt eine Anfrage mit Datenstrom an Ollama (`/api/pull`, `/api/create`) und liest ihn bis zum Ende.
async fn stream_ollama(
    path: &str,
    body: Value,
    silence_limit: Duration,
    progress: impl Fn(f32),
) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .post(ollama_url(path))
        .json(&body)
        .send()
        .await
        .map_err(|_| "Ollama ist nicht erreichbar.".to_string())?;
    if !response.status().is_success() {
        let body = response.bounded_bytes().await.unwrap_or_default();
        let text = String::from_utf8_lossy(&body);
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["error"].as_str().map(String::from))
            .unwrap_or_else(|| text.to_string());
        return Err(pull_error(&message));
    }
    let mut stream = response.bytes_stream();
    let mut buffer: Vec<u8> = Vec::new();
    let mut state = PullProgress::default();
    let mut last = Instant::now() - PROGRESS_EVERY;
    let mut silent = Duration::ZERO;
    loop {
        if CANCEL.load(Ordering::SeqCst) {
            // Verbindung schließen beendet den Download in Ollama; Teile bleiben für später liegen.
            return Err(CANCELLED.into());
        }
        let chunk = match tokio::time::timeout(Duration::from_secs(1), stream.next()).await {
            Err(_) => {
                silent += Duration::from_secs(1);
                if silent > silence_limit {
                    return Err("Ollama meldet sich nicht mehr. Bitte erneut versuchen.".into());
                }
                continue;
            }
            Ok(None) => break,
            Ok(Some(Err(_))) => return Err("Die Verbindung zu Ollama ist abgebrochen.".into()),
            Ok(Some(Ok(chunk))) => chunk,
        };
        silent = Duration::ZERO;
        buffer.extend_from_slice(&chunk);
        while let Some(end) = buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buffer.drain(..=end).collect();
            match state.feed(&line)? {
                PullStep::Done => {
                    progress(1.0);
                    return Ok(());
                }
                PullStep::Progress(part) => {
                    if let Some(slot) = PULL.lock().unwrap().as_mut() {
                        slot.progress = part;
                    }
                    if last.elapsed() >= PROGRESS_EVERY {
                        last = Instant::now();
                        progress(part);
                    }
                }
                PullStep::Status => {}
            }
        }
        if buffer.len() > 1 << 20 {
            return Err("Ollama lieferte ungültige Daten.".into());
        }
    }
    if state.feed(&buffer)? == PullStep::Done {
        progress(1.0);
        return Ok(());
    }
    Err("Der Download endete unerwartet. Bitte erneut versuchen.".into())
}

/// Ziele beim Komprimieren und wie groß das Ergebnis im Verhältnis zu F16 etwa wird.
pub const COMPRESS_TARGETS: [(&str, f64); 2] = [("q8_0", 0.53), ("q4_K_M", 0.30)];
/// Komprimieren dauert bei großen Modellen; Ollama meldet sich dabei selten.
const COMPRESS_SILENCE: Duration = Duration::from_secs(60 * 60);

/// Name des komprimierten Modells: `hf.co/autor/Chat-4B-GGUF:F16` wird `chat-4b:q4_k_m`,
/// `llama3.2:3b-instruct-fp16` wird `llama3.2:3b-instruct-q4_k_m`.
pub fn compressed_name(source: &str, quant: &str) -> Option<String> {
    let (repo, tag) = source.rsplit_once(':').unwrap_or((source, ""));
    let base = repo.rsplit('/').next()?.to_ascii_lowercase();
    let base = base
        .strip_suffix("-gguf")
        .or_else(|| base.strip_suffix("_gguf"))
        .unwrap_or(&base)
        .to_string();
    let mut tag = tag.to_ascii_lowercase();
    for precision in ["fp16", "bf16", "f16", "fp32", "f32"] {
        if tag == precision {
            tag.clear();
        } else if let Some(rest) = tag
            .strip_suffix(precision)
            .and_then(|t| t.strip_suffix(['-', '_']))
        {
            tag = rest.to_string();
        }
    }
    if tag == "latest" {
        tag.clear();
    }
    let quant = quant.to_ascii_lowercase();
    let tag = if tag.is_empty() {
        quant
    } else {
        format!("{tag}-{quant}")
    };
    let clean = |text: &str| -> String {
        text.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "._-".contains(c) {
                    c
                } else {
                    '-'
                }
            })
            .collect::<String>()
            .trim_matches(['-', '.', '_'])
            .to_string()
    };
    let name = format!("{}:{}", clean(&base), clean(&tag));
    (local_llm::valid_model_id(&name)
        && !local_llm::is_context_variant(&name)
        && !name.starts_with(':'))
    .then_some(name)
}

/// Komprimiert (quantisiert) ein F16-, BF16- oder F32-Modell mit Ollama zu einem neuen Modell.
/// Das Original bleibt; liefert den Namen des neuen Modells.
pub async fn compress(model: &str, quant: &str) -> Result<String, String> {
    if !local_llm::valid_model_id(model) || local_llm::is_context_variant(model) {
        return Err("Ungültiger Modellname.".into());
    }
    let quant = COMPRESS_TARGETS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(quant))
        .map(|(name, _)| *name)
        .ok_or("Unbekannte Stufe zum Komprimieren.")?;
    let target = compressed_name(model, quant).ok_or("Für dieses Modell passt kein neuer Name.")?;
    let _slot = claim(model, "compress")?;
    ensure_running().await?;
    stream_ollama(
        "/api/create",
        json!({ "model": target, "from": model, "quantize": quant, "stream": true }),
        COMPRESS_SILENCE,
        |_| {},
    )
    .await?;
    Ok(target)
}

/// Löscht ein Modell aus Ollama, samt der Variante mit großem Kontext, die James angelegt hat.
pub async fn delete(model: &str) -> Result<(), String> {
    if !local_llm::valid_model_id(model) || local_llm::is_context_variant(model) {
        return Err("Ungültiger Modellname.".into());
    }
    if pulling().is_some_and(|p| p.model == model) {
        return Err("Dieses Modell lädt gerade. Bitte zuerst den Download abbrechen.".into());
    }
    if !local_llm::wake_ollama().await {
        return Err("Ollama läuft nicht. Bitte Ollama starten und erneut versuchen.".into());
    }
    let client = ollama_client(Duration::from_secs(60))?;
    let variant = local_llm::ollama_context_name(model);
    // Erst die Variante: Sie teilt die Modelldaten und hält sonst Speicher belegt.
    let _ = client
        .delete(ollama_url("/api/delete"))
        .json(&json!({ "model": variant }))
        .send()
        .await;
    local_llm::forget_context_model(&variant);
    let response = client
        .delete(ollama_url("/api/delete"))
        .json(&json!({ "model": model }))
        .send()
        .await
        .map_err(|_| "Ollama ist nicht erreichbar.".to_string())?;
    match response.status().as_u16() {
        200..=299 | 404 => Ok(()),
        code => Err(format!(
            "Ollama konnte das Modell nicht löschen (HTTP {code})."
        )),
    }
}

/// Ordner, in dem Ollama Modelle ablegt.
fn models_dir() -> Option<PathBuf> {
    std::env::var_os("OLLAMA_MODELS")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|home| PathBuf::from(home).join(".ollama").join("models"))
        })
}

pub(crate) fn free_space(path: &Path) -> u64 {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map(|disk| disk.available_space())
        .unwrap_or(0)
}

/// Grafikspeicher, Arbeitsspeicher und freier Platz für Modelle.
pub fn system_info() -> SystemInfo {
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    SystemInfo {
        vram: gpu_memory(),
        ram: system.total_memory(),
        disk_free: models_dir().map(|dir| free_space(&dir)).unwrap_or(0),
    }
}

/// Größter eigener Grafikspeicher einer echten Grafikkarte (DXGI, alle Hersteller).
#[cfg(windows)]
fn gpu_memory() -> u64 {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };
    // SAFETY: DXGI-Aufrufe ohne geteilte Zeiger; die COM-Objekte geben sich beim Drop frei.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return 0;
        };
        let mut best = 0u64;
        let mut index = 0;
        while let Ok(adapter) = factory.EnumAdapters1(index) {
            index += 1;
            let Ok(desc) = adapter.GetDesc1() else {
                continue;
            };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            best = best.max(desc.DedicatedVideoMemory as u64);
        }
        best
    }
}

#[cfg(not(windows))]
fn gpu_memory() -> u64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_quantizations_from_file_names() {
        assert_eq!(
            quant_of("Qwen2.5-7B-Instruct-Q4_K_M.gguf").as_deref(),
            Some("Q4_K_M")
        );
        assert_eq!(
            quant_of("llama-2-7b-chat.Q5_K_S.gguf").as_deref(),
            Some("Q5_K_S")
        );
        assert_eq!(quant_of("phi-4-iq3_xxs.gguf").as_deref(), Some("iq3_xxs"));
        assert_eq!(
            quant_of("UD-Q4_K_XL/Qwen4-35B-A3B-UD-Q4_K_XL-00001-of-00002.gguf").as_deref(),
            Some("UD-Q4_K_XL")
        );
        assert_eq!(quant_of("gemma-BF16.gguf").as_deref(), Some("BF16"));
        assert_eq!(quant_of("gpt-oss-20b-MXFP4.gguf").as_deref(), Some("MXFP4"));
        assert_eq!(quant_of("mmproj-Qwen-7B-F16.gguf"), None);
        assert_eq!(quant_of("MTP/mtp-Qwen4-35B-A3B-Q8_0.gguf"), None);
        assert_eq!(quant_of("model.safetensors"), None);
        assert_eq!(quant_of("model.gguf"), None);
        assert_eq!(quant_of(".gguf"), None);
    }

    #[test]
    fn groups_parts_and_skips_extras() {
        let tree = json!([
            {"type": "directory", "path": "Q8_0", "size": 0},
            {"type": "file", "path": "Q8_0/M-Q8_0-00001-of-00002.gguf", "size": 10, "lfs": {"size": 3000}},
            {"type": "file", "path": "Q8_0/M-Q8_0-00002-of-00002.gguf", "size": 10, "lfs": {"size": 2000}},
            {"type": "file", "path": "M-Q4_K_M.gguf", "size": 10, "lfs": {"size": 2500}},
            {"type": "file", "path": "mmproj-M-F16.gguf", "size": 10, "lfs": {"size": 600}},
            {"type": "file", "path": "README.md", "size": 900},
        ]);
        let list = variants("owner/M-GGUF", &tree);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].quant, "Q4_K_M");
        assert_eq!(list[0].model, "hf.co/owner/M-GGUF:Q4_K_M");
        assert_eq!((list[1].size, list[1].parts), (5000, 2));

        // Eine einzige Datei ohne erkennbare Variante: Ollama wählt sie selbst.
        let single = json!([{"type": "file", "path": "model.gguf", "size": 7}]);
        let list = variants("owner/Single", &single);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].model, "hf.co/owner/Single");
        assert!(variants("owner/None", &json!([])).is_empty());
    }

    #[test]
    fn checks_repository_names_and_queries() {
        assert!(valid_repo("unsloth/Qwen4-35B-A3B-GGUF"));
        assert!(valid_repo("bartowski/Llama-3.2-3B-Instruct-GGUF"));
        assert!(!valid_repo("unsloth"));
        assert!(!valid_repo("a/b/c"));
        assert!(!valid_repo("../etc"));
        assert!(!valid_repo("owner/.."));
        assert!(!valid_repo("owner/-x"));
        assert!(!valid_repo("owner/na me"));
        assert_eq!(clean_query("  qwen \n coder ").unwrap(), "qwen coder");
        assert!(clean_query(&"x".repeat(101)).is_err());
        assert_eq!(sort_key("downloads"), Some("downloads"));
        assert_eq!(sort_key(""), Some("trendingScore"));
        assert_eq!(sort_key("drop table"), None);
    }

    #[test]
    fn search_keeps_chat_models_only() {
        let body = json!([
            {"id": "a/Chat-GGUF", "downloads": 10, "likes": 2, "pipeline_tag": "text-generation", "gated": false, "lastModified": "2026-12-01T10:00:00.000Z"},
            {"id": "b/Vision-GGUF", "pipeline_tag": "image-text-to-text", "gated": "auto"},
            {"id": "c/nomic-embed-GGUF", "pipeline_tag": "text-generation"},
            {"id": "d/Speech-GGUF", "pipeline_tag": "text-to-speech"},
            {"id": "bad id"},
        ]);
        let list = parse_search(&body);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].updated, "2026-12-01");
        assert!(!list[0].gated);
        assert!(list[1].gated);
    }

    #[test]
    fn lists_installed_models_without_james_variants() {
        let body = json!({"models": [
            {"name": "qwen3.5:4b", "size": 3400, "modified_at": "2026-11-20T08:00:00Z",
             "details": {"family": "qwen3", "parameter_size": "4.0B", "quantization_level": "Q4_K_M"}},
            {"name": "qwen3.5:4b-james", "size": 3400},
            {"name": "nomic-embed-text:latest", "size": 270},
        ]});
        let list = parse_tags(&body);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "nomic-embed-text:latest");
        assert!(!list[0].chat);
        assert_eq!(list[1].params, "4.0B");
        assert_eq!(list[1].modified, "2026-11-20");
        assert!(list[1].chat);
    }

    #[test]
    fn compressed_models_get_readable_names() {
        assert_eq!(
            compressed_name("hf.co/Beispiel/Chat-4B-Instruct-GGUF:F16", "q4_K_M").as_deref(),
            Some("chat-4b-instruct:q4_k_m")
        );
        assert_eq!(
            compressed_name("llama3.2:3b-instruct-fp16", "q8_0").as_deref(),
            Some("llama3.2:3b-instruct-q8_0")
        );
        assert_eq!(
            compressed_name("meinmodell", "q8_0").as_deref(),
            Some("meinmodell:q8_0")
        );
        assert_eq!(
            compressed_name("meinmodell:latest", "q4_K_M").as_deref(),
            Some("meinmodell:q4_k_m")
        );
        assert_eq!(
            compressed_name("hf.co/a/Modell_BF16-GGUF:BF16", "q8_0").as_deref(),
            Some("modell_bf16:q8_0")
        );
        assert!(
            pull_error("quantization is only supported for F16 and F32 models")
                .contains("schon komprimiert")
        );
    }

    #[test]
    fn pull_progress_sums_layers_and_reports_errors() {
        let mut state = PullProgress::default();
        assert_eq!(
            state.feed(b"{\"status\":\"pulling manifest\"}\n"),
            Ok(PullStep::Status)
        );
        assert_eq!(
            state.feed(
                b"{\"status\":\"pulling a\",\"digest\":\"a\",\"total\":100,\"completed\":50}"
            ),
            Ok(PullStep::Progress(0.5))
        );
        // Ein neuer kleiner Teil lässt die Anzeige nicht zurückspringen.
        assert_eq!(
            state
                .feed(b"{\"status\":\"pulling b\",\"digest\":\"b\",\"total\":100,\"completed\":0}"),
            Ok(PullStep::Progress(0.5))
        );
        assert_eq!(state.feed(b"{\"status\":\"success\"}"), Ok(PullStep::Done));
        assert_eq!(state.feed(b"  "), Ok(PullStep::Status));
        assert_eq!(
            state.feed(b"{\"error\":\"pull model manifest: file does not exist\"}"),
            Err("Dieses Modell oder diese Variante gibt es nicht.".to_string())
        );
        assert!(state.feed(b"kein json").is_err());
        assert!(pull_error("401 Unauthorized").contains("Freigabe"));
        assert_eq!(pull_error("odd\u{7}error"), "Ollama meldet: odderror");
    }
}
