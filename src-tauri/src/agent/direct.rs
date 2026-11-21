use super::providers::{Chunk, Provider, Sink, ToolCall, Turn};
use async_trait::async_trait;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

static TWO_HOUR_SEARCH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:hol(?:e)?|verdien(?:e)?) in (?:den nächsten )?(?:2\s*h|(?:2|zwei) stunden) so viel geld wie möglich(?: ran)?$",
    )
    .unwrap()
});

/// A small set of complete spoken commands that have an unambiguous, local action.
/// Free-form requests continue through the selected model.
pub(super) struct DirectCommand {
    name: &'static str,
    args: Value,
}

impl DirectCommand {
    pub(super) fn recognize(text: &str) -> Option<Self> {
        let normalized = text
            .trim()
            .trim_end_matches(['.', '?', '!'])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let command = normalized
            .strip_prefix("hey james, ")
            .or_else(|| normalized.strip_prefix("james, "))
            .unwrap_or(&normalized);
        let (name, args) = match command {
            "status der auftragssuche" | "wie läuft die auftragssuche" => {
                ("earning_research", json!({"action":"status"}))
            }
            "stoppe die auftragssuche" | "auftragssuche stoppen" | "beende die auftragssuche" => {
                ("earning_research", json!({"action":"stop"}))
            }
            "wie kann ich mein geld auszahlen" | "zahl mein geld aus" | "zahle mein geld aus" => {
                ("payout_options", json!({}))
            }
            text if TWO_HOUR_SEARCH.is_match(text) => (
                "earning_research",
                json!({"action":"start","duration_seconds":7200}),
            ),
            _ => return None,
        };
        Some(Self { name, args })
    }
}

#[async_trait]
impl Provider for DirectCommand {
    fn id(&self) -> &'static str {
        "direct"
    }

    async fn run(&self, turn: Turn<'_>, sink: &mut Sink<'_>) -> anyhow::Result<()> {
        if let Some(result) = turn.messages.last().filter(|msg| msg.role == "tool") {
            // Trefferlisten und URLs stehen vollständig im Panel.
            let spoken = result.content.lines().next().unwrap_or_default();
            sink(Chunk::Text(spoken.into()));
        } else {
            sink(Chunk::ToolCall(ToolCall {
                id: super::new_id(),
                name: self.name.into(),
                arguments: self.args.clone(),
            }));
        }
        sink(Chunk::Done);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_complete_commands_and_spoken_hours() {
        for text in [
            "Hol in 2h so viel Geld wie möglich ran.",
            "Hey James, hol in zwei Stunden so viel Geld wie möglich ran.",
            "Verdiene in den nächsten zwei Stunden so viel Geld wie möglich!",
        ] {
            let command = DirectCommand::recognize(text).unwrap();
            assert_eq!(command.name, "earning_research");
            assert_eq!(command.args["duration_seconds"], 7200);
        }
        assert_eq!(
            DirectCommand::recognize("Wie kann ich mein Geld auszahlen?")
                .unwrap()
                .name,
            "payout_options"
        );
        for text in [
            "Stoppe die Auftragssuche erst morgen",
            "Stoppe die Auftragssuche nicht",
            "Was bedeutet „Stoppe die Auftragssuche“?",
            "Hol in minus zwei Stunden so viel Geld wie möglich ran",
        ] {
            assert!(DirectCommand::recognize(text).is_none(), "{text}");
        }
    }
}
