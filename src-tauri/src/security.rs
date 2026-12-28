//! Backend policy. A model's tool name, arguments and IDs never grant permission.
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_MESSAGE_BYTES: usize = 32_000;
pub const MAX_ARGUMENT_BYTES: usize = 48_000;
pub const MAX_TOOL_CALLS: usize = 20;
pub const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
/// Upper bound for one tool result that is stored in the conversation.
pub const MAX_TOOL_RESULT_BYTES: usize = 24_000;
/// Budget for the conversation that is sent to the provider with every request.
pub const MAX_HISTORY_BYTES: usize = 120_000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct ToolPermissions {
    pub web: bool,
    pub pc: bool,
    pub music: bool,
    pub notes: bool,
    pub business: bool,
    /// Dauerhaftes Gedächtnis über den Nutzer (Werkzeuge und Systemprompt).
    pub memory: bool,
    pub google_read: bool,
    pub google_write: bool,
    /// Werkzeuge verbundener Apps (MCP); jeder Aufruf braucht trotzdem eine Freigabe.
    pub connectors: bool,
    /// PowerShell-Befehle (run_powershell); standardmäßig aus, braucht zusätzlich „pc“.
    pub shell: bool,
    /// Ungefährliche Aktionen ([`QUICK_TOOLS`]) laufen ohne Freigabe.
    pub quick: bool,
    /// Selbstständig: Alle Aktionen laufen ohne Freigabe, außer folgenreichen ([`CLICK_ONLY_TOOLS`])
    /// und Werkzeugen von Google und verbundenen Apps.
    pub auto: bool,
}

impl Default for ToolPermissions {
    fn default() -> Self {
        Self {
            web: true,
            pc: true,
            music: true,
            notes: true,
            business: true,
            memory: true,
            google_read: true,
            google_write: false,
            connectors: true,
            shell: false,
            quick: true,
            auto: true,
        }
    }
}

/// Ungefährliche Aktionen: Sie bleiben auf diesem PC, lassen sich leicht rückgängig machen
/// und lesen keine privaten Daten aus. Mit `quick` laufen sie ohne Freigabe.
pub const QUICK_TOOLS: &[&str] = &[
    "set_volume",
    "set_brightness",
    "media_control",
    "music_search",
    "open_app",
    "open_file",
    "open_link",
    "open_web_search",
    "search_flights",
    "search_on_site",
    "compare_prices",
    // Öffnet nur das eigene Fenster; Klicken und Tippen fragen immer nach (ALWAYS_ASK_TOOLS).
    "browser_open",
    "lock_pc",
    "arrange_windows",
    "create_folder",
    "clipboard_write",
    "system_info",
    "remember",
    "add_note",
    "add_task",
    "add_task_list",
    "complete_task",
    "flashcards_add",
];

/// Folgenreiche Aktionen: löschen, überschreiben, beliebige Befehle, senden, herunterfahren,
/// selbstständig arbeiten. Sie brauchen immer einen Klick, ein gesprochenes „Ja“ reicht nicht.
pub const CLICK_ONLY_TOOLS: &[&str] = &[
    "delete_file",
    "move_file",
    // Verschiebt viele Dateien auf einmal.
    "tidy_folder",
    "write_text_file",
    "run_powershell",
    "power_action",
    "send_gmail",
    "create_calendar_event",
    "tasks_add",
    "drive_create",
    "flashcards_delete_deck",
    "forget_memory",
    "forget_skill",
    "delete_routine",
    "start_autopilot",
    // Eine neue Verbindung startet ein beliebiges Programm auf diesem PC.
    "add_connector",
];

/// Wirken auf fremden Seiten, etwa beim Absenden eines Formulars: Sie fragen immer nach, auch im
/// Selbstständig-Modus. Anders als bei [`CLICK_ONLY_TOOLS`] genügt ein gesprochenes „Ja“.
pub const ALWAYS_ASK_TOOLS: &[&str] = &["browser_click", "browser_type"];

/// Darf ein gesprochenes „Ja“ diese Freigabe erteilen? Nicht bei folgenreichen Aktionen und
/// nicht bei verbundenen Apps, deren Wirkung James nicht kennt.
pub fn voice_confirmable(tool: &str) -> bool {
    !tool.starts_with("mcp_") && !CLICK_ONLY_TOOLS.contains(&tool)
}

