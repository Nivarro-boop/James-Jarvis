//! Werkzeuge, mit denen James sich selbst einrichtet: eigene Einstellungen ändern und Verbindungen
//! zu anderen Apps (MCP-Server) speichern, prüfen und wieder entfernen. Die Einstellungen gehören
//! dem Hauptprogramm; die Werkzeuge erreichen sie über `ToolCtx::services`.
//!
//! Rechte, KI-Anbieter, Schlüssel und Eingriffe ins System (Tastenkürzel, Autostart, Mikrofon)
//! bleiben beim Nutzer: Sie stehen nicht in [`EDITABLE`].

use super::{Outcome, Risk, Services, Tool, ToolCtx};
use crate::config::Settings;
use crate::connectors::Connector;
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::Arc;

/// Schritt für „langsamer“ und „schneller“; derselbe wie beim Sprachbefehl im Fenster.
const RATE_STEP: f64 = 0.15;

/// Einstellungen, die James selbst ändern darf, mit kurzer Erklärung für das Modell.
pub const EDITABLE: &[(&str, &str)] = &[
    ("user_name", "Name, mit dem James den Nutzer anspricht"),
    ("city", "Stadt für Wetter und Ortsangaben"),
    (
        "memory_mode",
        "Arbeitsspeicher der KI: normal, spar oder extra (am wenigsten)",
    ),
    ("speak", "Antworten vorlesen: true oder false"),
    (
        "speech_rate",
        "Sprechtempo: langsamer, schneller, normal oder eine Zahl von 0.75 bis 1.5 (kleiner ist langsamer)",
    ),
    ("voice_gender", "Stimme: female, male oder auto"),
    ("wake_word", "Auf „Hey James“ hören: true oder false"),
    (
        "speech_pause_ms",
        "Pause, bis eine Spracheingabe endet: kurz, mittel oder lang",
    ),
    (
        "self_learning",
        "Aus Gesprächen selbst dazulernen: true oder false",
    ),
    ("save_history", "Gespräche speichern: true oder false"),
];

