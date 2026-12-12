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

/// Zerlegt eine Befehlszeile in Wörter. "…" hält ein Wort mit Leerzeichen zusammen,
/// etwa "C:\\Program Files\\nodejs\\node.exe"; Backslashes bleiben, wie sie sind.
fn command_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// Webadresse, auch in Großbuchstaben („Https://…“ nach automatischer Großschreibung).
fn is_web(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

fn runnable(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    [".exe", ".cmd", ".bat"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn drive_path(word: &str) -> bool {
    let bytes = word.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

/// Programm und Argumente aus einer Befehlszeile. Ein Programmpfad mit Leerzeichen ohne
/// Anführungszeichen („C:\\Program Files\\x\\server.exe stdio“) bleibt bis zum ersten Wort auf
/// .exe/.cmd/.bat zusammen. Ohne solches Wort lehnt James ab: Sonst startete Windows womöglich
/// „C:\\Program.exe“ statt des freigegebenen Programms.
fn split_command(line: &str) -> Result<(String, Vec<String>)> {
    let line = line.trim();
    if !line.contains(char::is_whitespace) || std::path::Path::new(line).is_file() {
        return Ok((line.trim_matches('"').to_string(), Vec::new()));
    }
    let words = command_words(line);
    let Some(first) = words.first().cloned() else {
        return Ok((String::new(), Vec::new()));
    };
    let continues = words.get(1).is_some_and(|next| {
        next.contains(['\\', '/']) && !drive_path(next) && !next.starts_with('-')
    });
    if drive_path(&first)
        && !runnable(&first)
        && !std::path::Path::new(&first).is_file()
        && continues
    {
        if let Some(end) = words.iter().position(|word| runnable(word)) {
            return Ok((
                words[..=end].join(" "),
                join_spaced_paths(&words[end + 1..]),
            ));
        }
        bail!(
            "Ein Programmpfad mit Leerzeichen gehört in Anführungszeichen, etwa \"C:\\Program Files\\…\\server.exe\"."
        );
    }
    Ok((first, join_spaced_paths(&words[1..])))
}

/// Ein Pfad mit Leerzeichen ohne Anführungszeichen („C:\\Users\\Max Mustermann\\Dokumente“) wird
/// wieder ein Argument, wenn es den zusammengesetzten Pfad auf diesem PC gibt.
fn join_spaced_paths(words: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut take = 1;
        if drive_path(&words[i]) {
            if let Some(end) = (i + 2..=words.len())
                .rev()
                .find(|&end| std::path::Path::new(&words[i..end].join(" ")).exists())
            {
                take = end - i;
            }
        }
        out.push(words[i..i + take].join(" "));
        i += take;
    }
    out
}

/// Programme, mit denen MCP-Server üblicherweise starten.
const LAUNCHERS: [&str; 13] = [
    "npx", "uvx", "uv", "node", "python", "python3", "py", "docker", "deno", "bun", "bunx", "pnpm",
    "pipx",
];

const QUOTES: &[char] = &['"', '\'', '„', '“', '”', '»', '«', '`'];

/// Befehl oder Webadresse für eine Verbindung, so wie der Nutzer sie selbst geschrieben hat.
/// Ein Befehl beginnt mit einem bekannten Startprogramm (oder einer .exe) am Zeilenanfang, nach
/// einem Doppelpunkt oder in Anführungszeichen und reicht bis zum Zeilenende (oder zum
/// schließenden Anführungszeichen). Gibt es mehrere Befehle oder Adressen, rät James nicht.
fn connector_target(request: &str) -> Option<String> {
    let (mut commands, mut urls) = (Vec::new(), Vec::new());
    for line in request.lines() {
        let mut previous: Option<&str> = None;
        for word in line.split_whitespace() {
            let quoted = word.starts_with(QUOTES);
            let bare = word.trim_start_matches(QUOTES);
            let written =
                bare.trim_end_matches(|c: char| QUOTES.contains(&c) || ",;:.!?)".contains(c));
            let lower = written.to_lowercase();
            if is_web(&lower) {
                urls.push(written.to_string());
            } else {
                let program = lower.rsplit(['\\', '/']).next().unwrap_or("");
                // Befehle stehen kleingeschrieben da; „Python“ im Satz ist das Wort, nicht der Befehl.
                let launcher = LAUNCHERS.contains(&program) && written == lower;
                let at_start = quoted || previous.is_none_or(|word| word.ends_with(':'));
                if (launcher || runnable(program)) && at_start {
                    let start = bare.as_ptr() as usize - line.as_ptr() as usize;
                    commands.push(command_until_end(&line[start..], quoted));
                    // Der Rest der Zeile (auch eine Adresse darin) gehört zu diesem Befehl.
                    break;
                }
            }
            previous = Some(word);
        }
    }
    match (commands.len(), urls.len()) {
        (1, 0) => commands.pop(),
        (0, 1) => urls.pop(),
        _ => None,
    }
}

/// Befehl bis zum Zeilenende, in Anführungszeichen bis zum schließenden; ohne Satzzeichen am Ende.
fn command_until_end(rest: &str, quoted: bool) -> String {
    let mut command = if quoted {
        rest.split(QUOTES).next().unwrap_or(rest)
    } else {
        rest
    }
    .trim_end();
    // Schließende Anführungszeichen und Satzende weg, aber keine Auslassung wie „..“.
    loop {
        let mut next = command.trim_end_matches(QUOTES).trim_end();
        if next.ends_with(['.', '!']) && !next.ends_with("..") {
            next = next[..next.len() - 1].trim_end();
        }
        if next.len() == command.len() {
            break;
        }
        command = next;
    }
    command.to_string()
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
    let mut url = text(&args["url"]);
    let mut command = text(&args["command"]);
    let mut args_list: Vec<String> = match &args["args"] {
        Value::Array(items) => items.iter().map(text).filter(|a| !a.is_empty()).collect(),
        Value::String(line) => command_words(line),
        _ => Vec::new(),
    };
    // Kleine Modelle schreiben den ganzen Befehl gern in url oder in command. Keine Webadresse in url
    // ist ein Befehl; ein Befehl mit Leerzeichen (und kein vorhandener Pfad) wird in Wörter zerlegt.
    if !url.is_empty() && !is_web(&url) && command.is_empty() {
        command = std::mem::take(&mut url);
    }
    if !command.is_empty() {
        let (program, mut words) = split_command(&command)?;
        words.extend(args_list);
        args_list = words;
        command = program;
    }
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
             (der ganze Befehl, etwa „npx -y paket“), für einen Server mit url (https://…)."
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
         verbindet sie sofort; danach stehen ihre Werkzeuge als mcp_… bereit. Für ein Programm auf diesem PC den \
         ganzen Befehl in command schreiben (etwa „npx -y @modelcontextprotocol/server-filesystem C:\\Temp“), \
         für einen entfernten Server url (https://…). Gleicher Name ersetzt die vorhandene Verbindung. Nur auf Wunsch des Nutzers; der Nutzer gibt jede Verbindung frei."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{
            "name":{"type":"string","description":"Anzeigename, etwa „Dateien“ oder „GitHub“."},
            "command":{"type":"string","description":"Befehl für einen lokalen MCP-Server, gern samt Argumenten, etwa „npx -y paket C:\\Temp“."},
            "args":{"type":"array","items":{"type":"string"},"maxItems":24,"description":"Weitere Argumente (optional)."},
            "url":{"type":"string","description":"Adresse eines entfernten MCP-Servers (Streamable HTTP)."}
        },"required":["name"]})
    }
    fn repair(&self, args: &mut Value, request: &str) {
        let Some(map) = args.as_object_mut() else {
            return;
        };
        // Kleine Modelle übernehmen gern „query“ aus find_tools als Namen.
        if !map.contains_key("name") {
            if let Some(query) = map.remove("query") {
                map.insert("name".into(), query);
            }
        }
        // Ein Befehl in url ist ein Befehl.
        let field = |map: &serde_json::Map<String, Value>, key: &str| {
            text(map.get(key).unwrap_or(&Value::Null))
        };
        let url = field(map, "url");
        if !url.is_empty() && !is_web(&url) && field(map, "command").is_empty() {
            map.remove("url");
            map.insert("command".into(), json!(url));
        }
        // Und sie lassen den Befehl weg, obwohl der Nutzer ihn wörtlich genannt hat. Den nimmt
        // James dann aus der Bitte; vor dem Speichern fragt James ohnehin nach (Risk::Confirm).
        if field(map, "command").is_empty() && field(map, "url").is_empty() {
            if let Some(target) = connector_target(request) {
                // Erfundene Einzelteile gehören nicht zum Befehl des Nutzers.
                map.remove("args");
                let key = if is_web(&target) { "url" } else { "command" };
                map.insert(key.into(), json!(target));
            }
        }
        // Schon hier in Programm und Argumente zerlegen: Die Freigabe zeigt genau, was startet.
        let command = field(map, "command");
        if command.contains(char::is_whitespace) {
            if let Ok((program, mut words)) = split_command(&command) {
                if let Some(Value::Array(given)) = map.get("args") {
                    words.extend(given.iter().map(text));
                }
                map.insert("command".into(), json!(program));
                map.insert("args".into(), json!(words));
            }
        }
    }
    fn risk(&self) -> Risk {
        // Ein lokaler Server ist ein Programm, das auf diesem PC läuft.
        Risk::Confirm
    }
    fn label(&self, args: &Value) -> String {
        let name = text(&args["name"]);
        let url = text(&args["url"]);
        if is_web(&url) {
            return format!("Verbindung „{name}“ speichern: Server {url}");
        }
        // Wörter mit Leerzeichen in Anführungszeichen: So sieht man, wo der Programmpfad endet.
        let mut line = vec![match text(&args["command"]) {
            command if command.is_empty() => url,
            command => command,
        }];
        if let Value::Array(items) = &args["args"] {
            line.extend(items.iter().map(text));
        }
        let line: Vec<String> = line
            .into_iter()
            .map(|word| {
                if word.contains(char::is_whitespace) {
                    format!("\"{word}\"")
                } else {
                    word
                }
            })
            .collect();
        format!(
            "Verbindung „{name}“ speichern, startet dieses Programm: {}",
            line.join(" ")
        )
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

    #[test]
    fn whole_command_lines_are_split_wherever_the_model_put_them() {
        let line = "npx -y @modelcontextprotocol/server-filesystem C:/Temp";
        for args in [
            json!({"name": "Dateien", "url": line}),
            json!({"name": "Dateien", "command": line}),
        ] {
            let connector = connector_from(&args, &[]).unwrap();
            assert_eq!(connector.kind, "stdio");
            assert_eq!(connector.command, "npx");
            assert_eq!(
                connector.args,
                vec!["-y", "@modelcontextprotocol/server-filesystem", "C:/Temp"]
            );
        }
        let kept = connector_from(
            &json!({"name": "Dateien", "command": "npx -y", "args": ["server"]}),
            &[],
        )
        .unwrap();
        assert_eq!(kept.args, vec!["-y", "server"]);

        let quoted = connector_from(
            &json!({"name": "Node", "command": "\"C:/Program Files/nodejs/node.exe\" server.js --port 3"}),
            &[],
        )
        .unwrap();
        assert_eq!(quoted.command, "C:/Program Files/nodejs/node.exe");
        assert_eq!(quoted.args, vec!["server.js", "--port", "3"]);
    }

    #[test]
    fn missing_command_comes_from_the_users_own_words() {
        let tool = AddConnector;
        // So hat Qwen 2B es wirklich aufgerufen: nur der Name, der Befehl fehlt.
        let mut call = json!({"name": "Dateien", "value": "C:\\Temp"});
        tool.repair(
            &mut call,
            "Richte die MCP-Verbindung „Dateien“ ein: npx -y @modelcontextprotocol/server-filesystem C:\\Temp",
        );
        let connector = connector_from(&call, &[]).unwrap();
        assert_eq!(connector.command, "npx");
        assert_eq!(
            connector.args,
            vec!["-y", "@modelcontextprotocol/server-filesystem", "C:\\Temp"]
        );

        let mut call = json!({"query": "Wetter"});
        tool.repair(
            &mut call,
            "Verbinde den MCP-Server „Wetter“ unter https://example.com/mcp.",
        );
        assert_eq!(call["name"], "Wetter");
        assert_eq!(call["url"], "https://example.com/mcp");

        // In Anführungszeichen und mit Punkt am Satzende.
        assert_eq!(
            connector_target("Bitte „uvx mcp-server-time“."),
            Some("uvx mcp-server-time".into())
        );
        // Was das Modell schon angegeben hat, bleibt (nur in Programm und Argumente zerlegt).
        let mut given = json!({"name": "A", "command": "node a.js"});
        tool.repair(&mut given, "npx -y anderes");
        assert_eq!(given["command"], "node");
        assert_eq!(given["args"], json!(["a.js"]));
        // Ohne Befehl in der Bitte wird nichts geraten.
        let mut none = json!({"name": "A"});
        tool.repair(&mut none, "Richte eine Verbindung zu Notion ein");
        assert!(none.get("command").is_none() && none.get("url").is_none());
        // Ein Wort wie „Python“ im Satz ist noch kein Befehl … aber ein Startprogramm schon.
        assert_eq!(connector_target("Ich lerne gerade Python."), None);
        assert_eq!(
            connector_target("python -m server"),
            Some("python -m server".into())
        );
        // Ein Startprogramm mitten im Satz ist kein Befehl, eine Adresse im Befehl ein Argument.
        assert_eq!(
            connector_target(
                "Ich habe node installiert, richte ein: npx -y mcp-remote https://x.com/sse"
            ),
            Some("npx -y mcp-remote https://x.com/sse".into())
        );
        // Zwei Möglichkeiten: nichts raten.
        assert_eq!(
            connector_target("Richte ein: npx -y a\nDoku: https://example.com"),
            None
        );
        assert_eq!(connector_target("Erst: uvx a\nDann: uvx b"), None);
    }

    #[test]
    fn program_paths_with_spaces_stay_whole() {
        let (program, args) =
            split_command("C:\\Program Files\\GitHub\\github-mcp-server.exe stdio").unwrap();
        assert_eq!(program, "C:\\Program Files\\GitHub\\github-mcp-server.exe");
        assert_eq!(args, vec!["stdio"]);
        // Ohne .exe ist unklar, wo der Pfad endet: lieber ablehnen als C:\\Program.exe starten.
        assert!(split_command("C:\\Program Files\\nodejs\\node server.js").is_err());
        // Ein vorhandener Ordner mit Leerzeichen bleibt ein Argument.
        let folder = std::env::temp_dir().join("James Test Ordner");
        std::fs::create_dir_all(&folder).unwrap();
        let line = format!("npx -y server {} --lesen", folder.display());
        let (program, args) = split_command(&line).unwrap();
        assert_eq!(program, "npx");
        assert_eq!(
            args,
            vec![
                "-y".to_string(),
                "server".into(),
                folder.display().to_string(),
                "--lesen".into()
            ]
        );
        let _ = std::fs::remove_dir(&folder);

        // Die Freigabe zeigt, was startet; großgeschriebene Adressen bleiben Adressen.
        let tool = AddConnector;
        let mut call = json!({"name": "GitHub", "command": "C:\\Program Files\\GitHub\\github-mcp-server.exe stdio"});
        tool.repair(&mut call, "");
        assert_eq!(
            tool.label(&call),
            "Verbindung „GitHub“ speichern, startet dieses Programm: \"C:\\Program Files\\GitHub\\github-mcp-server.exe\" stdio"
        );
        let web =
            connector_from(&json!({"name": "W", "url": "Https://example.com/mcp"}), &[]).unwrap();
        assert_eq!(web.kind, "http");
        // Argumentlisten bestehen die Prüfung der Werkzeugargumente.
        crate::security::validate_arguments(
            &json!({"name": "D", "command": "npx", "args": ["-y", "server"]}),
            &tool.parameters(),
        )
        .unwrap();
    }
}