impl ToolPermissions {
    /// Läuft dieses Werkzeug ohne Freigabe, obwohl es eigentlich eine braucht?
    pub fn skips_confirmation(&self, tool: &str) -> bool {
        // The chat's Google consent applies to a single operation, even in auto mode.
        // The separately enabled ticket worker never runs through chat tools.
        if matches!(
            tool,
            "search_gmail"
                | "list_calendar_events"
                | "drive_search"
                | "drive_read"
                | "tasks_list"
                | "tasks_add"
                | "contacts_search"
        ) {
            return false;
        }
        if ALWAYS_ASK_TOOLS.contains(&tool) {
            return false;
        }
        if self.auto && !tool.starts_with("mcp_") && !CLICK_ONLY_TOOLS.contains(&tool) {
            return true;
        }
        self.quick && QUICK_TOOLS.contains(&tool)
    }

    /// Gleiche Werkzeuge und Daten für den KI-Anbieter? Der Selbstständig-Modus ändert nur Rückfragen,
    /// darum beginnt mit ihm kein neues Gespräch.
    pub fn same_access(&self, other: &Self) -> bool {
        Self {
            auto: other.auto,
            ..self.clone()
        } == *other
    }

    pub fn allows(&self, tool: &str) -> bool {
        match tool {
            // Rechnen und Anzeigen ohne Daten des Nutzers.
            "clock" | "calc" | "quiz" | "explain_topic" | "study_timer" | "unit_convert"
            | "date_calc" | "random_pick" | "set_timer" | "delegate_tasks" | "wallet_draft" => true,
            // Eigene Einstellungen: nur eine feste Auswahl ohne Rechte, Anbieter oder Schlüssel.
            "change_setting" => true,
            "list_connectors" | "add_connector" | "remove_connector" => self.connectors,
            "currency_convert" | "news_headlines" | "news_search" | "compare_prices" => self.web,
            "get_weather" | "search_web" | "read_wikipedia" | "open_web_search" | "open_link"
            | "web_search" | "read_webpage" | "search_flights" | "search_on_site" => self.web,
            // James-Browser: Zahlungsstopp und geschützte Felder regelt `browser::guard`.
            "browser_open" | "browser_read" | "browser_click" | "browser_type"
            | "browser_scroll" | "browser_close" => self.web,
            "system_info" | "open_app" | "clipboard_read" | "clipboard_write" | "find_files"
            | "read_text_file" | "open_file" | "lock_pc" | "list_folder" | "write_text_file"
            | "create_folder" | "move_file" | "delete_file" | "list_windows" | "window_action"
            | "set_volume" | "set_brightness" | "power_action" | "look_at_screen"
            | "arrange_windows" | "windows_setting" | "tidy_folder" => self.pc,
            // Beliebige Befehle: eigenes Recht, standardmäßig aus; jeder Aufruf braucht trotzdem eine Freigabe.
            "run_powershell" => self.pc && self.shell,
            "music_search" | "media_control" => self.music,
            "add_note"
            | "list_notes"
            | "add_task_list"
            | "add_task"
            | "list_tasks"
            | "complete_task"
            | "set_reminder"
            | "list_reminders"
            | "cancel_reminder"
            | "add_routine"
            | "list_routines"
            | "delete_routine"
            | "flashcards_add"
            | "flashcards_review"
            | "flashcards_grade"
            | "flashcards_delete_deck"
            | "shopping_list"
            | "school_planner"
            | "day_overview" => self.notes,
            "earning_research" | "plan_paid_work" => self.business,
            "payout_options" | "start_autopilot" | "autopilot_status" | "money_status"
            | "money_engine" => self.business && self.web,
            "add_income" | "list_income" => self.business,
            "remember"
            | "forget_memory"
            | "recall_memory"
            | "save_skill"
            | "use_skill"
            | "list_skills"
            | "forget_skill"
            | "search_conversations" => self.memory,
            "search_gmail"
            | "list_calendar_events"
            | "drive_search"
            | "drive_read"
            | "tasks_list"
            | "chat_spaces"
            | "chat_messages"
            | "classroom_courses"
            | "classroom_assignments"
            | "contacts_search" => self.google_read,
            "send_gmail" | "create_calendar_event" | "tasks_add" | "drive_create" => {
                self.google_write
            }
            // Eingebaute Werkzeuge beginnen nie mit diesem Präfix.
            name if name.starts_with("mcp_") => self.connectors,
            _ => false,
        }
    }
}

