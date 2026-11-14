use super::{Chunk, Provider, Sink, ToolCall, Turn};
use crate::network::ResponseExt;
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct OpenAiProvider {
    pub client: reqwest::Client,
    pub key: String,
    pub model: String,
}

#[async_trait]
impl Provider for OpenAiProvider {
    fn id(&self) -> &'static str {
        "openai"
    }
    async fn run(&self, turn: Turn<'_>, sink: &mut Sink<'_>) -> anyhow::Result<()> {
        let mut messages = vec![json!({"role":"system", "content":turn.system})];
        for m in turn.messages {
            let mut message = json!({"role":m.role, "content":m.content});
            if let Some(id) = &m.tool_call_id {
                message["tool_call_id"] = json!(id);
            }
            if let Some(calls) = &m.tool_calls {
                message["tool_calls"] = Value::Array(calls.iter().map(|c| json!({"id":c.id,"type":"function","function":{"name":c.name,"arguments":c.arguments.to_string()}})).collect());
            }
            messages.push(message);
        }
        let tools: Vec<Value> = turn.tools.iter().map(|t| json!({"type":"function","function":{"name":t.name,"description":t.description,"parameters":t.parameters}})).collect();
        let mut request = json!({"model":self.model,"messages":messages});
        // The API rejects an empty tool list.
        if !tools.is_empty() {
            request["tools"] = Value::Array(tools);
        }
        let response = self
            .client
            .post("https://api.openai.com/v1/chat/completions")
            .bearer_auth(&self.key)
            .json(&request)
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.bounded_json().await?;
        if !status.is_success() {
            let message = body
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("Unbekannter API-Fehler");
            anyhow::bail!("OpenAI ({status}): {message}");
        }
        if body
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            == Some("length")
        {
            anyhow::bail!("OpenAI-Antwort wurde wegen der Ausgabelänge abgeschnitten. Es wurden keine unvollständigen Werkzeugaufrufe ausgeführt.");
        }
        let message = body
            .pointer("/choices/0/message")
            .ok_or_else(|| anyhow::anyhow!("OpenAI lieferte keine Antwort"))?;
        if let Some(refusal) = message.get("refusal").and_then(Value::as_str) {
            sink(Chunk::Text(refusal.to_owned()));
        }
        if let Some(text) = message.get("content").and_then(Value::as_str) {
            if !text.is_empty() {
                sink(Chunk::Text(text.to_owned()));
            }
        }
        if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
            for call in calls {
                let id = call
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow::anyhow!("Tool-Aufruf ohne ID"))?;
                let function = call
                    .get("function")
                    .ok_or_else(|| anyhow::anyhow!("Tool-Aufruf ohne Funktion"))?;
                let name = function
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow::anyhow!("Tool-Aufruf ohne Namen"))?;
                let args = function
                    .get("arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                sink(Chunk::ToolCall(ToolCall {
                    id: id.into(),
                    name: name.into(),
                    arguments: super::parse_arguments(args),
                }));
            }
        }
        sink(Chunk::Done);
        Ok(())
    }
}
