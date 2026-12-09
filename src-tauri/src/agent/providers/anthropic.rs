use super::{Chunk, Msg, Provider, Sink, ToolCall, Turn};
use crate::network::ResponseExt;
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct AnthropicProvider {
    pub client: reqwest::Client,
    pub key: String,
    pub model: String,
}

pub(crate) fn messages(history: &[Msg]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for msg in history {
        if msg.role == "tool" {
            let mut block = json!({"type":"tool_result", "tool_use_id":msg.tool_call_id, "content":msg.content});
            if let Some(image) = &msg.image {
                block["content"] = json!([
                    {"type":"text","text":msg.content},
                    {"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":image}}
                ]);
            }
            if let Some(last) = out
                .last_mut()
                .filter(|m| m["role"] == "user" && m["content"].is_array())
            {
                last["content"].as_array_mut().unwrap().push(block);
            } else {
                out.push(json!({"role":"user", "content":[block]}));
            }
        } else if msg.role == "assistant" {
            let mut blocks = Vec::new();
            if !msg.content.is_empty() {
                blocks.push(json!({"type":"text", "text":msg.content}));
            }
            if let Some(calls) = &msg.tool_calls {
                for c in calls {
                    blocks.push(
                        json!({"type":"tool_use", "id":c.id, "name":c.name, "input":c.arguments}),
                    );
                }
            }
            if !blocks.is_empty() {
                out.push(json!({"role":"assistant", "content":blocks}));
            }
        } else if msg.role == "user" {
            out.push(json!({"role":"user", "content":msg.content}));
        }
    }
    out
}

#[async_trait]
impl Provider for AnthropicProvider {
    fn id(&self) -> &'static str {
        "anthropic"
    }
    async fn run(&self, turn: Turn<'_>, sink: &mut Sink<'_>) -> anyhow::Result<()> {
        let tools: Vec<Value> = turn
            .tools
            .iter()
            .map(|t| json!({"name":t.name,"description":t.description,"input_schema":t.parameters}))
            .collect();
        let response = self.client.post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", &self.key).header("anthropic-version", "2023-06-01")
            .json(&json!({"model":self.model,"max_tokens":4096,"system":turn.system,"messages":messages(turn.messages),"tools":tools})).send().await?;
        let status = response.status();
        let body: Value = response.bounded_json().await?;
        if !status.is_success() {
            anyhow::bail!(
                "Anthropic ({status}): {}",
                body.pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("API-Fehler")
            );
        }
        if body["stop_reason"].as_str() == Some("max_tokens") {
            anyhow::bail!("Anthropic-Antwort wurde wegen der Ausgabelänge abgeschnitten. Es wurden keine unvollständigen Werkzeugaufrufe ausgeführt.");
        }
        let blocks = body["content"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Anthropic lieferte keine Antwort"))?;
        for block in blocks {
            match block["type"].as_str().unwrap_or("") {
                "text" => {
                    if let Some(t) = block["text"].as_str() {
                        sink(Chunk::Text(t.into()));
                    }
                }
                "tool_use" => {
                    let id = block["id"]
                        .as_str()
                        .ok_or_else(|| anyhow::anyhow!("Tool-Aufruf ohne ID"))?;
                    let name = block["name"]
                        .as_str()
                        .ok_or_else(|| anyhow::anyhow!("Tool-Aufruf ohne Namen"))?;
                    sink(Chunk::ToolCall(ToolCall {
                        id: id.into(),
                        name: name.into(),
                        arguments: block["input"].clone(),
                    }));
                }
                _ => (),
            }
        }
        sink(Chunk::Done);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combines_parallel_tool_results() {
        let mut assistant = Msg::assistant("");
        assistant.tool_calls = Some(vec![
            ToolCall {
                id: "a".into(),
                name: "clock".into(),
                arguments: json!({}),
            },
            ToolCall {
                id: "b".into(),
                name: "clock".into(),
                arguments: json!({}),
            },
        ]);
        let history = vec![
            Msg::user("test"),
            assistant,
            Msg::tool_result("a", "one"),
            Msg::tool_result("b", "two"),
        ];
        let result = messages(&history);
        assert_eq!(result.len(), 3);
        assert_eq!(result[2]["content"].as_array().unwrap().len(), 2);
    }
}
