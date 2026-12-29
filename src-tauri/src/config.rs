//! Einstellungen (ohne Geheimnisse) als JSON in %APPDATA%\Jarvis\settings.json.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::Path};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub tool_permissions: crate::security::ToolPermissions,
    /// Einmalige Umstellung auf selbstständiges Arbeiten. Fehlt das Feld (ältere Einstellungen),
    /// schaltet `load` den Selbstständig-Modus einmalig ein. Danach gilt die eigene Wahl.
    #[serde(default)]
    pub proactive: bool,
    pub user_name: String,
    pub city: String,
    /// local (eingebaute Engine) | ollama | lmstudio | chatgpt | anthropic | openai | gemini | mock
    pub provider: String,
    /// Automatik: schwere Fragen an diesen Cloud-Anbieter (chatgpt | openai | anthropic | gemini), "" = aus.
    /// Wirkt nur, wenn `provider` ein lokales Modell ist.
    pub auto_cloud: String,
    /// Speicher sparen bei Ollama-Modellen: normal | spar | extra.
    pub memory_mode: String,
    /// Gewähltes Modell je Provider.
    pub lmstudio_port: u16,
    pub models: HashMap<String, String>,
    /// Denk-Aufwand für Anthropic: low | medium | high
    pub effort: String,
    pub mic_enabled: bool,
    pub clap_activation: bool,
    /// Doppelklatschen zusätzlich zum lokalen Weckwort aktivieren.
    pub clap_with_wake: bool,
    /// „Hey James“: freihändig zuhören, sobald das Mikrofon an ist.
    pub wake_word: bool,
    /// Die einmalige Umstellung auf „immer zuhören“ ist erledigt. Fehlt das Feld (ältere Einstellungen),
    /// schaltet `load` „Hey James“ bei eingeschaltetem Mikrofon ein.
    #[serde(default)]
    pub voice_first: bool,
    /// Die einmalige Umstellung auf die eigene Stimme James ist erledigt. Fehlt das Feld (ältere Einstellungen),
    /// wechselt `load` von der bisherigen Standardstimme Martin zu James. Eine andere Wahl bleibt.
    #[serde(default)]
    pub voice_james: bool,
    /// base | small-q5 | small
    pub stt_model: String,
    /// OpenAI model used for microphone recordings.
    pub transcription_model: String,
    pub speech_pause_ms: u16,
    /// Rufname: james | ultron | friday | weekend
    pub wake_name: String,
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
    /// Stimme der Google-Sprachausgabe (Gemini), "" = passend zu `voice_gender`.
    pub google_voice: String,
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
    /// Anonyme Nutzungsstatistik für den Entwickler: "" = noch nicht gefragt, "on" = erlaubt, "off" = abgelehnt.
    /// Ändert sich nur über `telemetry_set`, nie über das Speichern der Einstellungen.
    pub telemetry: String,
    /// Zufällige Kennung nur für die Statistik; „Bei James löschen“ vergibt eine neue.
    pub telemetry_id: String,
}

