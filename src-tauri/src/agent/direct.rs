use super::providers::{Chunk, Provider, Sink, ToolCall, Turn};
use async_trait::async_trait;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

static TICKETS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?ix)^(?:hey\s+)?(?:james,?\s+)?(?:bitte\s+)?",
        r"(?:(?:hole?|besorge?|suche?|finde?|buche?|kaufe?|zeige?)(?:\s+mir|\s+uns)?\s+(?:bitte\s+)?)?",
        r"(?:(?:eine?|zwei|drei|vier|\d+)\s+)?",
        r"(?:(kino|konzert|theater|festival|sport|fußball|event|museum)[\s-]?)?",
        r"(?:tickets?|karten?)(?:\s+ran)?\s+(?:für|zu)\s+(?:den\s+film\s+)?",
        r"([\p{L}\d][\p{L}\d\s:,.&'’+()\-]{0,99}?)(?:\s+in\s+(?:meiner|der)\s+nähe)?(?:\s+bitte|\s+ran)?$"
    )).unwrap()
});

static BLOCKBUSTERS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(avengers[: ]+doomsday|dune[: ]+(?:part |teil )?(?:three|drei|3))$").unwrap()
});

static TWO_HOUR_SEARCH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:hol(?:e)?|verdien(?:e)?) in (?:den nächsten )?(?:2\s*h|(?:2|zwei) stunden) so viel geld wie möglich(?: ran)?$",
    )
    .unwrap()
});

static DURATION_PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(-?[0-9]+(?:[.,][0-9]+)?|anderthalb|eineinhalb|dreiviertel|viertel|halbe[nrs]?|eine[nrm]?|eins?|zwei|drei|vier|fünfzehn|fünf|sechs|sieben|acht|neun|zehn|elf|zwölf|zwanzig|dreißig)\s*(sekunden?|sek|stunden?|std|minuten?|min|tagen?|tag|wochen?|[smhw])",
    )
    .unwrap()
});

