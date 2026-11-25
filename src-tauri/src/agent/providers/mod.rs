//! Ein Provider ist ein "Gehirn" (ChatGPT-Abo, Anthropic, OpenAI, Gemini, Mock).
//! Alle liefern denselben Strom aus Text-Stücken und Tool-Aufrufen.

pub mod anthropic;
pub mod chatgpt;
pub mod gemini;
pub mod mock;
pub mod openai;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Eine Nachricht im Gesprächsverlauf.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Msg {
    /// user | assistant | system | tool
    pub role: String,
    pub content: String,
    /// Bei role=tool: auf welchen Aufruf dies antwortet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// Bei role=assistant mit Tool-Aufrufen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    /// Provider-specific response parts, including Gemini thought signatures.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_data: Option<Value>,
    /// Bild zu einem Werkzeugergebnis (JPEG, Base64), etwa ein Bildschirmfoto. Nur in der laufenden
    /// Antwortrunde; `compact_tool_results` entfernt es vor der nächsten Nutzerfrage.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub image: Option<String>,
}

impl Msg {
    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: text.into(),
            tool_call_id: None,
            tool_calls: None,
            provider_data: None,
            image: None,
        }
    }
    pub fn assistant(text: impl Into<String>) -> Self {
        Self {
            role: "assistant".into(),
            content: text.into(),
            tool_call_id: None,
            tool_calls: None,
            provider_data: None,
            image: None,
        }
    }
    pub fn system(text: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: text.into(),
            tool_call_id: None,
            tool_calls: None,
            provider_data: None,
            image: None,
        }
    }
    pub fn tool_result(call_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            role: "tool".into(),
            content: text.into(),
            tool_call_id: Some(call_id.into()),
            tool_calls: None,
            provider_data: None,
            image: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Parses the argument string of a function call. Models sometimes send an empty
/// string for a tool without parameters. Malformed JSON is kept as a string so
/// that argument validation rejects this one call and reports it to the model
/// instead of aborting the whole turn.
pub fn parse_arguments(raw: &str) -> Value {
    if raw.trim().is_empty() {
        return serde_json::json!({});
    }
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()))
}

/// Schema eines Tools, wie es dem Modell angeboten wird.
#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// Ein Stück der Modell-Antwort.
#[derive(Clone, Debug, PartialEq)]
pub enum Chunk {
    Text(String),
    ToolCall(ToolCall),
    ProviderData(Value),
    /// Abo-/Nutzungslimit erreicht (nur ChatGPT-Abo): Code + Hinweis.
    LimitReached {
        code: String,
        message: String,
    },
    Done,
}

impl PartialEq for ToolCall {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.name == other.name && self.arguments == other.arguments
    }
}

/// Was der Aufrufer dem Provider pro Runde gibt.
pub struct Turn<'a> {
    pub system: &'a str,
    pub messages: &'a [Msg],
    pub tools: &'a [ToolSpec],
}

/// Rückruf für jedes Stück (ermöglicht Streaming ins UI).
pub type Sink<'a> = dyn FnMut(Chunk) + Send + 'a;

#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> &'static str;
    /// Ruft das Modell und meldet jedes Stück über `sink`.
    async fn run(&self, turn: Turn<'_>, sink: &mut Sink<'_>) -> anyhow::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_tolerate_empty_strings_and_keep_malformed_json_visible() {
        assert_eq!(parse_arguments(""), serde_json::json!({}));
        assert_eq!(parse_arguments("  "), serde_json::json!({}));
        assert_eq!(
            parse_arguments(r#"{"city":"Wien"}"#),
            serde_json::json!({"city":"Wien"})
        );
        assert_eq!(parse_arguments("{bad"), Value::String("{bad".into()));
    }
}
