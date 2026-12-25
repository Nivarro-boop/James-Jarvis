//! Tool-Registry: ein einheitliches Format für alle Fähigkeiten.
//! Jedes Tool hat Name, Beschreibung, JSON-Schema, Risikostufe und eine run-Funktion.

pub mod autopilot;
pub mod basic;
pub mod browser;
pub mod daily;
pub mod delegate;
pub mod earnings;
pub mod everyday;
mod expr;
pub mod extended;
pub mod flashcards;
pub mod google_more;
pub mod google_tools;
pub mod learn;
pub mod memory;
pub mod news;
pub mod own;
pub mod paid_work;
pub mod schedule;
pub mod school;
pub mod skills;
pub mod system;
pub mod travel;
pub mod wallet;
pub mod weather;
pub mod web;
pub mod workspace;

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
    /// Aktuelle Einstellungen.
    fn settings(&self) -> crate::config::Settings;
    /// Ändert die Einstellungen: `change` bearbeitet eine Kopie, danach wird sie geprüft,
    /// gespeichert und übernommen. Schlägt `change` oder die Prüfung fehl, bleibt alles, wie es war.
    fn update_settings(
        &self,
        change: &mut dyn FnMut(&mut crate::config::Settings) -> anyhow::Result<()>,
    ) -> anyhow::Result<()>;
    /// Prüft eine Verbindung, ohne sie zu speichern. Liefert die Namen ihrer Werkzeuge.
    async fn check_connector(
        &self,
        connector: &crate::connectors::Connector,
    ) -> anyhow::Result<Vec<String>>;
    /// Verbindet die eingerichteten Apps neu und liefert ihren Zustand.
    async fn refresh_connectors(&self) -> Vec<crate::connectors::Status>;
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
    /// Bringt typische Fehler kleiner Modelle in die erwartete Form, bevor James die Argumente prüft
    /// (etwa eine einzelne Karte statt einer Liste). Ändert nichts, was schon passt.
    /// `request` ist die letzte Nachricht des Nutzers: Daraus darf nur ergänzt werden, was der
    /// Nutzer selbst wörtlich gesagt hat und dem Modell fehlt.
    fn repair(&self, _args: &mut Value, _request: &str) {}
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
            Arc::new(wallet::WalletDraft),
            Arc::new(earnings::Research),
            Arc::new(paid_work::Plan),
            Arc::new(paid_work::PayoutOptions),
            Arc::new(basic::AddNote),
            Arc::new(basic::ListNotes),
            Arc::new(basic::Calc),
            Arc::new(weather::GetWeather),
            Arc::new(daily::ShoppingList),
            Arc::new(daily::DayOverview),
            Arc::new(school::SchoolPlanner),
            Arc::new(extended::SystemInfo),
            Arc::new(extended::OpenApp),
            Arc::new(extended::OpenWebSearch),
            Arc::new(travel::SearchFlights),
            Arc::new(extended::SearchOnSite),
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
            Arc::new(browser::BrowserOpen),
            Arc::new(browser::BrowserRead),
            Arc::new(browser::BrowserClick),
            Arc::new(browser::BrowserType),
            Arc::new(browser::BrowserScroll),
            Arc::new(browser::BrowserClose),
            Arc::new(google_more::DriveSearch),
            Arc::new(google_more::DriveRead),
            Arc::new(google_more::TasksList),
            Arc::new(google_more::TasksAdd),
            Arc::new(google_more::ContactsSearch),
            Arc::new(workspace::DriveCreate),
            Arc::new(workspace::WorkspaceList::Spaces),
            Arc::new(workspace::WorkspaceList::Messages),
            Arc::new(workspace::WorkspaceList::Courses),
            Arc::new(workspace::WorkspaceList::Assignments),
            Arc::new(memory::Remember),
            Arc::new(memory::ForgetMemory),
            Arc::new(memory::RecallMemory),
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
            Arc::new(news::NewsSearch),
            Arc::new(news::ComparePrices),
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
            Arc::new(learn::ExplainTopic),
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
            Arc::new(own::ChangeSetting),
            Arc::new(own::ListConnectors),
            Arc::new(own::AddConnector),
            Arc::new(own::RemoveConnector),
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

    /// Namen der eingebauten Werkzeuge, ohne die verbundener Apps.
    pub fn names(&self) -> Vec<&'static str> {
        self.tools.iter().map(|t| t.name()).collect()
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

    pub fn specs_with_access(
        &self,
        permissions: &crate::security::ToolPermissions,
        secrets: &crate::secrets::Secrets,
    ) -> Vec<ToolSpec> {
        let grants = crate::google::permissions(secrets);
        let mut specs = self.specs_for(permissions);
        specs.retain(|spec| {
            crate::google::Access::for_tool(&spec.name)
                .is_none_or(|access| grants.contains(&access))
        });
        specs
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

/// Werkzeug, mit dem die eingebaute KI weitere Werkzeuge findet. Der Agent beantwortet es selbst.
pub const FIND_TOOLS: &str = "find_tools";

/// Werkzeuge, die die eingebaute KI immer sieht. Alle anderen findet sie mit [`FIND_TOOLS`]:
/// So bleibt der Prompt klein, passt auch im Sparmodus in den Kontext und ist schneller gelesen.
pub const CORE_TOOLS: &[&str] = &[
    "clock",
    "calc",
    "get_weather",
    "web_search",
    "read_webpage",
    "open_app",
    "open_link",
    "search_flights",
    "search_on_site",
    "set_timer",
    "set_reminder",
    "add_note",
    "add_task",
    "list_tasks",
    "remember",
    "music_search",
    "media_control",
    "set_volume",
    "find_files",
    "use_skill",
    "save_skill",
    "change_setting",
];

/// Höchstens so viele Treffer liefert [`find_tools`].
const FOUND_TOOLS_MAX: usize = 5;

pub fn find_tools_spec() -> ToolSpec {
    ToolSpec {
        name: FIND_TOOLS.into(),
        description: "Sucht weitere Werkzeuge, die hier nicht aufgeführt sind, etwa für E-Mail, Kalender, Apple Wallet, Dateien, \
                      Fenster, Lautstärke, Lernkarten, Routinen, Erinnerungen, Notizen, MCP-Verbindungen zu Apps \
                      (add_connector) oder Fähigkeiten. Liefert passende Werkzeuge mit Parametern; rufe sie danach direkt auf."
            .into(),
        parameters: json!({"type":"object","properties":{
            "query":{"type":"string","description":"Stichwort, etwa „Mail“, „Lautstärke“ oder „Lernkarten“."}
        },"required":["query"]}),
    }
}

/// Was die eingebaute KI im Prompt sieht: die Kernwerkzeuge und, falls es mehr gibt, `find_tools`.
/// Die Reihenfolge folgt `specs`, damit der Werkzeugteil des Prompts gleich bleibt.
pub fn offered_tools(specs: &[ToolSpec]) -> Vec<ToolSpec> {
    let mut offered: Vec<ToolSpec> = specs
        .iter()
        .filter(|spec| CORE_TOOLS.contains(&spec.name.as_str()))
        .cloned()
        .collect();
    if offered.len() < specs.len() {
        offered.push(find_tools_spec());
    }
    offered
}

/// Wortanfang zum Vergleichen, damit „Erinnerung“ auch „erinnere“ findet.
fn stem(word: &str) -> String {
    word.chars().take(5).collect()
}

/// Antwort auf `find_tools`: die passendsten Werkzeuge aus `specs` mit Beschreibung und Parametern.
pub fn find_tools(specs: &[ToolSpec], args: &Value) -> String {
    let query = args["query"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3)
        .map(stem)
        .collect();
    let candidates = specs.iter().filter(|spec| spec.name != FIND_TOOLS);
    let mut scored: Vec<(usize, &ToolSpec)> = candidates
        .clone()
        .map(|spec| {
            // Werkzeuge verbundener Apps heißen oft gemischt, etwa „readFile“.
            let name = spec.name.replace('_', " ").to_lowercase();
            let text = spec.description.to_lowercase();
            let score = words
                .iter()
                .map(|word| {
                    if name.contains(word.as_str()) {
                        3
                    } else if text.contains(word.as_str()) {
                        1
                    } else {
                        0
                    }
                })
                .sum();
            (score, spec)
        })
        .filter(|(score, _)| *score > 0)
        .collect();
    // Stabil: Bei gleicher Punktzahl bleibt die Reihenfolge der Registry.
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    if scored.is_empty() {
        let names: Vec<&str> = candidates.map(|spec| spec.name.as_str()).collect();
        return format!(
            "Kein Werkzeug passt zu „{query}“. Vorhanden sind: {}. Suche mit einem dieser Namen erneut.",
            names.join(", ")
        );
    }
    let found: Vec<Value> = scored
        .iter()
        .take(FOUND_TOOLS_MAX)
        .map(|(_, spec)| {
            json!({"name": spec.name, "description": spec.description, "parameters": spec.parameters})
        })
        .collect();
    format!(
        "Passende Werkzeuge. Rufe das richtige jetzt direkt mit seinem Namen auf:\n{}",
        serde_json::to_string(&found).unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_granted_workspace_tools_are_offered() {
        let secrets = crate::secrets::Secrets::memory();
        let registry = Registry::standard();
        let mut permissions = crate::security::ToolPermissions::default();
        let names = |p: &crate::security::ToolPermissions| {
            registry
                .specs_with_access(p, &secrets)
                .into_iter()
                .filter(|s| crate::google::Access::for_tool(&s.name).is_some())
                .map(|s| s.name)
                .collect::<Vec<_>>()
        };
        assert!(names(&permissions).is_empty());
        secrets.set("google_session", r#"{"client_id":"test","client_secret":"example","refresh_token":"demo","grants":["chat_spaces","files"]}"#).unwrap();
        assert_eq!(names(&permissions), ["chat_spaces"]);
        permissions.google_write = true;
        assert_eq!(names(&permissions), ["drive_create", "chat_spaces"]);
        permissions.google_read = false;
        assert_eq!(names(&permissions), ["drive_create"]);
    }

    #[test]
    fn core_tools_exist_and_stay_small() {
        let specs = Registry::standard().specs();
        for name in CORE_TOOLS {
            assert!(specs.iter().any(|s| s.name == *name), "{name} fehlt");
        }
        let offered = offered_tools(&specs);
        assert_eq!(offered.len(), CORE_TOOLS.len() + 1);
        assert_eq!(offered.last().unwrap().name, FIND_TOOLS);
        // Etwa 4 Zeichen je Token: der Werkzeugteil bleibt unter rund 3000 Tokens.
        let size = serde_json::to_string(
            &offered
                .iter()
                .map(|s| json!([s.name, s.description, s.parameters]))
                .collect::<Vec<_>>(),
        )
        .unwrap()
        .len();
        assert!(size < 12_000, "Kernwerkzeuge sind {size} Zeichen groß");
        // Nur Kernwerkzeuge: kein Suchwerkzeug nötig.
        let core: Vec<ToolSpec> = offered[..CORE_TOOLS.len()].to_vec();
        assert_eq!(offered_tools(&core).len(), CORE_TOOLS.len());
    }

    #[test]
    fn find_tools_matches_names_and_descriptions() {
        let specs = Registry::standard().specs();
        let found = find_tools(&specs, &json!({"query": "Lautstärke"}));
        assert!(found.contains("set_volume"), "{found}");
        let found = find_tools(&specs, &json!({"query": "search_gmail"}));
        assert!(found.contains("\"search_gmail\""), "{found}");
        let found = find_tools(&specs, &json!({"query": "Lernkarten"}));
        assert!(found.contains("flashcards_add"), "{found}");
        let found = find_tools(&specs, &json!({"query": "Thema erklären"}));
        assert!(found.contains("explain_topic"), "{found}");
        let found = find_tools(&specs, &json!({"query": "Schwächen üben"}));
        assert!(found.contains("flashcards_review"), "{found}");
        let found = find_tools(&specs, &json!({"query": "Flugticket"}));
        assert!(found.contains("search_flights"), "{found}");
        let found = find_tools(&specs, &json!({"query": "Formular ausfüllen"}));
        assert!(found.contains("browser_type"), "{found}");
        let found = find_tools(&specs, &json!({"query": "Flug buchen"}));
        assert!(found.contains("browser_open"), "{found}");
        let found = find_tools(&specs, &json!({"query": "xyzzy"}));
        assert!(found.starts_with("Kein Werkzeug"), "{found}");
        assert!(found.contains("set_volume"));
    }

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
