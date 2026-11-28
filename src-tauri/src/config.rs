//! Einstellungen (ohne Geheimnisse) als JSON in %APPDATA%\Jarvis\settings.json.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::Path};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub tool_permissions: crate::security::ToolPermissions,
    pub user_name: String,
    pub city: String,
    /// chatgpt | anthropic | openai | gemini | mock
    pub provider: String,
    /// Automatik: schwere Fragen an diesen Cloud-Anbieter (chatgpt | openai | anthropic | gemini), "" = aus.
    /// Wirkt nur, wenn `provider` ein lokales Modell ist.
    pub auto_cloud: String,
    /// Gewähltes Modell je Provider.
    pub lmstudio_port: u16,
    pub models: HashMap<String, String>,
    /// Denk-Aufwand für Anthropic: low | medium | high
    pub effort: String,
    pub mic_enabled: bool,
    pub clap_activation: bool,
    pub wake_word: bool,
    /// base | small-q5 | small
    pub stt_model: String,
    /// OpenAI model used for microphone recordings.
    pub transcription_model: String,
    pub speech_pause_ms: u16,
    pub speech_rate: f64,
    pub tts_engine: String,
    pub speak: bool,
    /// Gespräche lokal speichern, damit sie nach einem Neustart weitergehen können.
    pub save_history: bool,
    /// Nach Aufgaben im Hintergrund prüfen, was James lernen kann (Fakten, Fähigkeiten).
    pub self_learning: bool,
    pub system_voice: String,
    /// Gewünschte Stimme: "" (automatisch) | female | male
    pub voice_gender: String,
    pub elevenlabs_voice: String,
    pub openai_voice: String,
    pub hotkey: String,
    pub autostart: bool,
    /// Verbrauchsanzeige: Leistung des PCs beim Rechnen in Watt (5 bis 3000).
    pub power_watts: i64,
    /// Strompreis in Euro je kWh (0 bis 5).
    pub power_price: f64,
    pub setup_done: bool,
    pub google_client_id: String,
    /// Von OpenAI beim ersten Login ausgestellte Client-ID (kein Geheimnis).
    pub chatgpt_client_id: String,
    /// Zufällige Installations-ID für Sign in with ChatGPT (kein Geheimnis).
    pub host_id: String,
    /// Verbindungen zu anderen Apps (MCP). Zugangsschlüssel liegen im geschützten Speicher.
    pub connectors: Vec<crate::connectors::Connector>,
}

