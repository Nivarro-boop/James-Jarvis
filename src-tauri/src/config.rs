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
    /// Gewähltes Modell je Provider.
    pub models: HashMap<String, String>,
    /// Denk-Aufwand für Anthropic: low | medium | high
    pub effort: String,
    pub mic_enabled: bool,
    pub wake_word: bool,
    /// base | small-q5 | small
    pub stt_model: String,
    /// OpenAI model used for microphone recordings.
    pub transcription_model: String,
    /// auto | elevenlabs | openai | piper | system
    pub tts_engine: String,
    pub speak: bool,
    /// Gespräche lokal speichern, damit sie nach einem Neustart weitergehen können.
    pub save_history: bool,
    pub system_voice: String,
    /// Gewünschte Stimme: "" (automatisch) | female | male
    pub voice_gender: String,
    pub elevenlabs_voice: String,
    pub openai_voice: String,
    pub hotkey: String,
    pub autostart: bool,
    pub setup_done: bool,
    pub google_client_id: String,
    /// Von OpenAI beim ersten Login ausgestellte Client-ID (kein Geheimnis).
    pub chatgpt_client_id: String,
    /// Zufällige Installations-ID für Sign in with ChatGPT (kein Geheimnis).
    pub host_id: String,
}

impl Default for Settings {
    fn default() -> Self {
        let mut models = HashMap::new();
        models.insert("anthropic".to_string(), "claude-sonnet-5-5".to_string());
        models.insert("openai".to_string(), "gpt-6-luna".to_string());
        models.insert("ollama".into(), "qwen2.5:7b".into());
        models.insert("gemini".to_string(), "gemini-2.5-flash".to_string());
        Self {
            tool_permissions: crate::security::ToolPermissions::default(),
            user_name: String::new(),
            city: String::new(),
            provider: "chatgpt".into(),
            models,
            effort: "low".into(),
            mic_enabled: false,
            wake_word: false,
            stt_model: "small-q5".into(),
            transcription_model: "gpt-transcribe".into(),
            tts_engine: "auto".into(),
            speak: true,
            save_history: true,
            system_voice: String::new(),
            voice_gender: String::new(),
            elevenlabs_voice: String::new(),
            openai_voice: String::new(),
            hotkey: "Alt+J".into(),
            autostart: false,
            setup_done: false,
            google_client_id: String::new(),
            chatgpt_client_id: String::new(),
            host_id: String::new(),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        if !["mock", "ollama", "openai", "anthropic", "gemini", "chatgpt"]
            .contains(&self.provider.as_str())
        {
            anyhow::bail!("Unbekannter KI-Anbieter.");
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
        if self.models.len() > 5
            || self.models.iter().any(|(name, model)| {
                !["ollama", "openai", "anthropic", "gemini", "chatgpt"].contains(&name.as_str())
                    || model.len() > 200
                    || model.chars().any(char::is_control)
            })
        {
            anyhow::bail!("Ungültige Modellkonfiguration.");
        }
        if !["gpt-transcribe", "whisper-1"].contains(&self.transcription_model.as_str()) {
            anyhow::bail!("Unbekanntes Sprachmodell.");
        }
        if !["auto", "elevenlabs", "openai", "piper", "system"].contains(&self.tts_engine.as_str())
        {
            anyhow::bail!("Unbekannte Sprachausgabe.");
        }
        if !["", "female", "male"].contains(&self.voice_gender.as_str()) {
            anyhow::bail!("Unbekannte Stimmwahl.");
        }
        if !crate::tts::valid_voice(&self.openai_voice) {
            anyhow::bail!("Unbekannte OpenAI-Stimme.");
        }
        if serde_json::to_vec(self)?.len() > 16_000 {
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
        assert_eq!(s.provider, "chatgpt");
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
        let mut s = Settings::default();
        s.user_name = "Test".into();
        save(&path, &s).unwrap();
        assert_eq!(load(&path).unwrap(), s);
        let _ = std::fs::remove_dir_all(dir);
    }
}