fn services(ctx: &ToolCtx) -> Result<Arc<dyn Services>> {
    ctx.services
        .clone()
        .ok_or_else(|| anyhow!("Einstellungen lassen sich hier nicht ändern."))
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn flag(value: &Value) -> Result<bool> {
    if let Some(flag) = value.as_bool() {
        return Ok(flag);
    }
    match text(value).to_lowercase().as_str() {
        "true" | "ja" | "an" | "ein" | "on" | "1" => Ok(true),
        "false" | "nein" | "aus" | "off" | "0" => Ok(false),
        _ => bail!("Erwartet wird true oder false."),
    }
}

/// Aktuelle Werte aller Einstellungen, die James ändern darf.
pub fn editable_view(settings: &Settings) -> Value {
    let value = |name: &str| -> Value {
        match name {
            "user_name" => json!(settings.user_name),
            "city" => json!(settings.city),
            "memory_mode" => json!(settings.memory_mode),
            "speak" => json!(settings.speak),
            "speech_rate" => json!(settings.speech_rate),
            "voice_gender" => json!(if settings.voice_gender.is_empty() {
                "auto"
            } else {
                settings.voice_gender.as_str()
            }),
            "wake_word" => json!(settings.wake_word),
            "speech_pause_ms" => json!(settings.speech_pause_ms),
            "self_learning" => json!(settings.self_learning),
            "save_history" => json!(settings.save_history),
            _ => Value::Null,
        }
    };
    Value::Array(
        EDITABLE
            .iter()
            .map(|(name, about)| json!({"name": name, "value": value(name), "about": about}))
            .collect(),
    )
}

/// Setzt eine Einstellung aus [`EDITABLE`]. Liefert den neuen Wert als Text.
/// Grenzen und erlaubte Werte prüft danach `Settings::validate`.
pub fn apply_setting(settings: &mut Settings, name: &str, value: &Value) -> Result<String> {
    let raw = text(value);
    match name {
        "user_name" => settings.user_name = raw.clone(),
        "city" => settings.city = raw.clone(),
        "memory_mode" => {
            let mode = match raw.to_lowercase().as_str() {
                "normal" => "normal",
                "spar" | "sparen" | "sparsam" => "spar",
                "extra" | "extrem" | "minimal" => "extra",
                _ => bail!("memory_mode ist normal, spar oder extra."),
            };
            settings.memory_mode = mode.into();
            return Ok(mode.into());
        }
        "speak" => settings.speak = flag(value)?,
        "wake_word" => settings.wake_word = flag(value)?,
        "self_learning" => settings.self_learning = flag(value)?,
        "save_history" => settings.save_history = flag(value)?,
        "speech_rate" => {
            // Kleine Modelle schreiben oft „langsamer“ statt einer Zahl: ein Schritt wie der Sprachbefehl.
            let current = settings.speech_rate;
            let rate = match raw.to_lowercase().as_str() {
                "langsamer" | "langsam" | "slower" | "slow" => (current - RATE_STEP).max(0.75),
                "schneller" | "schnell" | "faster" | "fast" => (current + RATE_STEP).min(1.5),
                "normal" => 1.0,
                number => number
                    .replace(',', ".")
                    .parse()
                    .map_err(|_| anyhow!("speech_rate ist eine Zahl von 0.75 bis 1.5."))?,
            };
            if !(0.75..=1.5).contains(&rate) {
                bail!("speech_rate geht von 0.75 bis 1.5.");
            }
            settings.speech_rate = (rate * 100.0).round() / 100.0;
            return Ok(settings.speech_rate.to_string());
        }
        "voice_gender" => {
            settings.voice_gender = match raw.to_lowercase().as_str() {
                "female" | "weiblich" | "frau" => "female",
                "male" | "männlich" | "mann" => "male",
                "" | "auto" | "automatisch" => "",
                _ => bail!("voice_gender ist female, male oder auto."),
            }
            .into();
        }
        "speech_pause_ms" => {
            settings.speech_pause_ms = match raw.to_lowercase().as_str() {
                "kurz" | "800" => 800,
                "mittel" | "normal" | "1300" => 1300,
                "lang" | "2000" => 2000,
                _ => bail!("speech_pause_ms ist kurz, mittel oder lang."),
            };
        }
        _ => {
            let names: Vec<&str> = EDITABLE.iter().map(|(name, _)| *name).collect();
            bail!(
                "Diese Einstellung ändert nur der Nutzer selbst. Ändern kann James: {}.",
                names.join(", ")
            );
        }
    }
    Ok(if raw.is_empty() { "leer".into() } else { raw })
}

pub struct ChangeSetting;

#[async_trait]
impl Tool for ChangeSetting {
    fn name(&self) -> &'static str {
        "change_setting"
    }
    fn description(&self) -> &'static str {
        "Ändert eine eigene Einstellung von James, wenn der Nutzer es wünscht, etwa „sprich langsamer“, \
         „nenn mich Alex“, „ich wohne jetzt in Graz“ oder „spar Arbeitsspeicher“. Ohne name zeigt es die \
         aktuellen Werte. Nur für die genannten Einstellungen; Lautstärke, Helligkeit und andere \
         PC-Einstellungen haben eigene Werkzeuge."
    }
    fn parameters(&self) -> Value {
        let names: Vec<&str> = EDITABLE.iter().map(|(name, _)| *name).collect();
        json!({"type":"object","properties":{
            "name":{"type":"string","enum":names,"description":"Welche Einstellung."},
            "value":{"type":"string","description":"Neuer Wert, etwa „langsamer“, „true“, „spar“ oder „Graz“."}
        }})
    }
    fn label(&self, args: &Value) -> String {
        match args["name"].as_str().filter(|name| !name.is_empty()) {
            Some(name) => format!("Einstellung ändern: {name} = {}", text(&args["value"])),
            None => "Eigene Einstellungen ansehen".into(),
        }
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let services = services(ctx)?;
        let Some(name) = args["name"].as_str().filter(|name| !name.is_empty()) else {
            let view = editable_view(&services.settings());
            return Ok(Outcome::text(format!(
                "Eigene Einstellungen: {}",
                serde_json::to_string(&view)?
            )));
        };
        let mut shown = String::new();
        services.update_settings(&mut |settings: &mut Settings| {
            shown = apply_setting(settings, name, &args["value"])?;
            Ok(())
        })?;
        Ok(Outcome::text(format!(
            "Gespeichert: {name} ist jetzt {shown}."
        )))
    }
}

