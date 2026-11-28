//! Local voice server with Qwen3-TTS on this PC's graphics card.
//!
//! The Python environment lives in `%LOCALAPPDATA%\James\voice-server\.venv`. James writes the
//! server script there, starts it on a random port of 127.0.0.1 with a random token and talks
//! to it over HTTP. The server ends itself when James ends, so it never keeps the graphics memory.

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCRIPT: &str = include_str!("../../voice-server/server.py");
/// Kleines Modell: klingt ähnlich, braucht aber nur etwa 2 GB Grafikspeicher statt 4,5 GB,
/// damit das Chatmodell in LM Studio daneben Platz hat.
pub const MODEL: &str = "Qwen/Qwen3-TTS-12Hz-0.6B-CustomVoice";
const MAX_TEXT: usize = 2000;
/// PyTorch mit CUDA 13.2: läuft mit aktuellen NVIDIA-Treibern auch auf Karten wie der RTX 3050.
const TORCH: &str = "torch==2.15.0";
const TORCH_INDEX: &str = "https://download.pytorch.org/whl/cu132";
/// The first start downloads and loads the model; later starts take some seconds.
const READY_WAIT: Duration = Duration::from_secs(600);
/// Beim Sprechen nur kurz warten: lädt das Modell noch, kommt sofort eine klare Meldung.
const SPEAK_WAIT: Duration = Duration::from_secs(15);
const LOG: &str = "server.log";

/// Letzte nicht leere Zeilen der Fehlerausgabe, höchstens `max` Zeichen.
fn tail(text: &str, max: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(5);
    let joined = lines[start..].join(" | ");
    let count = joined.chars().count();
    joined.chars().skip(count.saturating_sub(max)).collect()
}

fn crash_message(code: Option<i32>, log: &str) -> String {
    let code = code.map_or_else(|| "unbekannt".to_string(), |c| c.to_string());
    let last = tail(log, 400);
    if last.is_empty() {
        format!("Der Stimm-Server ist abgestürzt (Code {code}).")
    } else {
        format!("Der Stimm-Server ist abgestürzt (Code {code}): {last}")
    }
}

#[derive(Serialize, Default)]
pub struct Status {
    pub installed: bool,
    pub running: bool,
    pub ready: bool,
    pub device: String,
    pub error: String,
}

struct Running {
    child: tokio::process::Child,
    port: u16,
    token: String,
}

pub struct VoiceServer {
    running: tokio::sync::Mutex<Option<Running>>,
    http: reqwest::Client,
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|dir| PathBuf::from(dir).join("James").join("voice-server"))
}

fn python(home: &Path) -> PathBuf {
    home.join(".venv").join("Scripts").join("python.exe")
}

pub fn installed() -> bool {
    home().is_some_and(|home| python(&home).is_file() && home.join(".installed").is_file())
}

/// Speaker of the model for the chosen gender.
pub fn speaker(gender: &str) -> &'static str {
    if gender == "female" {
        "Serena"
    } else {
        "Ryan"
    }
}

fn hidden(command: &mut tokio::process::Command) {
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let _ = command;
}

fn find_uv() -> Option<PathBuf> {
    let name = if cfg!(windows) { "uv.exe" } else { "uv" };
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join(name));
    let known = ["USERPROFILE", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(|var| {
            std::env::var_os(var).map(|dir| {
                let dir = PathBuf::from(dir);
                if var == "USERPROFILE" {
                    dir.join(".local").join("bin").join(name)
                } else {
                    dir.join("Programs").join("uv").join(name)
                }
            })
        });
    on_path.chain(known).find(|path| path.is_file())
}

async fn run(program: &Path, args: &[&str], dir: &Path) -> Result<()> {
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    hidden(&mut command);
    let output = command
        .output()
        .await
        .with_context(|| format!("{} konnte nicht gestartet werden", program.display()))?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        let last = text
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        bail!(
            "Einrichtung fehlgeschlagen: {}",
            last.chars().take(300).collect::<String>()
        );
    }
    Ok(())
}

/// Sets up Python 3.12, qwen-tts and PyTorch with CUDA (several GB, takes minutes).
pub async fn install() -> Result<()> {
    let home = home().ok_or_else(|| anyhow!("Kein App-Datenordner gefunden."))?;
    std::fs::create_dir_all(&home)?;
    let uv = find_uv().ok_or_else(|| {
        anyhow!("Für die Einrichtung fehlt das Programm uv. Installiere es mit „winget install astral-sh.uv“ und versuche es erneut.")
    })?;
    let py = python(&home);
    let py = py.to_string_lossy();
    run(
        &uv,
        &["venv", "--python", "3.12", "--allow-existing", ".venv"],
        &home,
    )
    .await?;
    run(
        &uv,
        &["pip", "install", "--python", &py, "qwen-tts", "soundfile"],
        &home,
    )
    .await?;
    // qwen-tts zieht PyTorch ohne Grafikkarten-Unterstützung; danach kommt die CUDA-Version.
    run(
        &uv,
        &[
            "pip",
            "install",
            "--python",
            &py,
            "--reinstall-package",
            "torch",
            "--reinstall-package",
            "torchaudio",
            TORCH,
            "torchaudio",
            "--index-url",
            TORCH_INDEX,
        ],
        &home,
    )
    .await?;
    std::fs::write(home.join(".installed"), MODEL)?;
    Ok(())
}

