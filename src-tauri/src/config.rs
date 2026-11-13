//! Einstellungen (ohne Geheimnisse) als JSON in %APPDATA%\Jarvis\settings.json.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::Path};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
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
    /// auto | elevenlabs | openai | system
    pub tts_engine: String,
    pub speak: bool,
    pub system_voice: String,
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
        models.insert("anthropic".to_string(), "claude-opus-5-5".to_string());
        Self {
            user_name: String::new(),
            city: String::new(),
            provider: "chatgpt".into(),
            models,
            effort: "low".into(),
            mic_enabled: true,
            wake_word: true,
            stt_model: "small-q5".into(),
            tts_engine: "auto".into(),
            speak: true,
            system_voice: String::new(),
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
    pub fn model_for(&self, provider: &str) -> String {
        self.models.get(provider).cloned().unwrap_or_default()
    }
}

pub fn load(path: &Path) -> Settings {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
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
        assert_eq!(s.model_for("anthropic"), "claude-opus-5-5");
        assert_eq!(s.model_for("openai"), "");
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("jarvis-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings.json");
        let mut s = Settings::default();
        s.user_name = "Test".into();
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);
        let _ = std::fs::remove_dir_all(dir);
    }
}
