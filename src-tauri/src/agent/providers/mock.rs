//! Mock-Provider für Tests und den Offline-Betrieb ohne Konto/Key.
//! Reagiert auf Stichwörter mit einem Tool-Aufruf, sonst mit festem Text.

use super::{Chunk, Provider, Sink, ToolCall, Turn};
use async_trait::async_trait;
use regex::Regex;
use serde_json::json;
use std::sync::LazyLock;

const ASK_DURATION: &str = "Wie lange soll ich nach bezahlten Aufträgen suchen? Du kannst zum Beispiel „45 Minuten“ oder „2 Stunden und 15 Minuten“ sagen.";

static TIME_PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)(-?[0-9]+(?:[.,][0-9]+)?|anderthalb|eineinhalb|dreiviertel|viertel|halbe[nrs]?|
            eine[nrm]?|eins?|zwei|drei|vier|fünfzehn|fünf|sechs|sieben|acht|neun|zehn|elf|zwölf|zwanzig|dreißig)
            \s*(sekunden?|sek|stunden?|std|minuten?|min|tagen?|tag|wochen?|[smhw])"
    ).unwrap()
});

fn duration_seconds(text: &str) -> Option<i64> {
    let mut total = 0.0;
    let mut previous = None;
    let mut cursor = 0;
    while let Some(captures) = TIME_PART.captures_at(text, cursor) {
        let part = captures.get(0)?;
        if text[part.end()..].starts_with(char::is_alphabetic) {
            // A short unit can be the beginning of the next word, e.g. the h in "eine halbe".
            cursor = part.start() + part.as_str().chars().next()?.len_utf8();
            continue;
        }
        cursor = part.end();
        if let Some(end) = previous {
            if !matches!(text[end..part.start()].trim(), "" | "und" | ",") {
                return None;
            }
        } else if text[..part.start()].trim_end().ends_with("minus") {
            return None;
        } else if text[..part.start()].ends_with(char::is_alphanumeric) {
            continue;
        }
        let number = match &captures[1] {
            "anderthalb" | "eineinhalb" => 1.5,
            "dreiviertel" => 0.75,
            "viertel" => 0.25,
            n if n.starts_with("halb") => 0.5,
            n if n.starts_with("ein") => 1.0,
            "zwei" => 2.0,
            "drei" => 3.0,
            "vier" => 4.0,
            "fünf" => 5.0,
            "sechs" => 6.0,
            "sieben" => 7.0,
            "acht" => 8.0,
            "neun" => 9.0,
            "zehn" => 10.0,
            "elf" => 11.0,
            "zwölf" => 12.0,
            "fünfzehn" => 15.0,
            "zwanzig" => 20.0,
            "dreißig" => 30.0,
            n => n.replace(',', ".").parse::<f64>().ok()?,
        };
        if number < 0.0 {
            return None;
        }
        let unit = &captures[2];
        let scale = match unit.chars().next()? {
            'w' => 604800,
            't' => 86400,
            'h' => 3600,
            's' if unit.starts_with("st") => 3600,
            'm' => 60,
            _ => 1,
        };
        total += number * f64::from(scale);
        previous = Some(part.end());
    }
    (total >= 1.0 && total < i64::MAX as f64).then(|| total.round() as i64)
}

pub struct MockProvider;

