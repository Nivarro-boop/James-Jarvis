//! Finds local model servers (LM Studio, Ollama) without asking for a port.
//!
//! LM Studio stores its server port in its own settings file. If no server
//! answers, James starts it through LM Studio's `lms` command and waits briefly.

use crate::network::ResponseExt;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const OLLAMA_PORT: u16 = 11434;
const DOWNLOAD_WAIT: Duration = Duration::from_secs(60 * 60);
const LMSTUDIO_DEFAULT_PORTS: [u16; 2] = [1234, 1235];
const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);
const START_WAIT: Duration = Duration::from_secs(20);

#[derive(Serialize)]
pub struct LocalModels {
    pub port: u16,
    pub models: Vec<String>,
    /// Angefangene Downloads in LM Studio/Bionic: Nur Zusatzdateien sind da, das Modell selbst fehlt.
    pub incomplete: Vec<String>,
    /// Dateigröße in Bytes je Modell, soweit der Server sie nennt (LM Studio/Bionic).
    pub sizes: std::collections::BTreeMap<String, u64>,
}

/// Größen aus LM Studios eigener Modellliste (`/api/v1/models`).
fn model_sizes(body: &serde_json::Value) -> std::collections::BTreeMap<String, u64> {
    body["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| Some((m["key"].as_str()?.to_string(), m["size_bytes"].as_u64()?)))
        .collect()
}

/// Hält LM Studio dieses Modell im Speicher? Ältere Versionen ohne diese Liste gelten als geladen.
fn is_loaded_in(body: &serde_json::Value, model: &str) -> bool {
    body["models"].as_array().is_none_or(|models| {
        models.iter().any(|m| {
            m["loaded_instances"]
                .as_array()
                .is_some_and(|list| list.iter().any(|one| one["id"] == model))
        })
    })
}

async fn lmstudio_models(port: u16) -> serde_json::Value {
    let Ok(client) = client() else {
        return serde_json::Value::Null;
    };
    match client
        .get(format!("http://127.0.0.1:{port}/api/v1/models"))
        .send()
        .await
    {
        Ok(response) => response.bounded_json().await.unwrap_or_default(),
        Err(_) => serde_json::Value::Null,
    }
}

pub async fn lmstudio_loaded(port: u16, model: &str) -> bool {
    is_loaded_in(&lmstudio_models(port).await, model)
}

fn lmstudio_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join(".lmstudio"))
}

/// Reads the `port` field of an LM Studio server settings file.
pub fn parse_port(text: &str) -> Option<u16> {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()?
        .get("port")?
        .as_u64()
        .and_then(|port| u16::try_from(port).ok())
        .filter(|port| *port > 0)
}

fn configured_lmstudio_port(home: &Path) -> Option<u16> {
    [
        "apps/bionic/.internal/http-server-config.json",
        // Neuere Bionic-Versionen nennen die Datei anders.
        "apps/bionic/.internal/http-server.json",
        ".internal/http-server-config.json",
    ]
    .iter()
    .find_map(|rel| parse_port(&std::fs::read_to_string(home.join(rel)).ok()?))
}

/// Zusatzdateien eines Modells (Bilderkennung, Beschleuniger), die allein nicht antworten können.
fn is_companion_file(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["mmproj", "dflash", "draft"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// Modellordner (`models/<Anbieter>/<Modell>`), in denen nur Zusatzdateien liegen.
fn incomplete_models(home: &Path) -> Vec<String> {
    let folders = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect()
    };
    let mut names: Vec<String> = folders(&home.join("models"))
        .iter()
        .flat_map(|publisher| folders(publisher))
        .filter(|model| {
            let files: Vec<String> = std::fs::read_dir(model)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.to_ascii_lowercase().ends_with(".gguf"))
                .collect();
            !files.is_empty() && files.iter().all(|name| is_companion_file(name))
        })
        .filter_map(|model| Some(model.file_name()?.to_string_lossy().into_owned()))
        .map(|name| name.strip_suffix("-GGUF").unwrap_or(&name).to_string())
        .collect();
    names.sort();
    names
}