/// Kennung aus dem Namen: Kleinbuchstaben und Ziffern, höchstens 24 Zeichen, frei in `taken`.
pub fn connector_id(name: &str, taken: &[String]) -> String {
    let base: String = name
        .to_lowercase()
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('ß', "ss")
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .take(20)
        .collect();
    let base = if base.is_empty() { "app".into() } else { base };
    if !taken.contains(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}{n}"))
        .find(|id| !taken.contains(id))
        .unwrap()
}

/// Verbindung aus den Werkzeugargumenten. Mit `url` ist es ein entfernter Server, sonst ein Programm.
pub fn connector_from(args: &Value, existing: &[Connector]) -> Result<Connector> {
    let name = text(&args["name"]);
    if name.is_empty() {
        bail!("Bitte einen Namen für die Verbindung angeben.");
    }
    // Gleicher Name: die vorhandene Verbindung wird ersetzt und behält ihre Kennung.
    let same = existing.iter().find(|c| c.name.eq_ignore_ascii_case(&name));
    let taken: Vec<String> = existing.iter().map(|c| c.id.clone()).collect();
    let id = same.map_or_else(|| connector_id(&name, &taken), |c| c.id.clone());
    let url = text(&args["url"]);
    let command = text(&args["command"]);
    let args_list: Vec<String> = match &args["args"] {
        Value::Array(items) => items.iter().map(text).filter(|a| !a.is_empty()).collect(),
        Value::String(line) => line.split_whitespace().map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    let connector = if !url.is_empty() {
        Connector {
            id,
            name,
            kind: "http".into(),
            url,
            ..Default::default()
        }
    } else if !command.is_empty() {
        Connector {
            id,
            name,
            kind: "stdio".into(),
            command,
            args: args_list,
            ..Default::default()
        }
    } else {
        bail!(
            "Es fehlt, wie James die App erreicht. Rufe add_connector erneut auf: für ein Programm mit command \
             (etwa „npx“) und args (die übrigen Wörter des Befehls als Liste), für einen Server mit url (https://…)."
        );
    };
    crate::connectors::validate(std::slice::from_ref(&connector))?;
    Ok(connector)
}

fn connectors_view(settings: &Settings, status: &[crate::connectors::Status]) -> Value {
    Value::Array(
        settings
            .connectors
            .iter()
            .map(|c| {
                let state = status.iter().find(|s| s.id == c.id);
                json!({
                    "id": c.id,
                    "name": c.name,
                    "enabled": c.enabled,
                    "connected": state.is_some_and(|s| s.ok),
                    "tools": state.map(|s| s.tools.iter().map(|t| format!("mcp_{}_{t}", c.id)).collect::<Vec<_>>()),
                    "error": state.map(|s| s.error.clone()).filter(|e| !e.is_empty()),
                })
            })
            .collect(),
    )
}

pub struct ListConnectors;

#[async_trait]
impl Tool for ListConnectors {
    fn name(&self) -> &'static str {
        "list_connectors"
    }
    fn description(&self) -> &'static str {
        "Zeigt die gespeicherten Verbindungen zu anderen Apps (MCP-Server), ob sie verbunden sind und welche \
         Werkzeuge (mcp_…) sie anbieten."
    }
    fn label(&self, _args: &Value) -> String {
        "Verbindungen ansehen".into()
    }
    async fn run(&self, _args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let services = services(ctx)?;
        let settings = services.settings();
        if settings.connectors.is_empty() {
            return Ok(Outcome::text(
                "Noch keine Verbindungen gespeichert. Neue richtest du mit add_connector ein.",
            ));
        }
        let status = services.refresh_connectors().await;
        Ok(Outcome::text(format!(
            "Verbindungen: {}",
            serde_json::to_string(&connectors_view(&settings, &status))?
        )))
    }
}

