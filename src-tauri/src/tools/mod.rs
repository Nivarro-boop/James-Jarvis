//! Tool-Registry: ein einheitliches Format für alle Fähigkeiten.
//! Jedes Tool hat Name, Beschreibung, JSON-Schema, Risikostufe und eine run-Funktion.

pub mod autopilot;
pub mod basic;
pub mod delegate;
pub mod earnings;
pub mod everyday;
mod expr;
pub mod extended;
pub mod flashcards;
pub mod google_more;
pub mod google_tools;
pub mod memory;
pub mod paid_work;
pub mod schedule;
pub mod skills;
pub mod system;
pub mod weather;
pub mod web;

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
    /// JPEG-Bild fürs Modell, z. B. ein Bildschirmfoto. Anbieter ohne Bildverständnis lassen es weg.
    pub image_jpeg: Option<Vec<u8>>,
}

impl Outcome {
    pub fn text(summary: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            panel: None,
            image_jpeg: None,
        }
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
    pub permissions: crate::security::ToolPermissions,
    pub provider_name: String,
    pub secrets: Arc<crate::secrets::Secrets>,
    /// Dienste des Hauptprogramms (Autopilot); nur im Hauptagenten gesetzt.
    pub services: Option<Arc<dyn Services>>,
}

/// Was Werkzeuge vom laufenden Programm brauchen, aber nicht selbst besitzen.
#[async_trait]
pub trait Services: Send + Sync {
    /// Autopilot: "start" (mit Sekunden), "status", "stop" oder "check". Liefert seinen Zustand.
    async fn autopilot(&self, action: &str, seconds: Option<i64>) -> anyhow::Result<Value>;
    /// Money Engine: "status" oder "run". Liefert ihren Zustand.
    async fn money_engine(&self, action: &str) -> anyhow::Result<Value>;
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
    /// Werkzeuge verbundener Apps; sie ändern sich, wenn der Nutzer Verbindungen anpasst.
    connectors: Option<Arc<crate::connectors::Hub>>,
}

impl Registry {
    /// Alle Standard-Tools.
    pub fn standard() -> Self {
        let tools: Vec<Arc<dyn Tool>> = vec![
            Arc::new(basic::Clock),
            Arc::new(earnings::Research),
            Arc::new(paid_work::Plan),
            Arc::new(paid_work::PayoutOptions),
            Arc::new(basic::AddNote),
            Arc::new(basic::ListNotes),
            Arc::new(basic::Calc),
            Arc::new(weather::GetWeather),
            Arc::new(extended::SystemInfo),
            Arc::new(extended::OpenApp),
            Arc::new(extended::OpenWebSearch),
            Arc::new(extended::SearchWeb),
            Arc::new(extended::ReadWikipedia),
            Arc::new(extended::OpenLink),
            Arc::new(extended::MusicSearch),
            Arc::new(extended::MediaControl),
            Arc::new(extended::AddTask),
            Arc::new(extended::AddTaskList),
            Arc::new(extended::ListTasks),
            Arc::new(extended::CompleteTask),
            Arc::new(extended::AddIncome),
            Arc::new(extended::ListIncome),
            Arc::new(web::WebSearch),
            Arc::new(web::ReadWebpage),
            Arc::new(google_more::DriveSearch),
            Arc::new(google_more::DriveRead),
            Arc::new(google_more::TasksList),
            Arc::new(google_more::TasksAdd),
            Arc::new(google_more::ContactsSearch),
            Arc::new(memory::Remember),
            Arc::new(memory::ForgetMemory),
            Arc::new(google_tools::SearchMail),
            Arc::new(google_tools::CalendarEvents),
            Arc::new(google_tools::SendMail),
            Arc::new(google_tools::CreateEvent),
            Arc::new(everyday::UnitConvert),
            Arc::new(everyday::DateCalc),
            Arc::new(everyday::RandomPick),
            Arc::new(everyday::SetTimer),
            Arc::new(everyday::StudyTimer),
            Arc::new(everyday::Quiz),
            Arc::new(everyday::CurrencyConvert),
            Arc::new(everyday::NewsHeadlines),
        ];
        let mut tools = tools;
        tools.extend(system::all());
        tools.extend([
            Arc::new(schedule::SetReminder) as Arc<dyn Tool>,
            Arc::new(schedule::ListReminders),
            Arc::new(schedule::CancelReminder),
            Arc::new(schedule::AddRoutine),
            Arc::new(schedule::ListRoutines),
            Arc::new(schedule::DeleteRoutine),
            Arc::new(flashcards::FlashcardsAdd),
            Arc::new(flashcards::FlashcardsReview),
            Arc::new(flashcards::FlashcardsGrade),
            Arc::new(flashcards::FlashcardsDeleteDeck),
            Arc::new(skills::SaveSkill),
            Arc::new(skills::UseSkill),
            Arc::new(skills::ListSkills),
            Arc::new(skills::ForgetSkill),
            Arc::new(skills::SearchConversations),
            Arc::new(delegate::DelegateTasks),
            Arc::new(autopilot::StartAutopilot),
            Arc::new(autopilot::MoneyStatus),
            Arc::new(autopilot::AutopilotStatus),
            Arc::new(autopilot::MoneyEngineTool),
        ]);
        Self {
            tools,
            connectors: None,
        }
    }

    /// Nur die genannten Standard-Werkzeuge, etwa nur Websuche für die Marktforschung.
    pub fn only(names: &[&str]) -> Self {
        let mut registry = Self::standard();
        registry.tools.retain(|t| names.contains(&t.name()));
        registry
    }

    pub fn with_connectors(mut self, hub: Arc<crate::connectors::Hub>) -> Self {
        self.connectors = Some(hub);
        self
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools
            .iter()
            .find(|t| t.name() == name)
            .cloned()
            .or_else(|| self.connectors.as_ref().and_then(|hub| hub.get(name)))
    }

    /// Schemas zum Anbieten an das Modell.
    #[cfg(test)]
    pub fn specs(&self) -> Vec<ToolSpec> {
        self.specs_for(&crate::security::ToolPermissions::default())
    }

    pub fn specs_for(&self, permissions: &crate::security::ToolPermissions) -> Vec<ToolSpec> {
        let mut specs: Vec<ToolSpec> = self
            .tools
            .iter()
            .filter(|t| permissions.allows(t.name()))
            .map(|t| ToolSpec {
                name: t.name().to_string(),
                description: t.description().to_string(),
                parameters: t.parameters(),
            })
            .collect();
        if let Some(hub) = self.connectors.as_ref().filter(|_| permissions.connectors) {
            specs.extend(hub.specs());
        }
        specs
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
