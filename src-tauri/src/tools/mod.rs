//! Tool-Registry: ein einheitliches Format für alle Fähigkeiten.
//! Jedes Tool hat Name, Beschreibung, JSON-Schema, Risikostufe und eine run-Funktion.

pub mod basic;
pub mod weather;

use crate::agent::providers::ToolSpec;
use crate::db::Db;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::Arc;

/// Wie gefährlich ein Tool ist. Riskantes braucht erst die Zustimmung des Nutzers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    /// Läuft sofort (lesen, anzeigen).
    Safe,
    /// Braucht ein "Ja" (Befehl ausführen, löschen, senden, herunterfahren).
    Confirm,
}

/// Ergebnis eines Tool-Laufs.
#[derive(Default, Clone, Debug)]
pub struct Outcome {
    /// Kurzer Text fürs Modell (geht zurück in den Verlauf).
    pub summary: String,
    /// Optionales Panel für die Oberfläche: (kind, title, data).
    pub panel: Option<(String, String, Value)>,
}

impl Outcome {
    pub fn text(summary: impl Into<String>) -> Self {
        Self { summary: summary.into(), panel: None }
    }
    pub fn with_panel(mut self, kind: &str, title: &str, data: Value) -> Self {
        self.panel = Some((kind.into(), title.into(), data));
        self
    }
}

/// Umgebung, die ein Tool beim Laufen bekommt.
pub struct ToolCtx {
    pub db: Arc<Db>,
    pub http: reqwest::Client,
    pub city: String,
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }
    fn risk(&self) -> Risk {
        Risk::Safe
    }
    /// Kurzer, menschenlesbarer Text für Aktivitäts-Feed und Bestätigung.
    fn label(&self, _args: &Value) -> String {
        self.name().to_string()
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome>;
}

pub struct Registry {
    tools: Vec<Arc<dyn Tool>>,
}

impl Registry {
    /// Alle Standard-Tools.
    pub fn standard() -> Self {
        let tools: Vec<Arc<dyn Tool>> = vec![
            Arc::new(basic::Clock),
            Arc::new(basic::AddNote),
            Arc::new(basic::ListNotes),
            Arc::new(basic::Calc),
            Arc::new(weather::GetWeather),
        ];
        Self { tools }
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.iter().find(|t| t.name() == name).cloned()
    }

    /// Schemas zum Anbieten an das Modell.
    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools
            .iter()
            .map(|t| ToolSpec {
                name: t.name().to_string(),
                description: t.description().to_string(),
                parameters: t.parameters(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_exposes_specs_and_lookup() {
        let r = Registry::standard();
        assert!(r.get("get_weather").is_some());
        assert!(r.get("gibt_es_nicht").is_none());
        let specs = r.specs();
        assert!(specs.iter().any(|s| s.name == "clock"));
        assert!(specs.iter().any(|s| s.name == "add_note"));
    }

    #[test]
    fn weather_is_safe_no_confirm() {
        let r = Registry::standard();
        assert_eq!(r.get("get_weather").unwrap().risk(), Risk::Safe);
    }
}