/// Ports to try in order: LM Studio's own setting, the last working port, defaults.
pub fn candidate_ports(configured: Option<u16>, saved: u16) -> Vec<u16> {
    let mut ports = Vec::new();
    for port in configured
        .into_iter()
        .chain([saved])
        .chain(LMSTUDIO_DEFAULT_PORTS)
    {
        if port > 0 && !ports.contains(&port) {
            ports.push(port);
        }
    }
    ports
}

/// Keeps chat models and drops embedding models and invalid IDs.
pub fn chat_models(body: &serde_json::Value) -> Option<Vec<String>> {
    let mut ids: Vec<String> = body["data"]
        .as_array()?
        .iter()
        .filter_map(|row| row["id"].as_str())
        // Eingebettete Modelle und James' eigene Varianten mit großem Kontext gehören nicht in die Auswahl.
        .filter(|id| !id.to_ascii_lowercase().contains("embed") && !is_context_variant(id))
        .filter(|id| !id.trim().is_empty() && id.len() <= 200 && !id.chars().any(char::is_control))
        .map(String::from)
        .collect();
    ids.sort();
    ids.dedup();
    Some(ids)
}

/// „Speicher sparen“: wie viel Grafik- und Arbeitsspeicher James Ollama-Modellen zugesteht.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MemoryMode {
    Normal,
    Spar,
    Extra,
}

impl MemoryMode {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "" | "normal" => Some(Self::Normal),
            "spar" => Some(Self::Spar),
            "extra" => Some(Self::Extra),
            _ => None,
        }
    }

    /// Gesprächsspeicher in Tokens. Ollama selbst beginnt mit 4096 und schneidet damit
    /// Systemprompt und Werkzeuge ab; 8192 ist deshalb die Untergrenze.
    pub fn context(self) -> u32 {
        match self {
            Self::Normal => 16384,
            Self::Spar => 12288,
            Self::Extra => 8192,
        }
    }

    /// Platz für den Gesprächsverlauf in Bytes. Systemprompt, Werkzeuge und Antwort
    /// brauchen etwa 7000 Tokens; ein Token sind im Mittel rund drei Bytes Text.
    pub fn history_budget(self) -> usize {
        (self.context() as usize).saturating_sub(7000).max(2000) * 3
    }

    /// Platz für frühere Gespräche im Systemprompt, in Bytes.
    pub fn episode_budget(self) -> usize {
        match self {
            Self::Normal => 2_400,
            Self::Spar => 1_200,
            Self::Extra => 600,
        }
    }

    /// Tokens, die Ollama auf einmal einliest. Kleinere Stapel brauchen weniger Grafikspeicher.
    pub fn batch(self) -> Option<u32> {
        match self {
            Self::Normal => None,
            Self::Spar => Some(256),
            Self::Extra => Some(128),
        }
    }

    /// Format des Gesprächsspeichers (KV-Cache), wenn James Ollama startet: q8_0 halbiert ihn, q4_0 viertelt ihn.
    pub fn kv_cache(self) -> Option<&'static str> {
        match self {
            Self::Normal => None,
            Self::Spar => Some("q8_0"),
            Self::Extra => Some("q4_0"),
        }
    }

    /// Nach so langer Pause gibt James das Modell frei (Ollama selbst wartet 5 Minuten).
    pub fn idle_unload(self) -> Option<Duration> {
        match self {
            Self::Normal => None,
            Self::Spar => Some(Duration::from_secs(3 * 60)),
            Self::Extra => Some(Duration::from_secs(60)),
        }
    }

    /// Wie lange ein vorgeladenes Modell im Speicher bleibt.
    fn warm_keep_alive(self) -> &'static str {
        match self {
            Self::Normal => "30m",
            Self::Spar => "3m",
            Self::Extra => "1m",
        }
    }

    /// Einstellungen der Variante mit großem Kontext (`/api/create`, `parameters`).
    pub fn parameters(self) -> serde_json::Value {
        let mut parameters = serde_json::json!({ "num_ctx": self.context() });
        if let Some(batch) = self.batch() {
            parameters["num_batch"] = batch.into();
        }
        parameters
    }
}

static MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Übernimmt den Sparmodus aus den Einstellungen (beim Start und beim Speichern).
pub fn set_memory_mode(text: &str) {
    let mode = MemoryMode::parse(text).unwrap_or(MemoryMode::Normal);
    MODE.store(mode as u8, std::sync::atomic::Ordering::SeqCst);
}

pub fn memory_mode() -> MemoryMode {
    match MODE.load(std::sync::atomic::Ordering::SeqCst) {
        1 => MemoryMode::Spar,
        2 => MemoryMode::Extra,
        _ => MemoryMode::Normal,
    }
}

/// Name der James-Variante eines Ollama-Modells mit großem Kontext.
pub fn ollama_context_name(model: &str) -> String {
    if is_context_variant(model) {
        return model.to_string();
    }
    format!(
        "{model}{}",
        if model.contains(':') {
            "-james"
        } else {
            ":latest-james"
        }
    )
}

pub fn is_context_variant(model: &str) -> bool {
    model.len() > 6 && model.ends_with("-james")
}

/// Varianten mit großem Kontext, die in diesem Programmlauf schon angelegt wurden, mit ihrem Sparmodus.
static READY: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, MemoryMode>>> =
    std::sync::LazyLock::new(Default::default);

/// Nach dem Löschen eines Modells: Die Variante wird beim nächsten Gebrauch neu angelegt.
pub fn forget_context_model(variant: &str) {
    READY.lock().unwrap().remove(variant);
}

/// Legt einmal je Modell und Sparmodus die Variante mit großem Kontext an (`/api/create`) und liefert
/// ihren Namen. Klappt das nicht, bleibt es beim Originalmodell.
pub async fn ollama_context_model(model: &str) -> String {
    if !valid_model_id(model) || is_context_variant(model) {
        return model.to_string();
    }
    let variant = ollama_context_name(model);
    let mode = memory_mode();
    if READY.lock().unwrap().get(&variant) == Some(&mode) {
        return variant;
    }
    let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(60))
        .build()
    else {
        return model.to_string();
    };
    let created = client
        .post(format!("http://127.0.0.1:{OLLAMA_PORT}/api/create"))
        .json(&serde_json::json!({ "model": variant, "from": model,
                                   "parameters": mode.parameters(), "stream": false }))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success());
    if !created {
        return model.to_string();
    }
    READY.lock().unwrap().insert(variant.clone(), mode);
    variant
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(PROBE_TIMEOUT)
        .build()
        .map_err(|e| e.to_string())
}

/// `None` means nothing answers on this port.
async fn probe(client: &reqwest::Client, port: u16) -> Option<Result<Vec<String>, String>> {
    let response = client
        .get(format!("http://127.0.0.1:{port}/v1/models"))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return Some(Err(format!(
            "Modellserver meldet HTTP {}.",
            response.status()
        )));
    }
    Some(match response.bounded_json().await {
        Ok(body) => chat_models(&body)
            .ok_or_else(|| "Modellserver lieferte keine gültige Modellliste.".into()),
        Err(e) => Err(e.to_string()),
    })
}

fn lms_binary(home: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "lms.exe" } else { "lms" };
    let path = home.join("bin").join(name);
    path.is_file().then_some(path)
}

