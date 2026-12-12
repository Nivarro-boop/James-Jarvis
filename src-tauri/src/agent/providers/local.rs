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
    let tools = tool_list(&crate::tools::offered_tools(tools));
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
        // Nur die Kernwerkzeuge in den Prompt; den Rest findet das Modell mit find_tools.
        let offered = crate::tools::offered_tools(turn.tools);
        let tools = tool_list(&offered);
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
        // Auch gefundene Werkzeuge haben ein Schema, obwohl sie nicht im Prompt standen.
        let schema_of = |name: &str| {
            turn.tools
                .iter()
                .chain(&offered)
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

    /// Dateiname für die echten Tests: `JAMES_TEST_GGUF` oder das Standardmodell.
    fn real_model_file() -> String {
        std::env::var_os("JAMES_TEST_GGUF")
            .and_then(|path| {
                std::path::Path::new(&path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| engine::STANDARD_FILE.into())
    }

    /// Eine Runde mit dem echten Modell über denselben Weg wie in James.
    fn run_real(
        system: &str,
        messages: &[Msg],
        specs: &[super::super::ToolSpec],
    ) -> (String, Vec<ToolCall>) {
        let provider = LocalProvider {
            file: real_model_file(),
        };
        let mut text = String::new();
        let mut calls = Vec::new();
        let started = Instant::now();
        crate::runtime::block_on(async {
            let mut sink = |chunk: Chunk| match chunk {
                Chunk::Text(piece) => text.push_str(&piece),
                Chunk::ToolCall(call) => calls.push(call),
                _ => {}
            };
            provider
                .run(
                    Turn {
                        system,
                        messages,
                        tools: specs,
                    },
                    &mut sink,
                )
                .await
                .unwrap();
        });
        eprintln!(
            "Nach {:?}: {text:?} {:?}",
            started.elapsed(),
            calls
                .iter()
                .map(|c| format!("{} {}", c.name, c.arguments))
                .collect::<Vec<_>>()
        );
        (text, calls)
    }

    /// Fragt weiter, bis das Modell ein Werkzeug außer find_tools mit gültigen Argumenten aufruft.
    /// find_tools und ungültige Argumente beantwortet der Test wie der Agent.
    fn call_after_search(
        system: &str,
        question: &str,
        specs: &[super::super::ToolSpec],
    ) -> ToolCall {
        let registry = crate::tools::Registry::standard();
        let permissions = crate::security::ToolPermissions::default();
        let mut messages = vec![Msg::user(question)];
        for _ in 0..4 {
            let (_, calls) = run_real(system, &messages, specs);
            let mut call = calls
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("Kein Werkzeug für „{question}“"));
            let answer = if call.name == crate::tools::FIND_TOOLS {
                crate::tools::find_tools(specs, &call.arguments)
            } else {
                let tool = registry
                    .get(&call.name)
                    .unwrap_or_else(|| panic!("Unbekanntes Werkzeug: {call:?}"));
                tool.repair(&mut call.arguments, question);
                crate::security::drop_unknown_fields(&mut call.arguments, &tool.parameters());
                let checked =
                    crate::security::validate_arguments(&call.arguments, &tool.parameters());
                // Wie ein Fehler beim Ausführen: Die Verbindung ohne Befehl lehnt das Werkzeug selbst ab.
                let built = (call.name == "add_connector")
                    .then(|| crate::tools::own::connector_from(&call.arguments, &[]).err())
                    .flatten();
                match (checked, built) {
                    (Ok(()), None) => return call,
                    (Ok(()), Some(error)) => format!("Fehler: {error}"),
                    (Err(error), _) => {
                        crate::agent::retry_hint(&error.to_string(), &call, &*tool, &permissions)
                    }
                }
            };
            let mut assistant = Msg::assistant("");
            assistant.tool_calls = Some(vec![call.clone()]);
            messages.push(assistant);
            messages.push(Msg::tool_result(&call.id, answer));
        }
        panic!("Nach vier Versuchen kein gültiger Aufruf für „{question}“");
    }

    #[test]
    #[ignore = "lädt das echte Modell; JAMES_TEST_GGUF oder das Standardmodell"]
    fn real_model_finds_tools_outside_the_core_in_extra_mode() {
        let path = engine::model_path(&real_model_file()).unwrap();
        assert!(path.is_file(), "Modell fehlt: {}", path.display());
        // Wenigster Arbeitsspeicher: Der Prompt mit allen Werkzeugen passte hier nicht hinein.
        crate::local_llm::set_memory_mode("extra");
        let settings = crate::config::Settings::default();
        let system = crate::agent_system_prompt(&settings);
        let specs = crate::tools::Registry::standard().specs_for(&settings.tool_permissions);

        // Kernwerkzeug: direkt.
        let call = call_after_search(&system, "Sprich bitte ein bisschen langsamer.", &specs);
        assert_eq!(call.name, "change_setting", "{call:?}");
        assert_eq!(call.arguments["name"], "speech_rate", "{call:?}");
        let mut slower = settings.clone();
        crate::tools::own::apply_setting(&mut slower, "speech_rate", &call.arguments["value"])
            .unwrap();
        assert!(slower.speech_rate < settings.speech_rate, "{call:?}");

        // Nicht im Prompt: erst suchen, dann aufrufen.
        let call = call_after_search(&system, "Stell die Lautstärke auf 30 Prozent.", &specs);
        assert_eq!(call.name, "set_volume", "{call:?}");

        let call = call_after_search(
            &system,
            "Erstelle mir eine Lernkarte: Vorderseite Hund, Rückseite dog.",
            &specs,
        );
        assert_eq!(call.name, "flashcards_add", "{call:?}");
        assert_eq!(
            call.arguments["cards"],
            serde_json::json!([{"front": "Hund", "back": "dog"}]),
            "{call:?}"
        );

        let call = call_after_search(
            &system,
            "Richte die MCP-Verbindung „Dateien“ ein: npx -y @modelcontextprotocol/server-filesystem C:\\Temp",
            &specs,
        );
        assert_eq!(call.name, "add_connector", "{call:?}");
        let connector = crate::tools::own::connector_from(&call.arguments, &[]).unwrap();
        assert_eq!(connector.command, "npx", "{call:?}");
        assert_eq!(
            connector.args.last().map(String::as_str),
            Some("C:\\Temp"),
            "{call:?}"
        );

        engine::unload();
    }
}
