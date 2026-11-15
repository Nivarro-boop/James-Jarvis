//! Mock-Provider für Tests und den Offline-Betrieb ohne Konto/Key.
//! Reagiert auf Stichwörter mit einem Tool-Aufruf, sonst mit festem Text.

use super::{Chunk, Provider, Sink, ToolCall, Turn};
use async_trait::async_trait;
use serde_json::json;

pub struct MockProvider;

#[async_trait]
impl Provider for MockProvider {
    fn id(&self) -> &'static str {
        "mock"
    }

    async fn run(&self, turn: Turn<'_>, sink: &mut Sink<'_>) -> anyhow::Result<()> {
        let last = turn
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content.to_lowercase())
            .unwrap_or_default();

        // Antwort auf ein bereits ausgeführtes Tool: kurz zusammenfassen.
        let has_tool_result = turn
            .messages
            .last()
            .map(|m| m.role == "tool")
            .unwrap_or(false);
        if has_tool_result {
            for word in ["Hier", "ist", "das", "Ergebnis."] {
                sink(Chunk::Text(format!("{word} ")));
            }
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
}
