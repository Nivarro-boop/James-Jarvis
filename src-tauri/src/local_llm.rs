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
        ".internal/http-server-config.json",
    ]
    .iter()
    .find_map(|rel| parse_port(&std::fs::read_to_string(home.join(rel)).ok()?))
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

/// Kontext, mit dem James Ollama-Modelle nutzt; Ollama selbst beginnt mit 4096 Tokens und schneidet
/// sonst Systemprompt und Werkzeuge ab.
pub const OLLAMA_CONTEXT: u32 = 16384;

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

/// Varianten mit großem Kontext, die in diesem Programmlauf schon angelegt wurden.
static READY: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);

/// Nach dem Löschen eines Modells: Die Variante wird beim nächsten Gebrauch neu angelegt.
pub fn forget_context_model(variant: &str) {
    READY.lock().unwrap().remove(variant);
}

/// Legt einmal je Modell die Variante mit großem Kontext an (`/api/create`) und liefert ihren Namen.
/// Klappt das nicht, bleibt es beim Originalmodell.
pub async fn ollama_context_model(model: &str) -> String {
    if !valid_model_id(model) || is_context_variant(model) {
        return model.to_string();
    }
    let variant = ollama_context_name(model);
    if READY.lock().unwrap().contains(&variant) {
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
                                   "parameters": { "num_ctx": OLLAMA_CONTEXT }, "stream": false }))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success());
    if !created {
        return model.to_string();
    }
    READY.lock().unwrap().insert(variant.clone());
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

/// Starts Ollama without a window and without waiting for it to end.
fn start_ollama() -> bool {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    for (program, args) in ollama_start_options(local.as_deref(), ollama_binary()) {
        let mut command = std::process::Command::new(program);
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

/// Wie lange Ollama das vorgeladene Modell im Grafikspeicher hält.
const WARM_KEEP_ALIVE: &str = "30m";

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
        .json(&serde_json::json!({ "model": variant, "keep_alive": WARM_KEEP_ALIVE }))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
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