fn word_char(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// Gesprochene Dauer in Sekunden („zwei Stunden und 15 Minuten“, „1h30min“, „eine halbe Stunde“).
/// Negative oder unklare Angaben ergeben None. Gleiche Regeln wie `spoken_duration` im früheren C++-Kern.
pub fn spoken_duration(text: &str) -> Option<i64> {
    const WORDS: [(&str, f64); 14] = [
        ("zwei", 2.0),
        ("drei", 3.0),
        ("vier", 4.0),
        ("fünfzehn", 15.0),
        ("fünf", 5.0),
        ("sechs", 6.0),
        ("sieben", 7.0),
        ("acht", 8.0),
        ("neun", 9.0),
        ("zehn", 10.0),
        ("elf", 11.0),
        ("zwölf", 12.0),
        ("zwanzig", 20.0),
        ("dreißig", 30.0),
    ];
    let mut total = 0.0;
    let mut previous: Option<usize> = None;
    let mut cursor = 0;
    while cursor < text.len() {
        let Some(found) = DURATION_PART.captures_at(text, cursor) else {
            break;
        };
        let whole = found.get(0)?;
        let (start, end) = (whole.start(), whole.end());
        let after = text[end..].chars().next();
        if word_char(after) && !after.is_some_and(|c| c.is_ascii_digit()) {
            // Eine kurze Einheit kann der Anfang des nächsten Worts sein, etwa das h in „eine halbe“.
            cursor = start + text[start..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        cursor = end;
        if let Some(previous) = previous {
            let between = text[previous..start].trim();
            if !between.is_empty() && between != "und" && between != "," {
                return None;
            }
        } else {
            if text[..start].trim().ends_with("minus") {
                return None;
            }
            if word_char(text[..start].chars().next_back()) {
                continue;
            }
        }
        let number_text = &found[1];
        let number = match number_text {
            "anderthalb" | "eineinhalb" => 1.5,
            "dreiviertel" => 0.75,
            "viertel" => 0.25,
            t if t.starts_with("halb") => 0.5,
            t if t.starts_with("ein") => 1.0,
            t => match WORDS.iter().find(|(word, _)| *word == t) {
                Some((_, value)) => *value,
                None => t.replace(',', ".").parse::<f64>().ok()?,
            },
        };
        if number < 0.0 {
            return None;
        }
        let unit = &found[2];
        let scale = if unit.starts_with('w') {
            604_800.0
        } else if unit.starts_with('t') {
            86_400.0
        } else if unit.starts_with('h') || unit.starts_with("st") {
            3600.0
        } else if unit.starts_with('m') {
            60.0
        } else {
            1.0
        };
        total += number * scale;
        previous = Some(end);
    }
    if !(1.0..9.2e18).contains(&total) {
        return None;
    }
    Some(total.round() as i64)
}

/// A small set of complete spoken commands that have an unambiguous, local action.
/// Free-form requests continue through the selected model.
pub(super) struct DirectCommand {
    name: &'static str,
    args: Value,
}

impl DirectCommand {
    pub(super) fn ticket(&self) -> Option<(&str, bool)> {
        matches!(self.name, "cinema" | "tickets")
            .then_some((self.args.as_str()?, self.name == "cinema"))
    }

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
        if let Some(hit) = TICKETS.captures(text.trim().trim_end_matches(['.', '?', '!'])) {
            let kind = hit.get(1).map_or("", |v| v.as_str());
            let title = hit[2].trim();
            let known = BLOCKBUSTERS.is_match(title);
            let cinema = kind.eq_ignore_ascii_case("kino") || (kind.is_empty() && known);
            let query = if known && cinema {
                if title.to_lowercase().starts_with("dune") {
                    "Dune Part Three".to_owned()
                } else {
                    "Avengers Doomsday".to_owned()
                }
            } else if cinema || kind.is_empty() {
                title.to_owned()
            } else {
                format!("{kind} {title}")
            };
            return Some(Self {
                name: if cinema { "cinema" } else { "tickets" },
                args: json!(query),
            });
        }
        let (name, args) = match command {
            "status der auftragssuche" | "wie läuft die auftragssuche" => {
                ("earning_research", json!({"action":"status"}))
            }
            "stoppe die auftragssuche" | "auftragssuche stoppen" | "beende die auftragssuche" => {
                ("earning_research", json!({"action":"stop"}))
            }
            "money engine" | "zeig die money engine" | "geschäft" | "mein geschäft" => {
                ("money_engine", json!({"action":"status"}))
            }
            "money engine starten" | "starte die money engine" | "geschäft starten" => {
                ("money_engine", json!({"action":"run"}))
            }
            "wo ist mein geld"
            | "wie komme ich zu meinem geld"
            | "geld status"
            | "geldstatus"
            | "wie komme ich an mein geld"
            | "wann bekomme ich mein geld" => ("money_status", json!({})),
            "wie kann ich mein geld auszahlen" | "zahl mein geld aus" | "zahle mein geld aus" => {
                ("payout_options", json!({}))
            }
            // „Autopilot 2h“, „Starte den Autopilot für 20 Minuten“: Start mit Freigabe, sonst Stand oder Stopp.
            text if text.contains("autopilot")
                && (text.contains("stopp") || text.contains("beende")) =>
            {
                ("autopilot_status", json!({"action":"stop"}))
            }
            text if text.contains("autopilot") && spoken_duration(text).is_some() => (
                "start_autopilot",
                json!({"duration_seconds": spoken_duration(text)}),
            ),
            text if text.contains("autopilot")
                && (text == "autopilot"
                    || text.starts_with("status")
                    || text.starts_with("wie läuft")) =>
            {
                ("autopilot_status", json!({"action":"status"}))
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
        if let Some((title, cinema)) = self.ticket() {
            let kind = if cinema { "Kinotickets" } else { "Tickets" };
            sink(Chunk::Text(format!("{kind} für {title}. Für die Suche in deiner Nähe kannst du den Standort freigeben oder einen Ort wählen.")));
        } else if let Some(result) = turn.messages.last().filter(|msg| msg.role == "tool") {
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

#[test]
fn cinema_voice_requests() {
    for text in [
        "Hol mir ein Kinoticket ran für Avengers Doomsday!",
        "James, besorge mir zwei Tickets für Dune: Part Three",
        "Kinokarte für Dune 3",
    ] {
        assert_eq!(DirectCommand::recognize(text).unwrap().name, "cinema");
    }
    assert!(DirectCommand::recognize("Kauf keine Tickets für Dune 3").is_none());
    assert!(DirectCommand::recognize("Storniere meine Tickets für Wien").is_none());
    assert!(DirectCommand::recognize("Flugtickets für London").is_none());
    assert_eq!(
        DirectCommand::recognize("Kinoticket für Vaiana 2")
            .unwrap()
            .ticket(),
        Some(("Vaiana 2", true))
    );
    assert_eq!(
        DirectCommand::recognize("Finde mir Tickets für Coldplay in meiner Nähe")
            .unwrap()
            .ticket(),
        Some(("Coldplay", false))
    );
    assert_eq!(
        DirectCommand::recognize("Konzertkarten für Muse")
            .unwrap()
            .ticket(),
        Some(("Konzert Muse", false))
    );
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
        for (text, name) in [
            ("Wo ist mein Geld?", "money_status"),
            ("Mein Geschäft", "money_engine"),
            ("Starte die Money Engine!", "money_engine"),
        ] {
            assert_eq!(DirectCommand::recognize(text).unwrap().name, name);
        }
        let started =
            DirectCommand::recognize("Hey James, starte den Autopilot für 2 Stunden!").unwrap();
        assert_eq!(started.name, "start_autopilot");
        assert_eq!(started.args["duration_seconds"], 7200);
        assert_eq!(
            DirectCommand::recognize("Autopilot 20 min").unwrap().args["duration_seconds"],
            1200
        );
        assert_eq!(
            DirectCommand::recognize("Autopilot stoppen").unwrap().args["action"],
            "stop"
        );
        assert_eq!(
            DirectCommand::recognize("Autopilot").unwrap().args["action"],
            "status"
        );
        assert!(DirectCommand::recognize("Was ist ein Autopilot im Flugzeug").is_none());
        for text in [
            "Stoppe die Auftragssuche erst morgen",
            "Stoppe die Auftragssuche nicht",
            "Was bedeutet „Stoppe die Auftragssuche“?",
            "Hol in minus zwei Stunden so viel Geld wie möglich ran",
        ] {
            assert!(DirectCommand::recognize(text).is_none(), "{text}");
        }
    }

    #[test]
    fn spoken_durations_match_the_cpp_core() {
        for (text, seconds) in [
            ("für sechs stunden", 21600),
            ("1,5 tage", 129600),
            ("zwei wochen", 1209600),
            ("eine halbe stunde", 1800),
            ("45 sekunden", 45),
            ("1h30min", 5400),
            ("2 stunden und 15 minuten", 8100),
        ] {
            assert_eq!(spoken_duration(text), Some(seconds), "{text}");
        }
        for text in ["-5 minuten", "minus fünf minuten", "hallo"] {
            assert_eq!(spoken_duration(text), None, "{text}");
        }
    }
}