#[async_trait]
impl Provider for MockProvider {
    fn id(&self) -> &'static str {
        "mock"
    }

    async fn run(&self, turn: Turn<'_>, sink: &mut Sink<'_>) -> anyhow::Result<()> {
        let last_raw = turn
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content.as_str())
            .unwrap_or_default();
        if last_raw.starts_with("[Angehängte Dateien") {
            let names: Vec<&str> = last_raw
                .lines()
                .filter_map(|line| {
                    line.strip_prefix("=== Anhang ")
                        .and_then(|rest| rest.split_once(": "))
                        .map(|(_, after)| after.split(" (").next().unwrap_or(after))
                })
                .collect();
            let reply = if names.is_empty() {
                "Ich habe die angehängten Inhalte lokal im Mock-Modus geprüft.".to_string()
            } else {
                format!(
                    "Ich habe die {} im Mock-Modus ausgewertet: {}. Für den vollständigen inhaltlichen Vergleich wähle unter Einstellungen einen echten KI-Anbieter.",
                    if names.len() == 1 { "Datei" } else { "Dateien" },
                    names.join(", ")
                )
            };
            sink(Chunk::Text(reply));
            sink(Chunk::Done);
            return Ok(());
        }
        let last = last_raw.to_lowercase();

        // Antwort auf ein bereits ausgeführtes Tool: kurz zusammenfassen.
        let has_tool_result = turn
            .messages
            .last()
            .map(|m| m.role == "tool")
            .unwrap_or(false);
        if has_tool_result {
            if turn
                .messages
                .iter()
                .rev()
                .nth(1)
                .and_then(|m| m.tool_calls.as_ref())
                .is_some_and(|calls| {
                    calls.iter().any(|call| {
                        matches!(call.name.as_str(), "earning_research" | "payout_options")
                    })
                })
            {
                sink(Chunk::Text(turn.messages.last().unwrap().content.clone()));
                sink(Chunk::Done);
                return Ok(());
            }
            for word in ["Hier", "ist", "das", "Ergebnis."] {
                sink(Chunk::Text(format!("{word} ")));
            }
            sink(Chunk::Done);
            return Ok(());
        }

        let money_request = last.contains("geld")
            && (last.contains("verdien")
                || last.contains("ranhol")
                || last.contains("ran hol")
                || last.contains("so viel geld wie möglich"));
        let payout = last.contains("auszahl")
            || (last.contains("zahl") && last.contains("geld") && last.contains("aus"));
        if payout {
            if turn.tools.iter().any(|t| t.name == "payout_options") {
                sink(Chunk::ToolCall(ToolCall {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: "payout_options".into(),
                    arguments: json!({}),
                }));
            } else {
                sink(Chunk::Text(
                    "Aktiviere Business und Web & Wetter für die Auszahlungswege.".into(),
                ));
            }
            sink(Chunk::Done);
            return Ok(());
        }
        let follow_up = turn
            .messages
            .iter()
            .rev()
            .nth(1)
            .is_some_and(|m| m.role == "assistant" && m.content == ASK_DURATION);
        let topic = last.contains("auftragsrecherche")
            || last.contains("auftragssuche")
            || last.contains("bezahlten aufträgen")
            || last.contains("bezahlte aufträge");
        let duration = duration_seconds(&last);
        if topic || money_request || (follow_up && duration.is_some()) {
            if !turn.tools.iter().any(|t| t.name == "earning_research") {
                sink(Chunk::Text(
                    "Aktiviere Business in den Einstellungen für die Auftragssuche.".into(),
                ));
                sink(Chunk::Done);
                return Ok(());
            }
            let args = if last.contains("stopp")
                || last.contains("beende")
                || last.contains("abbrechen")
            {
                json!({"action":"stop"})
            } else if topic
                && (last.contains("status") || last.contains("stand") || last.contains("zeig"))
            {
                json!({"action":"status"})
            } else if let Some(seconds) = duration {
                json!({"action":"start","duration_seconds":seconds})
            } else {
                sink(Chunk::Text(ASK_DURATION.into()));
                sink(Chunk::Done);
                return Ok(());
            };
            sink(Chunk::ToolCall(ToolCall {
                id: uuid::Uuid::new_v4().to_string(),
                name: "earning_research".into(),
                arguments: args,
            }));
            sink(Chunk::Done);
            return Ok(());
        }

        if last.contains("wetter") && turn.tools.iter().any(|t| t.name == "get_weather") {
            let city = if last.contains("wien") { "Wien" } else { "" };
            sink(Chunk::ToolCall(ToolCall {
                id: uuid::Uuid::new_v4().to_string(),
                name: "get_weather".into(),
                arguments: json!({ "city": city }),
            }));
            sink(Chunk::Done);
            return Ok(());
        }

        // "Merk dir, dass ..." → Gedächtnis-Werkzeug mit dem Rest des Satzes.
        if let Some(position) = last.find("merk dir") {
            if turn.tools.iter().any(|t| t.name == "remember") {
                let fact = last[position + "merk dir".len()..]
                    .trim_start_matches([',', ':', ' '])
                    .trim_start_matches("dass ")
                    .trim();
                if !fact.is_empty() {
                    sink(Chunk::ToolCall(ToolCall {
                        id: uuid::Uuid::new_v4().to_string(),
                        name: "remember".into(),
                        arguments: json!({ "fact": fact }),
                    }));
                    sink(Chunk::Done);
                    return Ok(());
                }
            }
        }

        for word in ["Alles", "klar", "—", "Mock-Modus", "aktiv."] {
            sink(Chunk::Text(format!("{word} ")));
        }
        sink(Chunk::Done);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::providers::{Msg, ToolSpec};

    fn collect(messages: &[Msg], tools: &[ToolSpec]) -> Vec<Chunk> {
        let p = MockProvider;
        let mut out = Vec::new();
        let turn = Turn {
            system: "",
            messages,
            tools,
        };
        tauri_safe_block(async {
            p.run(turn, &mut |c| out.push(c)).await.unwrap();
        });
        out
    }

    // Kleiner Block-on-Helfer ohne Tauri-Laufzeit.
    fn tauri_safe_block<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    fn weather_tool() -> ToolSpec {
        ToolSpec {
            name: "get_weather".into(),
            description: String::new(),
            parameters: serde_json::json!({}),
        }
    }

    #[test]
    fn asks_for_weather_tool_on_keyword() {
        let msgs = vec![Msg::user("Wie ist das Wetter in Wien?")];
        let chunks = collect(&msgs, &[weather_tool()]);
        let call = chunks.iter().find_map(|c| match c {
            Chunk::ToolCall(tc) => Some(tc),
            _ => None,
        });
        assert!(call.is_some(), "Mock soll get_weather aufrufen");
        assert_eq!(call.unwrap().arguments["city"], "Wien");
    }

    #[test]
    fn plain_text_without_tools() {
        let msgs = vec![Msg::user("Hallo")];
        let chunks = collect(&msgs, &[]);
        assert!(chunks.iter().any(|c| matches!(c, Chunk::Text(_))));
        assert_eq!(chunks.last(), Some(&Chunk::Done));
    }

    #[test]
    fn earning_commands_use_the_requested_budget_and_follow_up() {
        let spec = ToolSpec {
            name: "earning_research".into(),
            description: String::new(),
            parameters: json!({}),
        };
        let tools = [spec];
        let command = Msg::user("Hol in 2h so viel Geld wie möglich ran");
        assert!(collect(&[command], &tools).iter().any(
            |c| matches!(c, Chunk::ToolCall(call) if call.name == "earning_research" && call.arguments["duration_seconds"] == 7200)
        ));
        let first = Msg::user("Verdiene so viel Geld wie möglich");
        assert!(collect(std::slice::from_ref(&first), &tools)
            .contains(&Chunk::Text(ASK_DURATION.into())));
        let replies = collect(
            &[first, Msg::assistant(ASK_DURATION), Msg::user("1h30min")],
            &tools,
        );
        assert!(replies.iter().any(
            |c| matches!(c,Chunk::ToolCall(call) if call.arguments["duration_seconds"]==5400)
        ));
        for (text, seconds) in [
            ("für sechs stunden", 21600),
            ("1,5 tage", 129600),
            ("zwei wochen", 1209600),
            ("eine halbe stunde", 1800),
            ("45 sekunden", 45),
        ] {
            assert_eq!(duration_seconds(text), Some(seconds));
        }
        assert_eq!(duration_seconds("-5 minuten"), None);
        assert_eq!(duration_seconds("minus fünf minuten"), None);
    }

    #[test]
    fn payout_request_shows_options_only_when_enabled() {
        let messages = [Msg::user("Zahl mein Geld aus")];
        let tools = crate::tools::Registry::standard().specs();
        let chunks = collect(&messages, &tools);
        assert!(chunks.iter().any(|c| matches!(c, Chunk::ToolCall(call) if call.name == "payout_options" && call.arguments == json!({}))));
        assert!(!collect(&messages, &[])
            .iter()
            .any(|c| matches!(c, Chunk::ToolCall(_))));
    }
}