pub struct AddConnector;

#[async_trait]
impl Tool for AddConnector {
    fn name(&self) -> &'static str {
        "add_connector"
    }
    fn description(&self) -> &'static str {
        "Speichert eine neue Verbindung zu einer App oder einem Dienst über das Model Context Protocol (MCP) und \
         verbindet sie sofort; danach stehen ihre Werkzeuge als mcp_… bereit. Für ein Programm auf diesem PC \
         command und args angeben (etwa command „npx“, args [„-y“, „@modelcontextprotocol/server-filesystem“, \
         „C:\\Users\\Name\\Documents“]), für einen entfernten Server url (https://…). Gleicher Name ersetzt die \
         vorhandene Verbindung. Nur auf Wunsch des Nutzers; der Nutzer gibt jede Verbindung frei."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{
            "name":{"type":"string","description":"Anzeigename, etwa „Dateien“ oder „GitHub“."},
            "command":{"type":"string","description":"Programm für einen lokalen MCP-Server, etwa „npx“ oder „uvx“."},
            "args":{"type":"array","items":{"type":"string"},"description":"Argumente des Programms."},
            "url":{"type":"string","description":"Adresse eines entfernten MCP-Servers (Streamable HTTP)."}
        },"required":["name"]})
    }
    fn risk(&self) -> Risk {
        // Ein lokaler Server ist ein Programm, das auf diesem PC läuft.
        Risk::Confirm
    }
    fn label(&self, args: &Value) -> String {
        let target = match text(&args["url"]) {
            url if !url.is_empty() => url,
            _ => {
                let mut line = vec![text(&args["command"])];
                if let Value::Array(items) = &args["args"] {
                    line.extend(items.iter().map(text));
                }
                line.join(" ")
            }
        };
        format!("Verbindung „{}“ speichern: {target}", text(&args["name"]))
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let services = services(ctx)?;
        let connector = connector_from(&args, &services.settings().connectors)?;
        // Erst prüfen: Eine Verbindung, die nicht startet, wird nicht gespeichert.
        let tools = services
            .check_connector(&connector)
            .await
            .map_err(|error| anyhow!("Die Verbindung ließ sich nicht herstellen: {error:#}"))?;
        services.update_settings(&mut |settings: &mut Settings| {
            match settings
                .connectors
                .iter_mut()
                .find(|c| c.id == connector.id)
            {
                Some(slot) => *slot = connector.clone(),
                None => settings.connectors.push(connector.clone()),
            }
            Ok(())
        })?;
        let status = services.refresh_connectors().await;
        let exposed: Vec<String> = tools
            .iter()
            .map(|tool| format!("mcp_{}_{tool}", connector.id))
            .collect();
        let mut summary = format!(
            "Verbindung „{}“ gespeichert und verbunden. Werkzeuge: {}.",
            connector.name,
            if exposed.is_empty() {
                "keine".into()
            } else {
                exposed.join(", ")
            }
        );
        if let Some(problem) = status
            .iter()
            .find(|s| s.id == connector.id && !s.ok)
            .map(|s| s.error.clone())
        {
            summary.push_str(&format!(" Beim Neuverbinden gab es ein Problem: {problem}"));
        }
        if connector.kind == "http" {
            summary.push_str(
                " Braucht der Server einen Zugangsschlüssel, trägt der Nutzer ihn unter Einstellungen › Verbindungen ein.",
            );
        }
        Ok(Outcome::text(summary))
    }
}

pub struct RemoveConnector;

