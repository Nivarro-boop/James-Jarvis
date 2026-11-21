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
        .filter(|id| !id.to_ascii_lowercase().contains("embed"))
        .filter(|id| !id.trim().is_empty() && id.len() <= 200 && !id.chars().any(char::is_control))
        .map(String::from)
        .collect();
    ids.sort();
    ids.dedup();
    Some(ids)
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

/// Finds the server for `provider` and lists its chat models.
pub async fn discover(provider: &str, saved_port: u16) -> Result<LocalModels, String> {
    let client = client()?;
    let found = match provider {
        "ollama" => probe(&client, OLLAMA_PORT).await.map(|r| (OLLAMA_PORT, r)),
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
        && model.len() <= 120
        && !model.starts_with('-')
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._:@-".contains(c))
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