impl Default for Settings {
    fn default() -> Self {
        let mut models = HashMap::new();
        models.insert("anthropic".to_string(), "claude-sonnet-5-5".to_string());
        models.insert("openai".to_string(), "gpt-6-luna".to_string());
        models.insert("local".into(), crate::engine::STANDARD_FILE.into());
        models.insert("ollama".into(), "qwen3.5:2b".into());
        models.insert("lmstudio".into(), "qwen/qwen3.5-2b".into());
        models.insert("gemini".to_string(), "gemini-2.5-flash".to_string());
        Self {
            tool_permissions: crate::security::ToolPermissions::default(),
            proactive: true,
            user_name: String::new(),
            city: String::new(),
            provider: "local".into(),
            auto_cloud: String::new(),
            memory_mode: "spar".into(),
            lmstudio_port: 1235,
            models,
            effort: "low".into(),
            mic_enabled: false,
            clap_activation: true,
            clap_with_wake: false,
            wake_word: true,
            voice_first: true,
            voice_james: true,
            stt_model: "small-q5".into(),
            transcription_model: "local".into(),
            speech_pause_ms: 1300,
            wake_name: "james".into(),
            speech_rate: 1.0,
            // Eigene lokale Stimme James: deutsche Aussprache, kein Text geht ins Netz.
            tts_engine: "james".into(),
            speak: true,
            save_history: true,
            self_learning: true,
            system_voice: String::new(),
            voice_gender: String::new(),
            elevenlabs_voice: String::new(),
            openai_voice: String::new(),
            google_voice: String::new(),
            hotkey: "Alt+J".into(),
            autostart: false,
            power_watts: 120,
            power_price: 0.3,
            setup_done: false,
            google_client_id: String::new(),
            chatgpt_client_id: String::new(),
            host_id: String::new(),
            connectors: Vec::new(),
            telemetry: String::new(),
            telemetry_id: String::new(),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        if ![
            "mock",
            "local",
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
        if !["", crate::telemetry::ON, crate::telemetry::OFF].contains(&self.telemetry.as_str())
            || self.telemetry_id.len() > 64
        {
            anyhow::bail!("Ungültige Einstellung für die Nutzungsstatistik.");
        }
        if crate::local_llm::MemoryMode::parse(&self.memory_mode).is_none() {
            anyhow::bail!("Unbekannter Sparmodus.");
        }
        if self.lmstudio_port == 0 {
            anyhow::bail!("Ungültiger Port für den lokalen Modellserver.");
        }
        if self.models.len() > 7
            || self.models.iter().any(|(name, model)| {
                ![
                    "local",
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
        if !matches!(
            self.wake_name.as_str(),
            "james" | "ultron" | "friday" | "weekend"
        ) {
            anyhow::bail!("Unbekannter Rufname.");
        }
        if !matches!(self.speech_pause_ms, 800 | 1300 | 2000) {
            anyhow::bail!("Ungültige Länge der Sprechpause.");
        }
        if ![
            "qwen",
            "james",
            "canora",
            "martin",
            "piper_hd",
            "auto",
            "elevenlabs",
            "openai",
            "google",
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
        if !crate::google_tts::valid_voice(&self.google_voice) {
            anyhow::bail!("Unbekannte Google-Stimme.");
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
        // Editoren unter Windows schreiben oft eine BOM an den Anfang; sie gehört nicht zum JSON.
        Ok(contents) => serde_json::from_str(contents.trim_start_matches('\u{feff}'))
            .map(voice_first)
            .map(voice_james)
            .map(proactive_agent)
            .with_context(|| {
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

/// Einmalig: Wer das Mikrofon nutzt, bekommt „Hey James“ (immer zuhören). Danach gilt die eigene Wahl.
fn voice_first(mut settings: Settings) -> Settings {
    if !settings.voice_first {
        settings.wake_word |= settings.mic_enabled;
        settings.voice_first = true;
    }
    settings
}

/// Einmalig: Wer noch die alte Standardstimme Martin hatte, bekommt die eigene Stimme James.
fn voice_james(mut settings: Settings) -> Settings {
    if !settings.voice_james {
        if ["martin", "auto", ""].contains(&settings.tts_engine.as_str()) {
            settings.tts_engine = "james".into();
        }
        settings.voice_james = true;
    }
    settings
}

/// Einmalig: Wer noch den alten, vorsichtigen Standard hatte, bekommt den Selbstständig-Modus
/// (kein Freigabe-Klick für harmlose Aktionen). Danach gilt die eigene Wahl.
fn proactive_agent(mut settings: Settings) -> Settings {
    if !settings.proactive {
        settings.tool_permissions.auto = true;
        settings.proactive = true;
    }
    settings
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
    fn older_settings_switch_to_always_listening_once() {
        let old: Settings =
            serde_json::from_str(r#"{"mic_enabled":true,"wake_word":false}"#).unwrap();
        assert!(!old.voice_first);
        let migrated = voice_first(old);
        assert!(migrated.wake_word && migrated.voice_first);
        // Danach bleibt ein ausgeschaltetes „Hey James“ aus.
        let chosen = Settings {
            wake_word: false,
            ..migrated
        };
        assert!(!voice_first(chosen).wake_word);
        // Ohne Mikrofon wird nichts eingeschaltet.
        let quiet: Settings =
            serde_json::from_str(r#"{"mic_enabled":false,"wake_word":false}"#).unwrap();
        assert!(!voice_first(quiet).wake_word);
        assert!(Settings::default().wake_word && Settings::default().voice_first);
    }

    #[test]
    fn older_settings_switch_from_martin_to_james_once() {
        let old: Settings = serde_json::from_str(r#"{"tts_engine":"martin"}"#).unwrap();
        assert!(!old.voice_james);
        let migrated = voice_james(old);
        assert_eq!(migrated.tts_engine, "james");
        assert!(migrated.voice_james);
        // Danach bleibt eine bewusste Wahl von Martin bestehen.
        let chosen = Settings {
            tts_engine: "martin".into(),
            ..migrated
        };
        assert_eq!(voice_james(chosen).tts_engine, "martin");
        // Andere Stimmen werden nicht angetastet.
        let qwen: Settings = serde_json::from_str(r#"{"tts_engine":"qwen"}"#).unwrap();
        assert_eq!(voice_james(qwen).tts_engine, "qwen");
        assert_eq!(Settings::default().tts_engine, "james");
        assert!(Settings::default().validate().is_ok());
    }

    #[test]
    fn older_settings_become_proactive_once() {
        let old: Settings = serde_json::from_str(r#"{"tool_permissions":{"auto":false}}"#).unwrap();
        assert!(!old.proactive && !old.tool_permissions.auto);
        let migrated = proactive_agent(old);
        assert!(migrated.proactive && migrated.tool_permissions.auto);
        // Danach bleibt ein bewusst ausgeschalteter Selbstständig-Modus aus.
        let chosen = Settings {
            tool_permissions: crate::security::ToolPermissions {
                auto: false,
                ..Default::default()
            },
            ..migrated
        };
        assert!(!proactive_agent(chosen).tool_permissions.auto);
        // Neue Installationen starten selbstständig.
        assert!(Settings::default().proactive && Settings::default().tool_permissions.auto);
    }

    #[test]
    fn unknown_or_missing_fields_fall_back_to_defaults() {
        let s: Settings = serde_json::from_str(r#"{"city":"Wien","gibt_es_nicht":1}"#).unwrap();
        assert_eq!(s.city, "Wien");
        assert_eq!(s.provider, "local");
        assert_eq!(s.model_for("local"), "Qwen3.5-2B-Q4_K_M.gguf");
        assert_eq!(s.model_for("lmstudio"), "qwen/qwen3.5-2b");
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

    #[test]
    fn settings_with_a_windows_bom_still_load() {
        let path = std::env::temp_dir().join(format!("jarvis-bom-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&path, "\u{feff}{\"user_name\":\"Test\"}").unwrap();
        assert_eq!(load(&path).unwrap().user_name, "Test");
        let _ = std::fs::remove_file(path);
    }
}