impl VoiceServer {
    pub fn new() -> Self {
        Self {
            running: tokio::sync::Mutex::new(None),
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(120))
                .build()
                .expect("HTTP client"),
        }
    }

    /// Starts the server if it is not running and returns its port and token.
    async fn ensure(&self) -> Result<(u16, String)> {
        let mut running = self.running.lock().await;
        if let Some(server) = running.as_mut() {
            match server.child.try_wait()? {
                None => return Ok((server.port, server.token.clone())),
                Some(exit) => {
                    // Nicht still neu starten: den echten Fehler zeigen.
                    *running = None;
                    let log = home()
                        .and_then(|home| std::fs::read(home.join(LOG)).ok())
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                        .unwrap_or_default();
                    bail!(crash_message(exit.code(), &log));
                }
            }
        }
        let home = home().ok_or_else(|| anyhow!("Kein App-Datenordner gefunden."))?;
        if !installed() {
            bail!("Die Qwen-Stimme ist noch nicht eingerichtet.");
        }
        let script = home.join("server.py");
        std::fs::write(&script, SCRIPT)?;
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let mut command = tokio::process::Command::new(python(&home));
        command
            .arg("-u")
            .arg(&script)
            .args([
                "--port",
                &port.to_string(),
                "--token",
                &token,
                "--model",
                MODEL,
            ])
            .args(["--parent", &std::process::id().to_string()])
            .current_dir(&home)
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(
                std::fs::File::create(home.join(LOG))
                    .map(std::process::Stdio::from)
                    .unwrap_or_else(|_| std::process::Stdio::null()),
            )
            .kill_on_drop(true);
        hidden(&mut command);
        let child = command
            .spawn()
            .context("Der Stimm-Server konnte nicht starten")?;
        *running = Some(Running {
            child,
            port,
            token: token.clone(),
        });
        Ok((port, token))
    }

    async fn health(&self, port: u16, token: &str) -> Option<serde_json::Value> {
        let response = self
            .http
            .get(format!("http://127.0.0.1:{port}/health"))
            .bearer_auth(token)
            .timeout(Duration::from_secs(3))
            .send()
            .await
            .ok()?;
        response.json().await.ok()
    }

    pub async fn status(&self) -> Status {
        let mut status = Status {
            installed: installed(),
            ..Status::default()
        };
        let current = {
            let mut running = self.running.lock().await;
            match running.as_mut() {
                Some(server) => match server.child.try_wait() {
                    Ok(None) => Some((server.port, server.token.clone())),
                    _ => None,
                },
                None => None,
            }
        };
        if let Some((port, token)) = current {
            status.running = true;
            if let Some(health) = self.health(port, &token).await {
                status.ready = health["ready"].as_bool().unwrap_or(false);
                status.device = health["device"].as_str().unwrap_or("").into();
                status.error = health["error"].as_str().unwrap_or("").into();
            }
        }
        status
    }

    /// Starts the server and waits until the model is loaded.
    pub async fn start(&self) -> Result<()> {
        self.wait_ready(READY_WAIT, "Die Qwen-Stimme lädt zu lange.")
            .await
    }

    async fn wait_ready(&self, wait: Duration, late: &str) -> Result<()> {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let (port, token) = self.ensure().await?;
            if let Some(health) = self.health(port, &token).await {
                if health["ready"].as_bool() == Some(true) {
                    return Ok(());
                }
                if let Some(error) = health["error"].as_str().filter(|e| !e.is_empty()) {
                    // Ein Ladefehler ist für diesen Prozess endgültig. Der nächste Start darf es neu versuchen.
                    let mut running = self.running.lock().await;
                    if running.as_ref().is_some_and(|server| server.token == token) {
                        if let Some(mut server) = running.take() {
                            let _ = server.child.kill().await;
                        }
                    }
                    bail!("Die Qwen-Stimme konnte nicht laden: {error}");
                }
            }
            if tokio::time::Instant::now() >= deadline {
                bail!("{late}");
            }
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
    }

    /// Speaks `text` and returns WAV audio.
    pub async fn speak(&self, text: &str, speaker: &str) -> Result<Vec<u8>> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_TEXT {
            bail!("Der Text ist leer oder zu lang.");
        }
        self.wait_ready(
            SPEAK_WAIT,
            "Die Qwen-Stimme lädt noch. Bitte gleich noch einmal versuchen.",
        )
        .await?;
        let (port, token) = self.ensure().await?;
        let response = self
            .http
            .post(format!("http://127.0.0.1:{port}/speak"))
            .bearer_auth(&token)
            .json(&serde_json::json!({"text": text, "speaker": speaker, "language": "German"}))
            .send()
            .await?;
        if !response.status().is_success() {
            let body: serde_json::Value = response.json().await.unwrap_or_default();
            bail!(
                "Qwen-Stimme: {}",
                body["error"].as_str().unwrap_or("unbekannter Fehler")
            );
        }
        Ok(response.bytes().await?.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_message_shows_code_and_tail() {
        let log = "a

b
c
d
e
Traceback
CUDA error
";
        let text = crash_message(Some(1), log);
        assert!(text.contains("Code 1"));
        assert!(text.ends_with("CUDA error"));
        assert!(!text.contains("a |"));
        assert_eq!(
            crash_message(None, ""),
            "Der Stimm-Server ist abgestürzt (Code unbekannt)."
        );
    }

    #[test]
    fn tail_is_clipped() {
        let long = "x".repeat(1000);
        assert_eq!(tail(&long, 400).chars().count(), 400);
    }
}
