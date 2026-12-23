//! Alles, was der Rust-Kern der Oberfläche mitteilt, läuft über diesen einen Event-Typ
//! (Tauri-Event "jarvis"). So bleibt die Schnittstelle klein und im Browser mockbar.

use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

/// Protokoll zur Oberfläche: nicht jede Variante wird vom Rust-Kern schon gesendet.
#[allow(dead_code)]
#[derive(Serialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    /// idle | listening | hearing | transcribing | thinking
    State {
        state: String,
    },
    UserText {
        text: String,
        source: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<crate::attachments::AttachmentSummary>,
    },
    AssistantDelta {
        turn: u64,
        text: String,
    },
    AssistantDone {
        turn: u64,
        text: String,
    },
    TicketSearch {
        turn: u64,
        query: String,
        cinema: bool,
    },
    /// Ein fertiger Satz zum Vorlesen.
    Speak {
        turn: u64,
        text: String,
    },
    StopSpeaking,
    ConversationCleared,
    /// status: running | done | error | denied
    Activity {
        id: String,
        tool: String,
        label: String,
        status: String,
        detail: Option<String>,
    },
    Panel {
        id: String,
        kind: String,
        title: String,
        data: Value,
    },
    ClosePanels {
        kind: Option<String>,
    },
    Confirm {
        id: String,
        title: String,
        detail: String,
        /// true = ein gesprochenes „Ja“ oder „Nein“ beantwortet die Freigabe.
        voice: bool,
    },
    ConfirmResolved {
        id: String,
    },
    MicLevel {
        level: f32,
    },
    /// Was das Mikro verstanden hat; accepted=false heißt: kein Wake-Word, verworfen.
    Heard {
        text: String,
        accepted: bool,
    },
    Download {
        name: String,
        progress: f32,
        done: bool,
        error: Option<String>,
    },
    Auth {
        provider: String,
        status: String,
        detail: Option<String>,
    },
    Error {
        message: String,
    },
    SettingsChanged,
    /// Eine fällige Erinnerung; late = James war zum Zeitpunkt nicht offen.
    Reminder {
        id: i64,
        text: String,
        due: i64,
        late: bool,
    },
    /// Was die Selbstprüfung neu gelernt hat: Fakten und Fähigkeiten ({name, created}).
    Learned {
        facts: Value,
        skills: Value,
    },
    /// Neuer Stand des Autopiloten.
    Autopilot {
        status: Value,
    },
    /// Neuer Stand des Verbrauchszählers lokaler Modelle.
    LocalUsage {
        usage: Value,
    },
    /// Neuer Stand der Money Engine.
    MoneyEngine {
        status: Value,
    },
    /// Ergebnis einer Routine, die im Hintergrund lief.
    Routine {
        id: i64,
        prompt: String,
        text: String,
    },
    Endurance {
        progress: crate::agent::endurance::Checkpoint,
    },
    /// Aufträge / laufende Schritte / Freigaben haben sich geändert.
    JobsChanged,
    /// Neuer Stand von Konto und Abgleich (ohne Tokens).
    Cloud {
        status: Value,
    },
}

pub type Emitter = Arc<dyn Fn(UiEvent) + Send + Sync>;
