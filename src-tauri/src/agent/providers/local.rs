//! Anbieter „Auf diesem PC“: die eingebaute KI-Engine (llama.cpp in James, ohne Ollama).

use super::{Chunk, Provider, Sink, ToolCall, Turn};
use crate::engine::{self, toolcall, Event, Job};
use crate::usage::LocalUsage;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

pub struct LocalProvider {
    /// Dateiname des GGUF-Modells im Modellordner.
    pub file: String,
}

/// Bricht die Antwort ab, wenn der Aufrufer nicht mehr wartet (Stopp oder neues Gespräch).
struct StopOnDrop(Arc<AtomicBool>);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Nachrichten für die Chatvorlage: Werkzeugargumente als Objekt, nicht als Text.
fn template_messages(turn: &Turn<'_>) -> Value {
    let mut messages = super::openai::chat_messages(turn, false);
    for message in &mut messages {
        if let Some(calls) = message.get_mut("tool_calls").and_then(Value::as_array_mut) {
            for call in calls {
                if let Some(arguments) = call.pointer_mut("/function/arguments") {
                    if let Some(raw) = arguments.as_str() {
                        *arguments = serde_json::from_str(raw).unwrap_or_else(|_| json!({}));
                    }
                }
            }
        }
    }
    Value::Array(messages)
}

fn tool_list(tools: &[super::ToolSpec]) -> Value {
    Value::Array(
        tools
            .iter()
            .map(|t| json!({"type":"function","function":{"name":t.name,"description":t.description,"parameters":t.parameters}}))
            .collect(),
    )
}

/// Liest beim Tippen schon den Werkzeug-Teil des Prompts, damit die Frage gleich losgeht.
/// Liegt er schon auf der Festplatte, lädt die Engine ihn nur. Fehler sind egal.
pub fn warm(file: &str, tools: &[super::ToolSpec]) {
    let Some(path) = engine::model_path(file).filter(|p| p.is_file()) else {
        return;
    };
    let Ok(template) = engine::template_for(&path) else {
        return;
    };
    let tools = tool_list(tools);
    let messages = json!([
        {"role": "system", "content": "\u{1}"},
        {"role": "user", "content": "\u{2}"}
    ]);
    let Ok(rendered) = engine::template::render(&template, &messages, &tools) else {
        return;
    };
    let Some(end) = rendered.find('\u{1}').filter(|end| *end > 0) else {
        return;
    };
    let prompt = rendered[..end].to_string();
    let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let _ = engine::submit(Job {
        path,
        mode: crate::local_llm::memory_mode(),
        stable: vec![prompt.len()],
        prompt,
        prefill_only: true,
        stop: Arc::new(AtomicBool::new(false)),
        events,
    });
}

#[async_trait]
impl Provider for LocalProvider {
    fn id(&self) -> &'static str {
        "local"
    }

    async fn run(&self, turn: Turn<'_>, sink: &mut Sink<'_>) -> anyhow::Result<()> {
        let path = engine::model_path(&self.file).ok_or_else(|| {
            anyhow::anyhow!("Kein Modell gewählt. Öffne „Modelle“ und lade Qwen 3.5 2B.")
        })?;
        if !path.is_file() {
            anyhow::bail!(
                "Das Modell „{}“ ist noch nicht auf diesem PC. Öffne „Modelle“ und lade es (einmalig).",
                self.file
            );
        }
        let template = engine::template_for(&path).map_err(anyhow::Error::msg)?;
        let tools = tool_list(turn.tools);
        let prompt = engine::template::render(&template, &template_messages(&turn), &tools)
            .map_err(anyhow::Error::msg)?;
        let stable = engine::template::stable_prefixes(&template, turn.system, &tools, &prompt);
        let stop = Arc::new(AtomicBool::new(false));
        let _guard = StopOnDrop(stop.clone());
        let (events, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        engine::submit(Job {
            path,
            mode: crate::local_llm::memory_mode(),
            prompt,
            stable,
            prefill_only: false,
            stop,
            events,
        })
        .map_err(anyhow::Error::msg)?;

        let started = Instant::now();
        let mut prompt_tokens = 0usize;
        let mut produced = 0usize;
        let mut text = String::new();
        let mut shown = 0usize;
        loop {
            match receiver.recv().await {
                Some(Event::Started { prompt_tokens: n }) => prompt_tokens = n,
                Some(Event::Text(piece)) => {
                    produced += 1;
                    text.push_str(&piece);
                    // Sichtbar ist nur, was sicher kein Werkzeugaufruf und kein Denken ist.
                    let visible = toolcall::visible_prefix_len(&text);
                    if visible > shown && !text[..visible].contains("</think>") {
                        sink(Chunk::Text(text[shown..visible].to_string()));
                        shown = visible;
                    }
                }
                Some(Event::Done) => break,
                Some(Event::Error(e)) => anyhow::bail!(e),
                None => anyhow::bail!("Die eingebaute KI-Engine hat die Antwort abgebrochen."),
            }
        }
        let schema_of = |name: &str| {
            turn.tools
                .iter()
                .find(|t| t.name == name)
                .map(|t| t.parameters.clone())
        };
        let (visible, calls) = toolcall::split(&text, &schema_of);
        // Was noch nicht gezeigt wurde (etwa nach einem Gedankenblock), jetzt nachreichen.
        let streamed = text[..shown].trim();
        match visible.strip_prefix(streamed) {
            Some(rest) if !rest.is_empty() => sink(Chunk::Text(rest.to_string())),
            None if shown == 0 && !visible.is_empty() => sink(Chunk::Text(visible)),
            _ => {}
        }
        for (index, call) in calls.into_iter().enumerate() {
            sink(Chunk::ToolCall(ToolCall {
                id: format!("call_{}_{index}", started.elapsed().as_micros()),
                name: call.name,
                arguments: call.arguments,
            }));
        }
        crate::usage::record(&LocalUsage {
            prompt_tokens: prompt_tokens as i64,
            completion_tokens: produced as i64,
            ms: started.elapsed().as_millis() as i64,
            estimated: false,
            gpu_mj: None,
        });
        sink(Chunk::Done);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::providers::Msg;

    #[test]
    fn tool_call_arguments_become_objects_for_the_template() {
        let mut call = Msg::assistant("");
        call.tool_calls = Some(vec![ToolCall {
            id: "1".into(),
            name: "get_weather".into(),
            arguments: json!({"city": "Wien"}),
        }]);
        let messages = [Msg::user("Wetter?"), call, Msg::tool_result("1", "Sonnig")];
        let turn = Turn {
            system: "Du bist James.",
            messages: &messages,
            tools: &[],
        };
        let rendered = template_messages(&turn);
        assert_eq!(rendered[0]["role"], "system");
        assert_eq!(
            rendered[2]["tool_calls"][0]["function"]["arguments"],
            json!({"city": "Wien"})
        );
        assert_eq!(rendered[3]["role"], "tool");
    }
}