/// Arguments for a connected app's tool. Its server checks the full schema itself.
pub fn validate_connector_arguments(args: &Value) -> Result<()> {
    if args.to_string().len() > MAX_ARGUMENT_BYTES {
        bail!("Werkzeugargumente sind zu groß.");
    }
    if !args.is_object() {
        bail!("Werkzeugargumente müssen ein Objekt sein.");
    }
    Ok(())
}

/// Entfernt Felder, die das Schema nicht kennt. Kleine Modelle mischen gern Felder anderer
/// Werkzeuge hinein; die Werkzeuge lesen sie ohnehin nicht. Alles Übrige prüft danach
/// [`validate_arguments`] streng.
pub fn drop_unknown_fields(args: &mut Value, schema: &Value) {
    if let (Some(object), Some(properties)) =
        (args.as_object_mut(), schema["properties"].as_object())
    {
        object.retain(|key, _| properties.contains_key(key));
    }
}

/// Reject unsupported schemas, unknown fields, oversized values and bad enums.
pub fn validate_arguments(args: &Value, schema: &Value) -> Result<()> {
    if args.to_string().len() > MAX_ARGUMENT_BYTES {
        bail!("Werkzeugargumente sind zu groß.");
    }
    validate_object(args, schema)
}

fn validate_object(args: &Value, schema: &Value) -> Result<()> {
    let object = args
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Werkzeugargumente müssen ein Objekt sein."))?;
    let properties = schema["properties"]
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Ungültiges Werkzeugschema."))?;
    if let Some(required) = schema["required"].as_array() {
        for key in required {
            if !key.as_str().is_some_and(|k| object.contains_key(k)) {
                bail!("Pflichtangabe fehlt.");
            }
        }
    }
    let is_required = |key: &str| {
        schema["required"]
            .as_array()
            .is_some_and(|list| list.iter().any(|entry| entry.as_str() == Some(key)))
    };
    for (key, value) in object {
        let rule = properties
            .get(key)
            .ok_or_else(|| anyhow::anyhow!("Unbekanntes Werkzeugfeld: {key}"))?;
        // Models often send null for an optional field; tools read it as absent.
        if value.is_null() && !is_required(key) {
            continue;
        }
        let valid = match rule["type"].as_str() {
            Some("string") => value
                .as_str()
                .is_some_and(|s| s.len() <= 40_000 && !s.contains('\0')),
            Some("integer") => value.as_i64().is_some(),
            Some("number") => value.as_f64().is_some_and(f64::is_finite),
            Some("boolean") => value.is_boolean(),
            Some("array") if rule["items"]["type"] == "object" => {
                let items = value
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("Liste für {key} erwartet."))?;
                if !rule["maxItems"]
                    .as_u64()
                    .is_some_and(|limit| items.len() as u64 <= limit)
                {
                    bail!("Zu viele Einträge für {key}.");
                }
                for item in items {
                    validate_object(item, &rule["items"])?;
                }
                true
            }
            Some("array") if rule["items"]["type"] == "string" => {
                let items = value
                    .as_array()
                    .filter(|items| {
                        rule["maxItems"]
                            .as_u64()
                            .is_some_and(|limit| items.len() as u64 <= limit)
                    })
                    .ok_or_else(|| anyhow::anyhow!("Ungültige Liste für {key}."))?;
                if !items.iter().all(|item| {
                    item.as_str()
                        .is_some_and(|s| s.len() <= 4000 && !s.contains('\0'))
                }) {
                    bail!("Ungültiger Eintrag in {key}.");
                }
                true
            }
            _ => false,
        };
        if !valid {
            bail!("Ungültiger Wert für {key}.");
        }
        if let Some(choices) = rule["enum"].as_array() {
            if !choices.contains(value) {
                bail!("Nicht erlaubter Wert für {key}.");
            }
        }
    }
    Ok(())
}