/// Starts the LM Studio server with `lms server start`. Returns false if LM Studio is missing.
async fn start_lmstudio(home: &Path) -> bool {
    let Some(lms) = lms_binary(home) else {
        return false;
    };
    let mut command = tokio::process::Command::new(lms);
    command
        .args(["server", "start"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    matches!(
        tokio::time::timeout(START_WAIT, command.status()).await,
        Ok(Ok(_))
    )
}

async fn wait_for(
    client: &reqwest::Client,
    ports: &[u16],
) -> Option<(u16, Result<Vec<String>, String>)> {
    let deadline = tokio::time::Instant::now() + START_WAIT;
    while tokio::time::Instant::now() < deadline {
        for &port in ports {
            if let Some(result) = probe(client, port).await {
                return Some((port, result));
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    None
}

/// Starts LM Studio's server if `port` does not answer. Used before a chat request.
pub async fn wake_lmstudio(port: u16) -> bool {
    let (Ok(client), Some(home)) = (client(), lmstudio_home()) else {
        return false;
    };
    if probe(&client, port).await.is_some() {
        return true;
    }
    start_lmstudio(&home).await && wait_for(&client, &[port]).await.is_some()
}

/// Programs to try for starting Ollama: the tray app first, then `ollama serve`.
fn ollama_start_options(
    local_app: Option<&Path>,
    binary: Option<PathBuf>,
) -> Vec<(PathBuf, Vec<&'static str>)> {
    let mut options = Vec::new();
    if let Some(local) = local_app {
        let app = local.join("Programs").join("Ollama").join("ollama app.exe");
        if app.is_file() {
            options.push((app, Vec::new()));
        }
    }
    if let Some(binary) = binary {
        options.push((binary, vec!["serve"]));
    }
    options
}

/// Starts Ollama without a window and without waiting for it to end. In a saving mode Ollama keeps
/// its conversation memory (KV cache) compressed; that needs flash attention.
fn start_ollama() -> bool {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let kv_cache = memory_mode().kv_cache();
    for (program, args) in ollama_start_options(local.as_deref(), ollama_binary()) {
        let mut command = std::process::Command::new(program);
        if let Some(kv) = kv_cache {
            command
                .env("OLLAMA_FLASH_ATTENTION", "1")
                .env("OLLAMA_KV_CACHE_TYPE", kv);
        }
        command
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
            command.creation_flags(0x0800_0000 | 0x0000_0008 | 0x0000_0200);
        }
        if command.spawn().is_ok() {
            return true;
        }
    }
    false
}

/// Starts Ollama if its port does not answer and waits briefly. Used before a chat request
/// and before `ollama pull`.
pub async fn wake_ollama() -> bool {
    let Ok(client) = client() else {
        return false;
    };
    if probe(&client, OLLAMA_PORT).await.is_some() {
        return true;
    }
    start_ollama() && wait_for(&client, &[OLLAMA_PORT]).await.is_some()
}

/// Ist das Modell (mit oder ohne `:latest`) in der Liste von `/api/ps`?
fn is_loaded(ps: &serde_json::Value, model: &str) -> bool {
    let bare = model.strip_suffix(":latest").unwrap_or(model);
    ps["models"].as_array().into_iter().flatten().any(|m| {
        m["name"]
            .as_str()
            .or(m["model"].as_str())
            .is_some_and(|name| {
                let name = name.strip_suffix(":latest").unwrap_or(name);
                name == bare
            })
    })
}

/// Lädt das Chatmodell vorab in den Grafikspeicher, damit die erste Frage nicht auf das Laden wartet.
/// Ist es schon geladen, passiert nichts. Fehler sind egal: Dann lädt die erste Frage wie bisher.
pub async fn warm_ollama(model: &str) -> bool {
    if !valid_model_id(model) || !wake_ollama().await {
        return false;
    }
    let variant = ollama_context_model(model).await;
    let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(180))
        .build()
    else {
        return false;
    };
    let base = format!("http://127.0.0.1:{OLLAMA_PORT}");
    if let Ok(response) = client.get(format!("{base}/api/ps")).send().await {
        if let Ok(ps) = response.json::<serde_json::Value>().await {
            if is_loaded(&ps, &variant) {
                return true;
            }
        }
    }
    client
        .post(format!("{base}/api/generate"))
        .json(
            &serde_json::json!({ "model": variant, "keep_alive": memory_mode().warm_keep_alive() }),
        )
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

/// Ein Modell, das Ollama gerade im Speicher hält.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct LoadedModel {
    /// Name für Ollama, auch James' Variante mit großem Kontext (`…-james`).
    pub model: String,
    /// Name des Modells, wie es installiert ist.
    pub name: String,
    /// Belegter Speicher insgesamt und davon auf der Grafikkarte (Bytes).
    pub size: u64,
    pub vram: u64,
}

/// Geladene Modelle aus Ollamas `/api/ps`.
pub fn parse_loaded(ps: &serde_json::Value) -> Vec<LoadedModel> {
    ps["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let model = m["name"].as_str().or(m["model"].as_str())?;
            if !valid_model_id(model) {
                return None;
            }
            let name = if is_context_variant(model) {
                model.trim_end_matches("-james").trim_end_matches(":latest")
            } else {
                model
            };
            let size = m["size"].as_u64().unwrap_or(0);
            Some(LoadedModel {
                model: model.to_string(),
                name: name.to_string(),
                size,
                vram: m["size_vram"].as_u64().unwrap_or(0).min(size),
            })
        })
        .collect()
}

/// Was Ollama gerade im Speicher hält. Startet Ollama nicht; läuft es nicht, ist die Liste leer.
pub async fn loaded_models() -> Vec<LoadedModel> {
    let Ok(client) = client() else {
        return Vec::new();
    };
    let Ok(response) = client
        .get(format!("http://127.0.0.1:{OLLAMA_PORT}/api/ps"))
        .send()
        .await
    else {
        return Vec::new();
    };
    match response.bounded_json().await {
        Ok(ps) => parse_loaded(&ps),
        Err(_) => Vec::new(),
    }
}

/// Gibt ein Modell sofort frei (`keep_alive: 0`). Eine laufende Antwort endet vorher noch.
async fn unload(model: &str) -> bool {
    let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
    else {
        return false;
    };
    client
        .post(format!("http://127.0.0.1:{OLLAMA_PORT}/api/generate"))
        .json(&serde_json::json!({ "model": model, "keep_alive": 0 }))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

/// Gibt alle geladenen Modelle frei; liefert, wie viele es waren.
pub async fn unload_all() -> Result<usize, String> {
    let loaded = loaded_models().await;
    let mut freed = 0;
    for model in &loaded {
        if unload(&model.model).await {
            freed += 1;
        }
    }
    if freed < loaded.len() {
        return Err("Ollama hat nicht alle Modelle freigegeben. Bitte erneut versuchen.".into());
    }
    Ok(freed)
}

static LAST_USE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Merkt sich eine Antwort mit `model` und gibt es im Sparmodus nach der Pause frei,
/// wenn bis dahin keine neue Frage kam.
pub fn schedule_unload(model: String) {
    let Some(idle) = memory_mode().idle_unload() else {
        return;
    };
    let turn = LAST_USE.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    tokio::spawn(async move {
        tokio::time::sleep(idle).await;
        if LAST_USE.load(std::sync::atomic::Ordering::SeqCst) == turn {
            unload(&model).await;
        }
    });
}

/// Beendet Ollama und startet es neu, damit ein geänderter Sparmodus auch den Gesprächsspeicher betrifft.
pub async fn restart_ollama() -> Result<(), String> {
    if !ollama_installed() {
        return Err("Ollama wurde auf diesem PC nicht gefunden.".into());
    }
    #[cfg(windows)]
    for image in ["ollama app.exe", "ollama.exe"] {
        let mut command = tokio::process::Command::new("taskkill");
        command
            .args(["/F", "/IM", image])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x0800_0000);
        let _ = tokio::time::timeout(Duration::from_secs(10), command.status()).await;
    }
    #[cfg(not(windows))]
    return Err("Neu starten geht nur unter Windows. Bitte Ollama selbst neu starten.".into());
    #[cfg(windows)]
    {
        let client = client()?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while probe(&client, OLLAMA_PORT).await.is_some() {
            if tokio::time::Instant::now() > deadline {
                return Err(
                    "Ollama ließ sich nicht beenden. Bitte Ollama im Infobereich schließen.".into(),
                );
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        READY.lock().unwrap().clear();
        if !start_ollama() || wait_for(&client, &[OLLAMA_PORT]).await.is_none() {
            return Err("Ollama startet nicht wieder. Bitte Ollama selbst öffnen.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod memory_tests {
    #[test]
    fn history_budget_shrinks_with_saving_modes() {
        use super::MemoryMode;
        let normal = MemoryMode::Normal.history_budget();
        let spar = MemoryMode::Spar.history_budget();
        let extra = MemoryMode::Extra.history_budget();
        assert!(normal > spar && spar > extra);
        assert_eq!(extra, 2000 * 3);
    }

    use super::*;

    #[test]
    fn saving_modes_shrink_context_cache_and_batch() {
        assert_eq!(MemoryMode::parse(""), Some(MemoryMode::Normal));
        assert_eq!(MemoryMode::parse("extra"), Some(MemoryMode::Extra));
        assert_eq!(MemoryMode::parse("riesig"), None);
        assert_eq!(
            MemoryMode::Normal.parameters(),
            serde_json::json!({"num_ctx": 16384})
        );
        assert_eq!(
            MemoryMode::Extra.parameters(),
            serde_json::json!({"num_ctx": 8192, "num_batch": 128})
        );
        assert_eq!(MemoryMode::Spar.kv_cache(), Some("q8_0"));
        assert_eq!(MemoryMode::Normal.kv_cache(), None);
        assert!(MemoryMode::Extra.idle_unload() < MemoryMode::Spar.idle_unload());
        assert!(MemoryMode::Extra.context() >= 8192);
    }

    #[test]
    fn loaded_models_show_their_installed_name() {
        let ps = serde_json::json!({"models": [
            {"name": "gpt-oss:20b-james", "size": 15_000, "size_vram": 6_000},
            {"name": "llama3:latest-james", "size": 5_000, "size_vram": 9_000},
            {"name": "qwen3.5:4b", "size": 4_000},
            {"name": "--böse", "size": 1}
        ]});
        let loaded = parse_loaded(&ps);
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[0].name, "gpt-oss:20b");
        assert_eq!(loaded[0].model, "gpt-oss:20b-james");
        assert_eq!(loaded[0].vram, 6_000);
        assert_eq!(loaded[1].name, "llama3");
        assert_eq!(loaded[1].vram, 5_000);
        assert_eq!(loaded[2].vram, 0);
        assert!(parse_loaded(&serde_json::json!({})).is_empty());
    }
}

#[cfg(test)]
mod warm_tests {
    use super::*;

    #[test]
    fn loaded_models_are_recognised_with_or_without_latest() {
        let ps = serde_json::json!({"models": [{"name": "qwen3.5:4b-james", "model": "qwen3.5:4b-james"},
                                               {"name": "llama3:latest"}]});
        assert!(is_loaded(&ps, "qwen3.5:4b-james"));
        assert!(is_loaded(&ps, "llama3"));
        assert!(is_loaded(&ps, "llama3:latest"));
        assert!(!is_loaded(&ps, "qwen3.5:4b"));
        assert!(!is_loaded(&serde_json::json!({}), "llama3"));
    }
}

/// Finds the server for `provider` and lists its chat models.
pub async fn discover(provider: &str, saved_port: u16) -> Result<LocalModels, String> {
    let client = client()?;
    let found = match provider {
        "ollama" => match probe(&client, OLLAMA_PORT).await {
            Some(result) => Some((OLLAMA_PORT, result)),
            None if start_ollama() => wait_for(&client, &[OLLAMA_PORT]).await,
            None => {
                return Err(
                    "Ollama wurde auf diesem PC nicht gefunden. Bitte Ollama installieren.".into(),
                )
            }
        },
        "lmstudio" => {
            let home = lmstudio_home();
            let ports = candidate_ports(
                home.as_deref().and_then(configured_lmstudio_port),
                saved_port,
            );
            let mut found = None;
            for &port in &ports {
                if let Some(result) = probe(&client, port).await {
                    found = Some((port, result));
                    break;
                }
            }
            if found.is_none() {
                let home = home.ok_or("LM Studio wurde auf diesem PC nicht gefunden.")?;
                if !start_lmstudio(&home).await {
                    return Err("LM Studio wurde auf diesem PC nicht gefunden. Bitte LM Studio installieren und einmal öffnen.".into());
                }
                // Der eben gestartete Server kann einen anderen Port gewählt haben als vorher.
                let ports = candidate_ports(configured_lmstudio_port(&home), saved_port);
                found = wait_for(&client, &ports).await;
            }
            found
        }
        _ => return Err("Ungültiger lokaler Anbieter.".into()),
    };
    let (port, models) = found.ok_or_else(|| match provider {
        "ollama" => "Ollama läuft nicht. Bitte Ollama starten.".to_string(),
        _ => "LM Studio antwortet nicht. Bitte LM Studio öffnen und erneut versuchen.".to_string(),
    })?;
    Ok(LocalModels {
        port,
        models: models?,
        incomplete: match provider {
            "lmstudio" => lmstudio_home().map_or_else(Vec::new, |home| incomplete_models(&home)),
            _ => Vec::new(),
        },
        sizes: match provider {
            "lmstudio" => model_sizes(&lmstudio_models(port).await),
            _ => Default::default(),
        },
    })
}

/// Model names as LM Studio and Ollama write them; nothing that could act as a command option.
pub fn valid_model_id(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 200
        && !model.starts_with('-')
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._:@-".contains(c))
}

/// Ollama ist auf diesem PC installiert (Programm gefunden).
pub fn ollama_installed() -> bool {
    ollama_binary().is_some()
}

fn ollama_binary() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "ollama.exe"
    } else {
        "ollama"
    };
    let local = std::env::var_os("LOCALAPPDATA").map(|dir| {
        PathBuf::from(dir)
            .join("Programs")
            .join("Ollama")
            .join(name)
    });
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join(name));
    local.into_iter().chain(on_path).find(|path| path.is_file())
}

/// Downloads a chat model with LM Studio (`lms get`) or Ollama (`ollama pull`).
pub async fn download(provider: &str, model: &str) -> Result<(), String> {
    if !valid_model_id(model) {
        return Err("Ungültiger Modellname.".into());
    }
    let (program, args): (PathBuf, Vec<&str>) = match provider {
        "lmstudio" => (
            lmstudio_home()
                .as_deref()
                .and_then(lms_binary)
                .ok_or("LM Studio wurde auf diesem PC nicht gefunden.")?,
            vec!["get", model, "--yes"],
        ),
        "ollama" => (
            ollama_binary().ok_or("Ollama wurde auf diesem PC nicht gefunden.")?,
            vec!["pull", model],
        ),
        _ => return Err("Ungültiger lokaler Anbieter.".into()),
    };
    if provider == "ollama" && !wake_ollama().await {
        return Err("Ollama antwortet nicht. Bitte Ollama starten und erneut versuchen.".into());
    }
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    match tokio::time::timeout(DOWNLOAD_WAIT, command.status()).await {
        Ok(Ok(status)) if status.success() => Ok(()),
        Ok(Ok(_)) => Err(format!(
            "Das Modell {model} konnte nicht geladen werden. Bitte Internetverbindung und freien Speicher prüfen."
        )),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("Der Download dauert zu lange.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_model_folder_with_only_companion_files_is_incomplete() {
        let home = std::env::temp_dir().join(format!("james-incomplete-{}", std::process::id()));
        let write = |model: &str, file: &str| {
            let dir = home.join("models/lmstudio-community").join(model);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(file), b"x").unwrap();
        };
        write("Muse-30B-GGUF", "mmproj-Muse-30B.gguf");
        write("Muse-30B-GGUF", "dflash-Muse-30B-Q4_K.gguf");
        write("Qwen4-35B-GGUF", "mmproj-Qwen4-35B.gguf");
        write("Qwen4-35B-GGUF", "Qwen4-35B-Q4_K_M.gguf");
        write("Anderes", "model.safetensors");
        let found = incomplete_models(&home);
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(found, ["Muse-30B"]);
        assert!(incomplete_models(&home).is_empty());
    }

    #[test]
    fn reads_size_and_loaded_state_from_lm_studio() {
        let body = json!({"models":[
            {"key":"qwen/a","size_bytes":36981194598u64,"loaded_instances":[{"id":"qwen/a"}]},
            {"key":"b","size_bytes":5,"loaded_instances":[]}]});
        assert_eq!(model_sizes(&body)["qwen/a"], 36_981_194_598);
        assert!(is_loaded_in(&body, "qwen/a"));
        assert!(!is_loaded_in(&body, "b"));
        assert!(is_loaded_in(&json!({"error":"x"}), "b"));
        assert!(model_sizes(&json!(null)).is_empty());
    }

    #[test]
    fn ollama_context_variants_are_named_and_hidden() {
        assert_eq!(ollama_context_name("qwen3.5:4b"), "qwen3.5:4b-james");
        assert_eq!(ollama_context_name("llama3"), "llama3:latest-james");
        assert_eq!(
            ollama_context_name("llama3:latest-james"),
            "llama3:latest-james"
        );
        assert!(!is_context_variant("-james"));
        let models = chat_models(&serde_json::json!({"data": [
            {"id": "qwen3.5:4b"}, {"id": "qwen3.5:4b-james"}, {"id": "nomic-embed-text"}
        ]}))
        .unwrap();
        assert_eq!(models, vec!["qwen3.5:4b"]);
    }

    #[test]
    fn reads_port_from_lmstudio_settings() {
        assert_eq!(
            parse_port(r#"{"autoStartOnLaunch":true,"port":1235}"#),
            Some(1235)
        );
        assert_eq!(parse_port(r#"{"port":0}"#), None);
        assert_eq!(parse_port(r#"{"port":70000}"#), None);
        assert_eq!(parse_port("kaputt"), None);
    }

    #[test]
    fn tries_configured_port_first_without_duplicates() {
        assert_eq!(candidate_ports(Some(1235), 1235), vec![1235, 1234]);
        assert_eq!(candidate_ports(None, 8080), vec![8080, 1234, 1235]);
        assert_eq!(candidate_ports(Some(4000), 0), vec![4000, 1234, 1235]);
    }

    #[test]
    fn accepts_only_plain_model_names() {
        assert!(valid_model_id("qwen/qwen3.5-4b"));
        assert!(valid_model_id("qwen3.5:4b"));
        assert!(valid_model_id("qwen/qwen3.5-9b@q8_0"));
        assert!(!valid_model_id("--yes"));
        assert!(!valid_model_id("a b"));
        assert!(!valid_model_id("x;calc"));
        assert!(!valid_model_id(""));
        assert!(valid_model_id(
            "hf.co/bartowski/Llama-3.3-Nemotron-Super-49B-v1.5-GGUF:Q4_K_M"
        ));
        assert!(!valid_model_id(&"a".repeat(201)));
    }

    #[test]
    fn prefers_ollama_app_then_serve() {
        let dir = std::env::temp_dir().join(format!("james-ollama-{}", std::process::id()));
        let app_dir = dir.join("Programs").join("Ollama");
        std::fs::create_dir_all(&app_dir).unwrap();
        let bin = PathBuf::from("ollama.exe");
        let none = ollama_start_options(Some(&dir), Some(bin.clone()));
        assert_eq!(none, vec![(bin.clone(), vec!["serve"])]);
        std::fs::write(app_dir.join("ollama app.exe"), b"").unwrap();
        let both = ollama_start_options(Some(&dir), Some(bin.clone()));
        assert_eq!(both.len(), 2);
        assert!(both[0].0.ends_with("ollama app.exe") && both[0].1.is_empty());
        assert!(ollama_start_options(None, None).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_chat_models_only() {
        let body = json!({"data":[{"id":"qwen/qwen3.5-9b"},{"id":"text-embedding-nomic-embed-text-v1.5"},{"id":"qwen/qwen3.5-9b"},{"id":""}]});
        assert_eq!(
            chat_models(&body),
            Some(vec!["qwen/qwen3.5-9b".to_string()])
        );
        assert_eq!(chat_models(&json!({})), None);
    }
}