#[async_trait]
impl Tool for RemoveConnector {
    fn name(&self) -> &'static str {
        "remove_connector"
    }
    fn description(&self) -> &'static str {
        "Entfernt eine gespeicherte Verbindung zu einer App (MCP-Server). Name oder Kennung angeben."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{
            "name":{"type":"string","description":"Name oder Kennung der Verbindung."}
        },"required":["name"]})
    }
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn label(&self, args: &Value) -> String {
        format!("Verbindung „{}“ entfernen", text(&args["name"]))
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let services = services(ctx)?;
        let wanted = text(&args["name"]);
        let mut removed = String::new();
        services.update_settings(&mut |settings: &mut Settings| {
            let index = settings
                .connectors
                .iter()
                .position(|c| c.id == wanted || c.name.eq_ignore_ascii_case(&wanted))
                .ok_or_else(|| anyhow!("Keine Verbindung „{wanted}“ gespeichert."))?;
            removed = settings.connectors.remove(index).name;
            Ok(())
        })?;
        services.refresh_connectors().await;
        Ok(Outcome::text(format!("Verbindung „{removed}“ entfernt.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_settings_change_and_values_are_checked() {
        let mut settings = Settings::default();
        assert_eq!(
            apply_setting(&mut settings, "memory_mode", &json!("sparsam")).unwrap(),
            "spar"
        );
        assert_eq!(settings.memory_mode, "spar");
        apply_setting(&mut settings, "speech_rate", &json!("1,2")).unwrap();
        assert_eq!(settings.speech_rate, 1.2);
        assert_eq!(
            apply_setting(&mut settings, "speech_rate", &json!("slow")).unwrap(),
            "1.05"
        );
        apply_setting(&mut settings, "speech_rate", &json!("langsamer")).unwrap();
        apply_setting(&mut settings, "speech_rate", &json!("langsamer")).unwrap();
        assert_eq!(settings.speech_rate, 0.75);
        assert!(apply_setting(&mut settings, "speech_rate", &json!("3")).is_err());
        apply_setting(&mut settings, "speak", &json!("nein")).unwrap();
        assert!(!settings.speak);
        apply_setting(&mut settings, "speech_pause_ms", &json!("lang")).unwrap();
        assert_eq!(settings.speech_pause_ms, 2000);
        apply_setting(&mut settings, "voice_gender", &json!("auto")).unwrap();
        assert_eq!(settings.voice_gender, "");
        apply_setting(&mut settings, "user_name", &json!(" Alex ")).unwrap();
        assert_eq!(settings.user_name, "Alex");
        assert!(settings.validate().is_ok());
        // Rechte und Anbieter bleiben beim Nutzer.
        assert!(apply_setting(&mut settings, "provider", &json!("openai")).is_err());
        assert!(apply_setting(&mut settings, "tool_permissions", &json!({})).is_err());
        let view = editable_view(&settings);
        assert_eq!(view.as_array().unwrap().len(), EDITABLE.len());
        assert_eq!(view[0]["value"], "Alex");
    }

    #[test]
    fn connectors_are_built_from_arguments() {
        let local = connector_from(
            &json!({"name": "Dateien", "command": "npx", "args": ["-y", "server"]}),
            &[],
        )
        .unwrap();
        assert_eq!(local.id, "dateien");
        assert_eq!(local.kind, "stdio");
        assert_eq!(local.args, vec!["-y", "server"]);
        let remote = connector_from(
            &json!({"name": "Git Hub", "url": "https://api.example.com/mcp"}),
            std::slice::from_ref(&local),
        )
        .unwrap();
        assert_eq!(
            (remote.id.as_str(), remote.kind.as_str()),
            ("github", "http")
        );
        // Gleicher Name ersetzt und behält die Kennung; ein neuer Name bekommt eine freie.
        let again = connector_from(
            &json!({"name": "dateien", "command": "uvx"}),
            std::slice::from_ref(&local),
        )
        .unwrap();
        assert_eq!(again.id, "dateien");
        assert_eq!(connector_id("Dateien!", &["dateien".into()]), "dateien2");
        assert_eq!(connector_id("Größe", &[]), "groesse");
        assert!(connector_from(&json!({"name": "X"}), &[]).is_err());
        assert!(connector_from(&json!({"name": "X", "url": "http://example.com"}), &[]).is_err());
    }
}