pub fn validate_message(text: &str) -> Result<()> {
    if text.trim().is_empty() || text.len() > MAX_MESSAGE_BYTES || text.contains('\0') {
        bail!("Nachricht ist leer, ungültig oder größer als 32 KB.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unknown_fields_are_dropped_before_the_strict_check() {
        let schema =
            json!({"type":"object","properties":{"deck":{"type":"string"}},"required":["deck"]});
        let mut args = json!({"deck": "Englisch", "use_when": "immer"});
        assert!(validate_arguments(&args, &schema).is_err());
        drop_unknown_fields(&mut args, &schema);
        assert_eq!(args, json!({"deck": "Englisch"}));
        assert!(validate_arguments(&args, &schema).is_ok());
        // Kein Objekt: bleibt, wie es ist, und die Prüfung lehnt es ab.
        let mut text = json!("x");
        drop_unknown_fields(&mut text, &schema);
        assert!(validate_arguments(&text, &schema).is_err());
    }

    #[test]
    fn quick_actions_skip_confirmation_only_when_enabled_and_never_for_risky_tools() {
        // Vorsichtiger Modus: Ohne Selbstständig zählt nur die Liste der ungefährlichen Aktionen.
        let mut p = ToolPermissions {
            auto: false,
            ..ToolPermissions::default()
        };
        assert!(p.quick);
        assert!(p.skips_confirmation("set_volume") && p.skips_confirmation("remember"));
        assert!(!p.skips_confirmation("delete_file") && !p.skips_confirmation("read_webpage"));
        p.quick = false;
        assert!(!p.skips_confirmation("set_volume"));
        let all = ToolPermissions {
            google_write: true,
            shell: true,
            ..ToolPermissions::default()
        };
        for tool in QUICK_TOOLS.iter().chain(CLICK_ONLY_TOOLS) {
            assert!(all.allows(tool), "unbekanntes Werkzeug {tool}");
        }
        for tool in QUICK_TOOLS {
            assert!(!CLICK_ONLY_TOOLS.contains(tool), "{tool}");
        }
        assert!(voice_confirmable("read_webpage") && voice_confirmable("window_action"));
        assert!(!voice_confirmable("run_powershell") && !voice_confirmable("send_gmail"));
        assert!(!voice_confirmable("mcp_github_create_issue"));
        // Eine neue Verbindung startet ein Programm: nur per Klick.
        assert!(!voice_confirmable("add_connector") && voice_confirmable("remove_connector"));
        // Ältere Einstellungen ohne die Felder: ungefährliche Aktionen laufen sofort,
        // selbstständig ist der Standard.
        let old: ToolPermissions = serde_json::from_value(json!({ "web": true })).unwrap();
        assert!(old.quick);
        assert!(old.auto);
    }

    #[test]
    fn auto_mode_skips_questions_except_for_risky_tools_and_connected_apps() {
        let auto = ToolPermissions {
            auto: true,
            quick: false,
            ..ToolPermissions::default()
        };
        for tool in [
            "read_webpage",
            "open_link",
            "search_flights",
            "window_action",
            "set_volume",
        ] {
            assert!(auto.skips_confirmation(tool), "{tool}");
        }
        for tool in CLICK_ONLY_TOOLS {
            assert!(!auto.skips_confirmation(tool), "{tool}");
        }
        assert!(!auto.skips_confirmation("mcp_github_create_issue"));
        // Selbstständig ist der Standard; vorsichtig bleibt alles beim Klick.
        assert!(ToolPermissions::default().skips_confirmation("read_webpage"));
        assert!(!ToolPermissions {
            auto: false,
            ..ToolPermissions::default()
        }
        .skips_confirmation("read_webpage"));
        // Nur Rückfragen ändern sich: kein neues Gespräch.
        assert!(auto.same_access(&ToolPermissions {
            auto: false,
            ..auto.clone()
        }));
        assert!(!auto.same_access(&ToolPermissions::default()));
    }

    #[test]
    fn browser_tools_follow_the_web_setting_and_always_ask_before_clicking_or_typing() {
        let tools = [
            "browser_open",
            "browser_read",
            "browser_click",
            "browser_type",
            "browser_scroll",
            "browser_close",
        ];
        let offline = ToolPermissions {
            web: false,
            ..ToolPermissions::default()
        };
        for tool in tools {
            assert!(ToolPermissions::default().allows(tool), "{tool}");
            assert!(!offline.allows(tool), "{tool}");
        }
        for auto in [false, true] {
            let p = ToolPermissions {
                auto,
                ..ToolPermissions::default()
            };
            assert!(p.skips_confirmation("browser_open"));
            for tool in ALWAYS_ASK_TOOLS {
                assert!(!p.skips_confirmation(tool), "{tool} auto={auto}");
                assert!(voice_confirmable(tool), "{tool}");
            }
        }
    }

    #[test]
    fn google_chat_operations_always_require_consent() {
        for auto in [false, true] {
            let permissions = ToolPermissions {
                auto,
                quick: true,
                google_read: true,
                google_write: true,
                ..ToolPermissions::default()
            };
            for name in [
                "search_gmail",
                "send_gmail",
                "list_calendar_events",
                "create_calendar_event",
                "drive_search",
                "drive_read",
                "tasks_list",
                "tasks_add",
                "contacts_search",
            ] {
                assert!(permissions.allows(name));
                assert!(!permissions.skips_confirmation(name), "{name}");
            }
        }
    }

    #[test]
    fn permissions_default_deny_unknown_and_google_writes() {
        let mut p = ToolPermissions::default();
        assert!(!p.allows("shell"));
        assert!(!p.allows("send_gmail"));
        assert!(!p.allows("tasks_add") && !p.allows("drive_create"));
        for tool in [
            "drive_create",
            "tasks_add",
            "create_calendar_event",
            "send_gmail",
        ] {
            assert!(!voice_confirmable(tool) && !p.skips_confirmation(tool));
        }
        assert!(p.allows("drive_read") && p.allows("web_search") && p.allows("read_webpage"));
        p.google_write = true;
        assert!(p.allows("send_gmail") && p.allows("tasks_add"));
        p.notes = false;
        for name in [
            "list_notes",
            "add_note",
            "add_task",
            "list_tasks",
            "complete_task",
        ] {
            assert!(!p.allows(name));
        }
        assert!(p.allows("remember"));
        p.memory = false;
        assert!(!p.allows("remember"));
        assert!(!p.allows("forget_memory"));
        p.web = false;
        assert!(!p.allows("read_wikipedia"));
        assert!(p.allows("clock"));
    }

    #[test]
    fn arguments_reject_coercion_unknown_fields_and_invalid_enums() {
        let schema = json!({"properties":{"action":{"type":"string","enum":["stop"]},"id":{"type":"integer"}},"required":["action"]});
        assert!(validate_arguments(&json!({"action":"stop","id":3}), &schema).is_ok());
        assert!(validate_arguments(&json!({"action":"stop","id":null}), &schema).is_ok());
        for bad in [
            json!({}),
            json!({"action":null}),
            json!([]),
            json!({"action":"run"}),
            json!({"action":"stop","id":"3"}),
            json!({"action":"stop","command":"cmd.exe"}),
        ] {
            assert!(validate_arguments(&bad, &schema).is_err());
        }
    }

    #[test]
    fn inputs_are_bounded() {
        assert!(validate_message("Hallo 🦊").is_ok());
        assert!(validate_message(" ").is_err());
        assert!(validate_message(&"x".repeat(MAX_MESSAGE_BYTES + 1)).is_err());
        let schema = json!({"properties":{"text":{"type":"string"}}});
        assert!(validate_arguments(&json!({"text":"x".repeat(40_001)}), &schema).is_err());
        assert!(validate_arguments(&json!({"text":"a\0b"}), &schema).is_err());
    }

    #[test]
    fn paid_work_validates_nested_jobs_and_honors_business_setting() {
        use crate::tools::{paid_work::Plan, Tool};
        let schema = Plan.parameters();
        let job = json!({"title":"Layout","seconds":1800,"payout_cents":5000,"cost_cents":0});
        let mut args = json!({"budget_seconds":3600,"currency":"EUR","jobs":[job.clone()]});
        assert!(validate_arguments(&args, &schema).is_ok());
        args["jobs"][0]["seconds"] = json!("1800");
        assert!(validate_arguments(&args, &schema).is_err());
        args["jobs"] = json!(vec![job; 17]);
        assert!(validate_arguments(&args, &schema).is_err());
        let permissions = ToolPermissions {
            business: false,
            ..Default::default()
        };
        assert!(!permissions.allows("earning_research") && !permissions.allows("plan_paid_work"));
        assert!(!permissions.allows("payout_options"));
        assert!(!ToolPermissions {
            web: false,
            ..Default::default()
        }
        .allows("payout_options"));
    }
}
