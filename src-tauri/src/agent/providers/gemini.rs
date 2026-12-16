use super::{Chunk, Msg, Provider, Sink, ToolCall, ToolSpec, Turn};
use crate::network::ResponseExt;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;

pub struct GeminiProvider {
    pub client: reqwest::Client,
    pub key: String,
    pub model: String,
}

pub(crate) fn contents(history: &[Msg]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut calls: HashMap<String, (String, bool)> = HashMap::new();
    // Bilder stehen hinter allen Werkzeugantworten derselben Nachricht.
    let mut pending: Vec<Value> = Vec::new();
    let flush = |out: &mut Vec<Value>, pending: &mut Vec<Value>| {
        if let Some(parts) = out.last_mut().and_then(|last| last["parts"].as_array_mut()) {
            parts.append(pending);
        }
        pending.clear();
    };
    for m in history {
        if m.role != "tool" {
            flush(&mut out, &mut pending);
        }
        match m.role.as_str() {
            "user" => out.push(json!({"role":"user","parts":[{"text":m.content}]})),
            "assistant" => {
                if let Some(cs) = &m.tool_calls {
                    for c in cs {
                        let has_id = m
                            .provider_data
                            .as_ref()
                            .and_then(Value::as_array)
                            .map(|parts| {
                                parts.iter().any(|p| {
                                    p.pointer("/functionCall/id").and_then(Value::as_str)
                                        == Some(c.id.as_str())
                                })
                            })
                            .unwrap_or(false);
                        calls.insert(c.id.clone(), (c.name.clone(), has_id));
                    }
                }
                let parts = m
                    .provider_data
                    .as_ref()
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_else(|| {
                        let mut p = Vec::new();
                        if !m.content.is_empty() {
                            p.push(json!({"text":m.content}));
                        }
                        if let Some(cs) = &m.tool_calls {
                            for c in cs {
                                p.push(json!({"functionCall":{"name":c.name,"args":c.arguments}}));
                            }
                        }
                        p
                    });
                if !parts.is_empty() {
                    out.push(json!({"role":"model","parts":parts}));
                }
            }
            "tool" => {
                let id = m.tool_call_id.as_deref().unwrap_or("");
                let name = calls.get(id).map(|c| c.0.as_str()).unwrap_or("unknown");
                let mut part =
                    json!({"functionResponse":{"name":name,"response":{"result":m.content}}});
                if calls.get(id).map(|c| c.1).unwrap_or(false) {
                    part["functionResponse"]["id"] = json!(id);
                }
                if let Some(last) = out.last_mut().filter(|v| {
                    v["role"] == "user"
                        && v["parts"]
                            .get(0)
                            .and_then(|p| p.get("functionResponse"))
                            .is_some()
                }) {
                    last["parts"].as_array_mut().unwrap().push(part);
                } else {
                    out.push(json!({"role":"user","parts":[part]}));
                }
                if let Some(image) = &m.image {
                    pending.push(json!({"inlineData":{"mimeType":"image/jpeg","data":image}}));
                }
            }
            _ => (),
        }
    }
    flush(&mut out, &mut pending);
    out
}

/// Gemini rejects an object schema without properties, so a tool without
/// parameters is declared without a schema.
fn declaration(tool: &ToolSpec) -> Value {
    let mut declaration = json!({"name":tool.name,"description":tool.description});
    if tool.parameters["properties"]
        .as_object()
        .is_some_and(|properties| !properties.is_empty())
    {
        declaration["parameters"] = tool.parameters.clone();
    }
    declaration
}

#[async_trait]
impl Provider for GeminiProvider {
    fn id(&self) -> &'static str {
        "gemini"
    }
    async fn run(&self, turn: Turn<'_>, sink: &mut Sink<'_>) -> anyhow::Result<()> {
        let declarations: Vec<Value> = turn.tools.iter().map(declaration).collect();
        let endpoint = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            urlencoding::encode(&self.model)
        );
        let mut request = json!({"systemInstruction":{"parts":[{"text":turn.system}]},"contents":contents(turn.messages)});
        if !declarations.is_empty() {
            request["tools"] = json!([{"functionDeclarations":declarations}]);
        }
        let response = self
            .client
            .post(endpoint)
            .header("x-goog-api-key", &self.key)
            .json(&request)
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.bounded_json().await?;
        if !status.is_success() {
            anyhow::bail!(
                "Gemini ({status}): {}",
                body.pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("API-Fehler")
            );
        }
        if body
            .pointer("/candidates/0/finishReason")
            .and_then(Value::as_str)
            == Some("MAX_TOKENS")
        {
            anyhow::bail!("Gemini-Antwort wurde wegen der Ausgabelänge abgeschnitten. Es wurden keine unvollständigen Werkzeugaufrufe ausgeführt.");
        }
        let parts = body
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                let reason = body
                    .pointer("/candidates/0/finishReason")
                    .or_else(|| body.pointer("/promptFeedback/blockReason"))
                    .and_then(Value::as_str)
                    .unwrap_or("ohne Angabe eines Grundes");
                anyhow::anyhow!("Gemini lieferte keine Antwort ({reason}).")
            })?;
        sink(Chunk::ProviderData(json!(parts)));
        for p in parts {
            if p["thought"].as_bool() != Some(true) {
                if let Some(text) = p["text"].as_str() {
                    sink(Chunk::Text(text.into()));
                }
            }
            if let Some(call) = p.get("functionCall") {
                let name = call["name"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("Tool-Aufruf ohne Namen"))?;
                let id = call["id"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                sink(Chunk::ToolCall(ToolCall {
                    id,
                    name: name.into(),
                    arguments: call.get("args").cloned().unwrap_or(json!({})),
                }));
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
    fn preserves_signed_parts_and_function_results() {
        let mut assistant = Msg::assistant("");
        assistant.tool_calls = Some(vec![ToolCall {
            id: "a".into(),
            name: "clock".into(),
            arguments: json!({}),
        }]);
        assistant.provider_data =
            Some(json!([{"functionCall":{"name":"clock","args":{}},"thoughtSignature":"abc"}]));
        let result = contents(&[Msg::user("test"), assistant, Msg::tool_result("a", "now")]);
        assert_eq!(result[1]["parts"][0]["thoughtSignature"], "abc");
        assert_eq!(result[2]["parts"][0]["functionResponse"]["name"], "clock");
    }

    #[test]
    fn tools_without_parameters_are_declared_without_schema() {
        let empty = ToolSpec {
            name: "clock".into(),
            description: "Uhr".into(),
            parameters: json!({"type":"object","properties":{}}),
        };
        assert!(declaration(&empty).get("parameters").is_none());
        let filled = ToolSpec {
            name: "calc".into(),
            description: "Rechnen".into(),
            parameters: json!({"type":"object","properties":{"expr":{"type":"string"}}}),
        };
        assert_eq!(declaration(&filled)["parameters"], filled.parameters);
    }
}
