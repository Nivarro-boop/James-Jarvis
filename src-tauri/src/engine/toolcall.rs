//! Liest Werkzeugaufrufe aus dem Text, den ein lokales Modell schreibt.
//!
//! Qwen 3.5 schreibt sie als XML:
//! `<tool_call><function=NAME><parameter=P>WERT</parameter></function></tool_call>`.
//! Ältere Modelle (Hermes-Stil) schreiben JSON: `<tool_call>{"name": …, "arguments": {…}}</tool_call>`.
//! Beides wird erkannt. Gedankenblöcke (`<think>…</think>`) fallen weg.

use serde_json::{Map, Value};

pub const OPEN: &str = "<tool_call>";
const CLOSE: &str = "</tool_call>";

/// Ein erkannter Aufruf: Name und Argumente als JSON-Objekt.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedCall {
    pub name: String,
    pub arguments: Value,
}

/// Entfernt Gedankenblöcke. Ein offener Block ohne Ende verschwindet bis zum Schluss.
pub fn strip_thinking(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        match rest.find("<think>") {
            Some(start) => {
                out.push_str(&rest[..start]);
                match rest[start..].find("</think>") {
                    Some(end) => rest = &rest[start + end + "</think>".len()..],
                    None => break,
                }
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    // Ein schließendes Tag ohne Anfang: Alles davor war Denken.
    match out.rfind("</think>") {
        Some(end) => out[end + "</think>".len()..].to_string(),
        None => out,
    }
}

/// Teilt die Antwort in sichtbaren Text und Werkzeugaufrufe. `schemas` liefert je Werkzeug
/// sein JSON-Schema, damit Zahlen in Textfeldern Text bleiben.
pub fn split(text: &str, schema_of: &dyn Fn(&str) -> Option<Value>) -> (String, Vec<ParsedCall>) {
    let text = strip_thinking(text);
    let Some(first) = text.find(OPEN) else {
        return (text.trim().to_string(), Vec::new());
    };
    let visible = text[..first].trim().to_string();
    let mut calls = Vec::new();
    let mut rest = &text[first..];
    while let Some(start) = rest.find(OPEN) {
        let body_start = start + OPEN.len();
        let (body, next) = match rest[body_start..].find(CLOSE) {
            Some(end) => (
                &rest[body_start..body_start + end],
                &rest[body_start + end + CLOSE.len()..],
            ),
            None => (&rest[body_start..], ""),
        };
        calls.extend(parse_body(body, schema_of));
        rest = next;
    }
    (visible, calls)
}

fn parse_body(body: &str, schema_of: &dyn Fn(&str) -> Option<Value>) -> Vec<ParsedCall> {
    let body = body.trim();
    if body.starts_with('{') {
        return serde_json::from_str::<Value>(body)
            .ok()
            .and_then(|value| {
                let name = value.get("name")?.as_str()?.trim().to_string();
                let arguments = match value.get("arguments") {
                    Some(Value::String(raw)) => {
                        serde_json::from_str(raw).unwrap_or_else(|_| Value::Object(Map::new()))
                    }
                    Some(Value::Object(map)) => Value::Object(map.clone()),
                    _ => Value::Object(Map::new()),
                };
                (!name.is_empty()).then_some(ParsedCall { name, arguments })
            })
            .into_iter()
            .collect();
    }
    let mut calls = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find("<function=") {
        let after = &rest[start + "<function=".len()..];
        let Some(name_end) = after.find('>') else {
            break;
        };
        let name = after[..name_end].trim().to_string();
        let inner_start = name_end + 1;
        let (inner, next) = match after[inner_start..].find("</function>") {
            Some(end) => (
                &after[inner_start..inner_start + end],
                &after[inner_start + end + "</function>".len()..],
            ),
            None => (&after[inner_start..], ""),
        };
        let schema = schema_of(&name);
        let mut arguments = Map::new();
        let mut params = inner;
        while let Some(p) = params.find("<parameter=") {
            let after = &params[p + "<parameter=".len()..];
            let Some(key_end) = after.find('>') else {
                break;
            };
            let key = after[..key_end].trim().to_string();
            let value_start = key_end + 1;
            let (raw, next) = match after[value_start..].find("</parameter>") {
                Some(end) => (
                    &after[value_start..value_start + end],
                    &after[value_start + end + "</parameter>".len()..],
                ),
                None => (&after[value_start..], ""),
            };
            let raw = raw.strip_prefix('\n').unwrap_or(raw);
            let raw = raw.strip_suffix('\n').unwrap_or(raw);
            let wanted = schema
                .as_ref()
                .and_then(|s| s.pointer(&format!("/properties/{key}/type")))
                .and_then(Value::as_str)
                .map(str::to_string);
            arguments.insert(key, typed_value(raw, wanted.as_deref()));
            params = next;
        }
        if !name.is_empty() {
            calls.push(ParsedCall {
                name,
                arguments: Value::Object(arguments),
            });
        }
        rest = next;
    }
    calls
}

/// Wert eines Parameters: Text bleibt Text, sonst wird JSON gelesen, wenn es passt.
fn typed_value(raw: &str, wanted: Option<&str>) -> Value {
    if wanted == Some("string") {
        return Value::String(raw.to_string());
    }
    let trimmed = raw.trim();
    match serde_json::from_str::<Value>(trimmed) {
        Ok(value) if wanted.is_some() || !value.is_string() => value,
        _ => Value::String(raw.to_string()),
    }
}

/// Wie viel vom bisher erzeugten Text schon sichtbar sein darf: alles vor einem
/// (möglicherweise erst begonnenen) `<tool_call>` oder `<think>`.
pub fn visible_prefix_len(text: &str) -> usize {
    for tag in [OPEN, "<think>"] {
        if let Some(pos) = text.find(tag) {
            return visible_prefix_len(&text[..pos]).min(pos);
        }
    }
    // Ein angefangenes Tag am Ende zurückhalten, bis klar ist, was es wird.
    if let Some(lt) = text.rfind('<') {
        let tail = &text[lt..];
        if OPEN.starts_with(tail) || "<think>".starts_with(tail) {
            return lt;
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn no_schema(_: &str) -> Option<Value> {
        None
    }

    #[test]
    fn reads_qwen_xml_calls_with_typed_parameters() {
        let text = "Ich schaue nach.\n<tool_call>\n<function=get_weather>\n<parameter=city>\nWien\n</parameter>\n<parameter=days>\n3\n</parameter>\n</function>\n</tool_call>\n<tool_call>\n<function=add_note>\n<parameter=text>\n2026\n</parameter>\n</function>\n</tool_call>";
        let schema = |name: &str| {
            (name == "add_note").then(|| json!({"properties": {"text": {"type": "string"}}}))
        };
        let (visible, calls) = split(text, &schema);
        assert_eq!(visible, "Ich schaue nach.");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].name, "get_weather");
        assert_eq!(calls[0].arguments, json!({"city": "Wien", "days": 3}));
        assert_eq!(calls[1].arguments, json!({"text": "2026"}));
    }

    #[test]
    fn reads_hermes_json_calls_and_drops_thinking() {
        let text = "<think>\nkurz überlegen\n</think>\n\n<tool_call>\n{\"name\": \"web_search\", \"arguments\": {\"q\": \"Wetter\"}}\n</tool_call>";
        let (visible, calls) = split(text, &no_schema);
        assert_eq!(visible, "");
        assert_eq!(calls[0].name, "web_search");
        assert_eq!(calls[0].arguments, json!({"q": "Wetter"}));
        let (visible, calls) = split("Hallo! <think>x</think>Servus.", &no_schema);
        assert_eq!(visible, "Hallo! Servus.");
        assert!(calls.is_empty());
        assert_eq!(strip_thinking("alt</think>neu"), "neu");
    }

    #[test]
    fn streaming_holds_back_tags() {
        assert_eq!(visible_prefix_len("Hallo"), 5);
        assert_eq!(visible_prefix_len("Hallo <tool"), 6);
        assert_eq!(visible_prefix_len("Hallo <tool_call>\n<function=x>"), 6);
        assert_eq!(visible_prefix_len("a < b"), 5);
        assert_eq!(visible_prefix_len("Hallo <thi"), 6);
    }
}