impl Default for Settings {
    fn default() -> Self {
        let mut models = HashMap::new();
        models.insert("anthropic".to_string(), "claude-sonnet-5-5".to_string());
        models.insert("openai".to_string(), "gpt-6-luna".to_string());
        models.insert("ollama".into(), "qwen3.5:4b".into());
        models.insert("lmstudio".into(), "qwen/qwen3.5-4b".into());
        models.insert("gemini".to_string(), "gemini-2.5-flash".to_string());
        Self {
            tool_permissions: crate::security::ToolPermissions::default(),
            user_name: String::new(),
            city: String::new(),
            provider: "lmstudio".into(),
            auto_cloud: String::new(),
            lmstudio_port: 1235,
            models,
            effort: "low".into(),
            mic_enabled: false,
            clap_activation: true,
            wake_word: false,
            stt_model: "small-q5".into(),
            transcription_model: "local".into(),
            speech_pause_ms: 1300,
            speech_rate: 1.0,
            // Lokale Piper-Stimme: klingt natürlich und sendet keinen Text ins Netz.
            tts_engine: "martin".into(),
            speak: true,
            save_history: true,
            self_learning: true,
            system_voice: String::new(),
            voice_gender: String::new(),
            elevenlabs_voice: String::new(),
            openai_voice: String::new(),
            hotkey: "Alt+J".into(),
            autostart: false,
            power_watts: 120,
            power_price: 0.3,
            setup_done: false,
            google_client_id: String::new(),
            chatgpt_client_id: String::new(),
            host_id: String::new(),
            connectors: Vec::new(),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        if ![
            "mock",
            "ollama",
            "lmstudio",
            "openai",
            "anthropic",
            "gemini",
            "chatgpt",
        ]
        .contains(&self.provider.as_str())
        {
            anyhow::bail!("Unbekannter KI-Anbieter.");
        }
        if !self.auto_cloud.is_empty()
            && !crate::router::CLOUD_PROVIDERS.contains(&self.auto_cloud.as_str())
        {
            anyhow::bail!("Unbekannter Cloud-Anbieter für die Automatik.");
        }
        for (label, value, limit) in [
            ("Name", self.user_name.as_str(), 200),
            ("Stadt", self.city.as_str(), 200),
            ("Hotkey", self.hotkey.as_str(), 80),
            ("Stimme", self.system_voice.as_str(), 500),
        ] {
            if value.len() > limit || value.chars().any(char::is_control) {
                anyhow::bail!("{label} ist ungültig oder zu lang.");
            }
        }
        if self.lmstudio_port == 0 {
            anyhow::bail!("Ungültiger Port für den lokalen Modellserver.");
        }
        if self.models.len() > 6
            || self.models.iter().any(|(name, model)| {
                ![
                    "ollama",
                    "lmstudio",
                    "openai",
                    "anthropic",
                    "gemini",
                    "chatgpt",
                ]
                .contains(&name.as_str())
                    || model.len() > 200
                    || model.chars().any(char::is_control)
            })
        {
            anyhow::bail!("Ungültige Modellkonfiguration.");
        }
        if !["local", "gpt-transcribe", "whisper-1"].contains(&self.transcription_model.as_str()) {
            anyhow::bail!("Unbekanntes Sprachmodell.");
        }
        if !(0.75..=1.5).contains(&self.speech_rate) {
            anyhow::bail!("Ungültiges Sprechtempo.");
        }
        if !matches!(self.speech_pause_ms, 800 | 1300 | 2000) {
            anyhow::bail!("Ungültige Länge der Sprechpause.");
        }
        if ![
            "qwen",
            "canora",
            "martin",
            "piper_hd",
            "auto",
            "elevenlabs",
            "openai",
            "piper",
            "system",
        ]
        .contains(&self.tts_engine.as_str())
        {
            anyhow::bail!("Unbekannte Sprachausgabe.");
        }
        if !["", "female", "male"].contains(&self.voice_gender.as_str()) {
            anyhow::bail!("Unbekannte Stimmwahl.");
        }
        if !crate::tts::valid_voice(&self.openai_voice) {
            anyhow::bail!("Unbekannte OpenAI-Stimme.");
        }
        if !(5..=3000).contains(&self.power_watts) {
            anyhow::bail!("Die Leistung des PCs muss zwischen 5 und 3000 Watt liegen.");
        }
        if !(0.0..=5.0).contains(&self.power_price) {
            anyhow::bail!("Der Strompreis muss zwischen 0 und 5 Euro je kWh liegen.");
        }
        crate::connectors::validate(&self.connectors)?;
        if serde_json::to_vec(self)?.len() > 64_000 {
            anyhow::bail!("Einstellungen sind zu groß.");
        }
        Ok(())
    }
    pub fn model_for(&self, provider: &str) -> String {
        self.models.get(provider).cloned().unwrap_or_default()
    }
}

pub fn load(path: &Path) -> Result<Settings> {
    match fs::read_to_string(path) {
        Ok(contents) => serde_json::from_str(&contents).with_context(|| {
            format!(
                "Einstellungsdatei {} ist ungültig und wurde nicht überschrieben",
                path.display()
            )
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(error).with_context(|| {
            format!(
                "Einstellungen aus {} konnten nicht gelesen werden",
                path.display()
            )
        }),
    }
}

pub fn save(path: &Path, settings: &Settings) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(settings)?)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_or_missing_fields_fall_back_to_defaults() {
        let s: Settings = serde_json::from_str(r#"{"city":"Wien","gibt_es_nicht":1}"#).unwrap();
        assert_eq!(s.city, "Wien");
        assert_eq!(s.provider, "lmstudio");
        assert_eq!(s.model_for("lmstudio"), "qwen/qwen3.5-4b");
        assert_eq!(s.speech_pause_ms, 1300);
        assert_eq!(s.model_for("anthropic"), "claude-sonnet-5-5");
        assert_eq!(s.model_for("openai"), "gpt-6-luna");
    }

    #[test]
    fn corrupt_settings_are_reported_not_reset() {
        let dir = std::env::temp_dir().join(format!("jarvis-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, b"{ invalid").unwrap();
        assert!(load(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{ invalid");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_settings_use_defaults() {
        let path = std::env::temp_dir().join(format!("jarvis-missing-{}", uuid::Uuid::new_v4()));
        assert_eq!(load(&path).unwrap(), Settings::default());
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("jarvis-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings.json");
        let s = Settings {
            user_name: "Test".into(),
            speech_pause_ms: 2000,
            ..Settings::default()
        };
        save(&path, &s).unwrap();
        assert_eq!(load(&path).unwrap(), s);
        let _ = std::fs::remove_dir_all(dir);
    }
}
