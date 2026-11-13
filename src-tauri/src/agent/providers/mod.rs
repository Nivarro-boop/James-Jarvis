//! Ein Provider ist ein "Gehirn" (ChatGPT-Abo, Anthropic, OpenAI, Gemini, Mock).
//! Alle liefern denselben Strom aus Text-Stücken und Tool-Aufrufen.

pub mod mock;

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
}

impl Msg {
    pub fn user(text: impl Into<String>) -> Self {
        Self { role: "user".into(), content: text.into(), tool_call_id: None, tool_calls: None }
    }
    pub fn assistant(text: impl Into<String>) -> Self {
        Self { role: "assistant".into(), content: text.into(), tool_call_id: None, tool_calls: None }
    }
    pub fn system(text: impl Into<String>) -> Self {
        Self { role: "system".into(), content: text.into(), tool_call_id: None, tool_calls: None }
    }
    pub fn tool_result(call_id: impl Into<String>, text: impl Into<String>) -> Self {
        Self { role: "tool".into(), content: text.into(), tool_call_id: Some(call_id.into()), tool_calls: None }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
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
    /// Abo-/Nutzungslimit erreicht (nur ChatGPT-Abo): Code + Hinweis.
    LimitReached { code: String, message: String },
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
