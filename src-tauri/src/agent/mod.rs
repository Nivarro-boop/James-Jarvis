//! Die Gesprächs-Schleife: fragt den Provider, führt Tools aus, meldet alles ans UI.

mod direct;
pub mod providers;

use crate::events::{Emitter, UiEvent};
use crate::tools::{Registry, Risk, ToolCtx};
use async_trait::async_trait;
use providers::{Chunk, Msg, Provider, Turn};

/// Fragt den Nutzer um Zustimmung für riskante Tools.
#[async_trait]
pub trait Confirmer: Send + Sync {
    async fn ask(&self, id: &str, title: &str, detail: &str) -> bool;
}

/// Aufgaben am PC brauchen oft mehrere Runden (ansehen, lesen, ändern, prüfen).
const MAX_STEPS: usize = 10;

/// How often a model call is repeated after a transient failure.
const MAX_RETRIES: u32 = 2;
const RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(700);

/// Server overload and network trouble usually pass within seconds. Rate
/// limits (429) are not repeated: they often mean an exhausted quota.
fn is_transient(error: &anyhow::Error) -> bool {
    if let Some(network) = error.downcast_ref::<reqwest::Error>() {
        return network.is_connect() || network.is_timeout();
    }
    let text = error.to_string();
    ["(500 ", "(502 ", "(503 ", "(504 ", "(529 "]
        .iter()
        .any(|code| text.contains(code))
}

/// Error text of a turn that the user stopped.
pub const CANCELLED: &str = "Antwort abgebrochen.";

/// Wraps a provider so that a pending model call ends as soon as the user stops
/// the turn. A running tool is never interrupted; it finishes and reports its
/// result, so the status of an action stays known.
pub struct Cancellable {
    pub inner: std::sync::Arc<dyn Provider>,
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[async_trait]
impl Provider for Cancellable {
    fn id(&self) -> &'static str {
        self.inner.id()
    }
    async fn run(&self, turn: Turn<'_>, sink: &mut providers::Sink<'_>) -> anyhow::Result<()> {
        let stopped = async {
            while !self.cancel.load(std::sync::atomic::Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        };
        tokio::select! {
            biased;
            _ = stopped => anyhow::bail!(CANCELLED),
            result = self.inner.run(turn, sink) => result,
        }
    }
}

fn message_bytes(message: &Msg) -> usize {
    let calls: usize = message
        .tool_calls
        .iter()
        .flatten()
        .map(|call| call.name.len() + call.arguments.to_string().len())
        .sum();
    let extra = message
        .provider_data
        .as_ref()
        .map_or(0, |data| data.to_string().len());
    message.content.len() + calls + extra
}

/// Drops the oldest complete exchanges until the conversation fits the budget.
/// A cut is only made in front of a user message, so a tool call always keeps
/// its result. The newest exchange is never dropped.
pub fn trim_history(history: &mut Vec<Msg>, max_bytes: usize) {
    let mut total: usize = history.iter().map(message_bytes).sum();
    while total > max_bytes {
        let Some(next) = history
            .iter()
            .skip(1)
            .position(|message| message.role == "user")
            .map(|index| index + 1)
        else {
            break;
        };
        let removed: usize = history[..next].iter().map(message_bytes).sum();
        history.drain(..next);
        total -= removed;
    }
}

/// Werkzeugergebnisse früherer Nutzerfragen: lange Texte kürzen, Bilder entfernen. So gehen große
/// Webseiten, Dateien und Bildschirmfotos nicht mit jeder weiteren Frage erneut an den Anbieter.
pub fn compact_tool_results(history: &mut [Msg], max_bytes: usize) {
    for message in history.iter_mut().filter(|m| m.role == "tool") {
        if message.content.len() > max_bytes + 40 {
            message.content = clip(std::mem::take(&mut message.content), max_bytes);
        }
        if message.image.take().is_some() {
            message.content.push_str("\n[Bild entfernt]");
        }
    }
}

/// Ältere Werkzeugergebnisse werden auf diese Länge gekürzt.
pub const OLD_TOOL_RESULT_BYTES: usize = 1500;

/// Shortens an oversized tool result at a character boundary.
fn clip(mut text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push_str("\n[Ergebnis gekürzt]");
    text
}

/// Keep attempted tool results if a later model call fails, so a retry cannot
/// silently lose evidence of an already-sent message or created event.
pub fn recover_failed_turn(history: &mut Vec<Msg>, initial_len: usize) -> bool {
    // A panic may interrupt a batch before every requested tool has a result.
    // Fill the missing results explicitly rather than silently reissuing them.
    let last_call_index = history
        .iter()
        .enumerate()
        .skip(initial_len)
        .rev()
        .find(|(_, message)| {
            message
                .tool_calls
                .as_ref()
                .is_some_and(|calls| !calls.is_empty())
        })
        .map(|(index, _)| index);
    if let Some(index) = last_call_index {
        let calls = history[index].tool_calls.clone().unwrap_or_default();
        let finished: std::collections::HashSet<String> = history
            .iter()
            .skip(index + 1)
            .filter_map(|message| message.tool_call_id.clone())
            .collect();
        for call in calls {
            if !finished.contains(&call.id) {
                history.push(Msg::tool_result(call.id, "Werkzeugausführung unterbrochen. Der Status ist unklar; vor einer Wiederholung prüfen."));
            }
        }
    }
    let had_tools = last_call_index.is_some()
        || history
            .iter()
            .skip(initial_len)
            .any(|message| message.role == "tool");
    if had_tools {
        history.push(recovery_message());
    } else {
        history.truncate(initial_len);
    }
    had_tools
}

fn recovery_message() -> Msg {
    Msg::assistant("Die Antwort wurde nach Werkzeugaufrufen unterbrochen. Prüfe die Ergebnisse der bereits versuchten Aktionen; führe sie nicht automatisch erneut aus.")
}

/// Führt eine komplette Antwortrunde aus (inkl. mehrfacher Tool-Aufrufe).
#[allow(clippy::too_many_arguments)]
pub async fn run_turn(
    provider: &dyn Provider,
    registry: &Registry,
    ctx: &ToolCtx,
    emit: &Emitter,
    confirm: &dyn Confirmer,
    system: &str,
    history: &mut Vec<Msg>,
    turn: u64,
) -> anyhow::Result<()> {
    let direct = history
        .last()
        .filter(|m| m.role == "user")
        .and_then(|m| direct::DirectCommand::recognize(&m.content));
    let provider = direct
        .as_ref()
        .map_or(provider, |command| command as &dyn Provider);
    let mut remaining_calls = crate::security::MAX_TOOL_CALLS;
    let mut denied_tools = std::collections::HashSet::new();
    for _ in 0..MAX_STEPS {
        emit(UiEvent::State {
            state: "thinking".into(),
        });

        let mut buffer = String::new();
        let mut calls = Vec::new();
        let mut limited: Option<(String, String)> = None;
        let mut provider_data = None;

        let specs = registry.specs_for(&ctx.permissions);
        let mut attempt = 0;
        loop {
            let result = {
                let turn_data = Turn {
                    system,
                    messages: history,
                    tools: &specs,
                };
                let mut sink = |chunk: Chunk| match chunk {
                    Chunk::Text(t) => {
                        buffer.push_str(&t);
                        emit(UiEvent::AssistantDelta { turn, text: t });
                    }
                    Chunk::ToolCall(tc) => calls.push(tc),
                    Chunk::ProviderData(data) => provider_data = Some(data),
                    Chunk::LimitReached { code, message } => limited = Some((code, message)),
                    Chunk::Done => {}
                };
                provider.run(turn_data, &mut sink).await
            };
            match result {
                Ok(()) => break,
                // Retry only while nothing of the answer has arrived, so no text
                // appears twice and no tool call is requested twice.
                Err(error)
                    if attempt < MAX_RETRIES
                        && buffer.is_empty()
                        && calls.is_empty()
                        && is_transient(&error) =>
                {
                    attempt += 1;
                    limited = None;
                    provider_data = None;
                    tokio::time::sleep(RETRY_DELAY * attempt).await;
                }
                Err(error) => return Err(error),
            }
        }

        if let Some((code, message)) = limited {
            emit(UiEvent::Panel {
                id: new_id(),
                kind: "limit".into(),
                title: "ChatGPT-Limit erreicht".into(),
                data: serde_json::json!({ "code": code, "message": message }),
            });
            history.push(Msg::assistant(message.clone()));
            emit(UiEvent::Speak {
                turn,
                text: "Das ChatGPT-Limit ist erreicht. Die Details stehen im Fenster.".into(),
            });
            emit(UiEvent::AssistantDone {
                turn,
                text: message,
            });
            return Ok(());
        }

        // Validate the complete batch before executing anything, including IDs
        // reused from earlier rounds (which could otherwise replay an action).
        let mut ids: std::collections::HashSet<String> = history
            .iter()
            .flat_map(|m| m.tool_calls.iter().flatten().map(|c| c.id.clone()))
            .collect();
        if calls.len() > remaining_calls
            || calls
                .iter()
                .any(|c| c.id.is_empty() || c.id.len() > 256 || !ids.insert(c.id.clone()))
        {
            anyhow::bail!("Werkzeugaufrufe wegen überschrittener Grenze oder wiederverwendeter Kennung abgelehnt.");
        }
        remaining_calls -= calls.len();

        if calls.is_empty() && buffer.trim().is_empty() {
            anyhow::bail!("Das Modell lieferte keine Antwort. Bitte erneut versuchen.");
        }

        // Antwort des Modells in den Verlauf.
        let mut assistant = Msg::assistant(buffer.clone());
        assistant.provider_data = provider_data;
        if !calls.is_empty() {
            assistant.tool_calls = Some(calls.clone());
        }
        history.push(assistant);

        if calls.is_empty() {
            emit(UiEvent::Speak {
                turn,
                text: buffer.clone(),
            });
            emit(UiEvent::AssistantDone { turn, text: buffer });
            return Ok(());
        }

        // Tools ausführen, Ergebnisse zurück in den Verlauf.
        for call in calls {
            let tool = match registry.get(&call.name) {
                Some(t) => t,
                None => {
                    history.push(Msg::tool_result(
                        &call.id,
                        format!("Unbekanntes Tool: {}", call.name),
                    ));
                    continue;
                }
            };
            let validation = if !ctx.permissions.allows(&call.name) {
                Err(anyhow::anyhow!(
                    "Werkzeug ist in den Sicherheitseinstellungen gesperrt."
                ))
            } else if call.name.starts_with("mcp_") {
                crate::security::validate_connector_arguments(&call.arguments)
            } else {
                crate::security::validate_arguments(&call.arguments, &tool.parameters())
            };
            if let Err(error) = validation {
                emit(UiEvent::Activity {
                    id: call.id.clone(),
                    tool: call.name.clone(),
                    label: call.name.clone(),
                    status: "denied".into(),
                    detail: Some(error.to_string()),
                });
                history.push(Msg::tool_result(&call.id, error.to_string()));
                continue;
            }
            let label: String = tool.label(&call.arguments).chars().take(180).collect();
            emit(UiEvent::Activity {
                id: call.id.clone(),
                tool: call.name.clone(),
                label: label.clone(),
                status: "running".into(),
                detail: None,
            });

            if tool.risk() == Risk::Confirm {
                if denied_tools.contains(&call.name) {
                    emit(UiEvent::Activity {
                        id: call.id.clone(),
                        tool: call.name.clone(),
                        label,
                        status: "denied".into(),
                        detail: Some("In diesem Nutzerauftrag bereits abgelehnt.".into()),
                    });
                    history.push(Msg::tool_result(
                        &call.id,
                        "Freigabe bereits abgelehnt. Warte auf einen neuen Nutzerauftrag.",
                    ));
                    continue;
                }
                let arguments = if call.name == "add_task_list" {
                    call.arguments["lines"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned()
                } else {
                    serde_json::to_string_pretty(&call.arguments).unwrap_or_default()
                };
                let detail = format!(
                    "Werkzeug: {}\nKI-Anbieter dieser Unterhaltung: {}\nErgebnisse fließen in diese Unterhaltung ein.\n\n{}",
                    call.name, ctx.provider_name, arguments
                );
                let ok = confirm.ask(&call.id, &label, &detail).await;
                if !ok {
                    denied_tools.insert(call.name.clone());
                    emit(UiEvent::Activity {
                        id: call.id.clone(),
                        tool: call.name.clone(),
                        label: label.clone(),
                        status: "denied".into(),
                        detail: None,
                    });
                    history.push(Msg::tool_result(&call.id, "Abgelehnt oder Freigabe abgelaufen. Nicht ohne neuen Nutzerauftrag erneut anfordern."));
                    continue;
                }
            }

            match tool.run(call.arguments.clone(), ctx).await {
                Ok(outcome) => {
                    if let Some((kind, title, data)) = outcome.panel {
                        emit(UiEvent::Panel {
                            id: new_id(),
                            kind,
                            title,
                            data,
                        });
                    }
                    let summary = clip(outcome.summary, crate::security::MAX_TOOL_RESULT_BYTES);
                    emit(UiEvent::Activity {
                        id: call.id.clone(),
                        tool: call.name.clone(),
                        label,
                        status: "done".into(),
                        detail: Some(summary.clone()),
                    });
                    let mut result = Msg::tool_result(&call.id, summary);
                    result.image =
                        outcome
                            .image_jpeg
                            .filter(|bytes| !bytes.is_empty())
                            .map(|bytes| {
                                use base64::Engine;
                                base64::engine::general_purpose::STANDARD.encode(bytes)
                            });
                    history.push(result);
                }
                Err(e) => {
                    emit(UiEvent::Activity {
                        id: call.id.clone(),
                        tool: call.name.clone(),
                        label,
                        status: "error".into(),
                        detail: Some(e.to_string()),
                    });
                    history.push(Msg::tool_result(&call.id, format!("Fehler: {e}")));
                }
            }
        }
    }

    let message = "Zu viele Schritte – abgebrochen. Bereits versuchte Aktionen bitte in der Aktivität prüfen.";
    history.push(Msg::assistant(message));
    emit(UiEvent::Error {
        message: message.into(),
    });
    emit(UiEvent::AssistantDone {
        turn,
        text: message.into(),
    });
    Ok(())
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Lehnt jede Freigabe ab: Routinen laufen ohne den Nutzer und führen nichts Riskantes aus.
pub struct DenyAll;
#[async_trait]
impl Confirmer for DenyAll {
    async fn ask(&self, _id: &str, _title: &str, _detail: &str) -> bool {
        false
    }
}

/// Lässt riskante Tools immer zu (für Tests).
pub struct AllowAll;
#[async_trait]
impl Confirmer for AllowAll {
    async fn ask(&self, _id: &str, _title: &str, _detail: &str) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::events::UiEvent;
    use std::sync::{Arc, Mutex};

    fn emitter() -> (Emitter, Arc<Mutex<Vec<UiEvent>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l = log.clone();
        let e: Emitter = Arc::new(move |ev| l.lock().unwrap().push(ev));
        (e, log)
    }

    fn ctx() -> ToolCtx {
        ToolCtx {
            db: Arc::new(Db::memory().unwrap()),
            http: reqwest::Client::new(),
            city: "Wien".into(),
            permissions: crate::security::ToolPermissions::default(),
            provider_name: "mock".into(),
            secrets: Arc::new(crate::secrets::Secrets::memory()),
        }
    }

    fn block<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn failure_recovery_retains_tool_results_to_avoid_repeating_actions() {
        let mut history = vec![
            Msg::user("früher"),
            Msg::assistant("ok"),
            Msg::user("sende"),
            Msg::assistant(""),
            Msg::tool_result("1", "gesendet"),
        ];
        assert!(recover_failed_turn(&mut history, 2));
        assert!(history
            .iter()
            .any(|m| m.role == "tool" && m.content == "gesendet"));
        assert!(history
            .last()
            .unwrap()
            .content
            .contains("nicht automatisch erneut"));
    }

    #[test]
    fn failure_during_tool_batch_marks_missing_results_as_unknown() {
        let mut assistant = Msg::assistant("");
        assistant.tool_calls = Some(vec![providers::ToolCall {
            id: "a".into(),
            name: "send_gmail".into(),
            arguments: serde_json::json!({}),
        }]);
        let mut history = vec![Msg::user("alte Frage"), Msg::user("sende"), assistant];
        assert!(recover_failed_turn(&mut history, 1));
        assert_eq!(history[3].tool_call_id.as_deref(), Some("a"));
        assert!(history[3].content.contains("Status ist unklar"));
    }

    #[test]
    fn failure_without_tools_discards_unfinished_turn() {
        let mut history = vec![
            Msg::user("früher"),
            Msg::assistant("ok"),
            Msg::user("erneut"),
        ];
        assert!(!recover_failed_turn(&mut history, 2));
        assert_eq!(history.len(), 2);
    }

    #[test]
    fn trimming_drops_whole_exchanges_and_keeps_the_newest() {
        let mut call = Msg::assistant("");
        call.tool_calls = Some(vec![providers::ToolCall {
            id: "a".into(),
            name: "clock".into(),
            arguments: serde_json::json!({}),
        }]);
        let mut history = vec![
            Msg::user("x".repeat(400)),
            call,
            Msg::tool_result("a", "y".repeat(400)),
            Msg::assistant("fertig"),
            Msg::user("zweite Frage"),
            Msg::assistant("zweite Antwort"),
            Msg::user("z".repeat(900)),
        ];
        let untouched = history.clone();
        trim_history(&mut history, 10_000);
        assert_eq!(history.len(), untouched.len());
        trim_history(&mut history, 950);
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].content, "zweite Frage");
        // The newest exchange stays even when it alone exceeds the budget.
        trim_history(&mut history, 10);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].content.len(), 900);
    }

    #[test]
    fn oversized_tool_results_are_clipped_at_a_character_boundary() {
        assert_eq!(clip("kurz".into(), 10), "kurz");
        let clipped = clip("ää".repeat(10), 5);
        assert!(clipped.starts_with("ää\n"));
        assert!(clipped.ends_with("[Ergebnis gekürzt]"));
    }

    // Test-Provider, der nie antwortet.
    struct Never;
    #[async_trait]
    impl Provider for Never {
        fn id(&self) -> &'static str {
            "never"
        }
        async fn run(
            &self,
            _turn: Turn<'_>,
            _sink: &mut providers::Sink<'_>,
        ) -> anyhow::Result<()> {
            std::future::pending::<()>().await;
            Ok(())
        }
    }

    #[tokio::test]
    async fn stopped_turn_no_longer_waits_for_the_model() {
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let provider = Cancellable {
            inner: Arc::new(Never),
            cancel: cancel.clone(),
        };
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        let (emit, _log) = emitter();
        let mut history = vec![Msg::user("Hallo")];
        let error = run_turn(
            &provider,
            &Registry::standard(),
            &ctx(),
            &emit,
            &AllowAll,
            "",
            &mut history,
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(error.to_string(), CANCELLED);
    }

    // Test-Provider ohne Text und ohne Tool-Aufruf.
    struct Silent;
    #[async_trait]
    impl Provider for Silent {
        fn id(&self) -> &'static str {
            "silent"
        }
        async fn run(&self, _turn: Turn<'_>, sink: &mut providers::Sink<'_>) -> anyhow::Result<()> {
            sink(Chunk::Done);
            Ok(())
        }
    }

    #[test]
    fn empty_model_answer_is_reported_as_an_error() {
        let (emit, _log) = emitter();
        let mut history = vec![Msg::user("Hallo")];
        let result = block(run_turn(
            &Silent,
            &Registry::standard(),
            &ctx(),
            &emit,
            &AllowAll,
            "",
            &mut history,
            1,
        ));
        assert!(result.unwrap_err().to_string().contains("keine Antwort"));
        assert_eq!(history.len(), 1);
    }

    // Test-Provider: scheitert zweimal mit Überlastung, antwortet dann.
    struct Flaky(std::sync::atomic::AtomicUsize);
    #[async_trait]
    impl Provider for Flaky {
        fn id(&self) -> &'static str {
            "flaky"
        }
        async fn run(&self, _turn: Turn<'_>, sink: &mut providers::Sink<'_>) -> anyhow::Result<()> {
            if self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 2 {
                anyhow::bail!("Test (503 Service Unavailable): überlastet");
            }
            sink(Chunk::Text("Da bin ich.".into()));
            sink(Chunk::Done);
            Ok(())
        }
    }

    #[tokio::test]
    async fn transient_failures_are_retried_before_any_text_arrived() {
        let (emit, _log) = emitter();
        let provider = Flaky(std::sync::atomic::AtomicUsize::new(0));
        let mut history = vec![Msg::user("Hallo")];
        run_turn(
            &provider,
            &Registry::standard(),
            &ctx(),
            &emit,
            &AllowAll,
            "",
            &mut history,
            1,
        )
        .await
        .unwrap();
        assert_eq!(provider.0.load(std::sync::atomic::Ordering::SeqCst), 3);
        assert_eq!(history.last().unwrap().content, "Da bin ich.");
    }

    #[test]
    fn only_overload_and_network_errors_count_as_transient() {
        assert!(is_transient(&anyhow::anyhow!(
            "OpenAI (503 Service Unavailable): x"
        )));
        assert!(!is_transient(&anyhow::anyhow!(
            "OpenAI (401 Unauthorized): x"
        )));
        assert!(!is_transient(&anyhow::anyhow!(
            "OpenAI (429 Too Many Requests): x"
        )));
        assert!(!is_transient(&anyhow::anyhow!(CANCELLED)));
    }

    // Test-Provider: ruft zuerst `clock`, nach dem Ergebnis antwortet er mit Text.
    struct ClockThenText;
    #[async_trait]
    impl Provider for ClockThenText {
        fn id(&self) -> &'static str {
            "test"
        }
        async fn run(&self, turn: Turn<'_>, sink: &mut providers::Sink<'_>) -> anyhow::Result<()> {
            let saw_tool = turn.messages.iter().any(|m| m.role == "tool");
            if saw_tool {
                sink(Chunk::Text("Es ist jetzt soweit.".into()));
            } else {
                sink(Chunk::ToolCall(providers::ToolCall {
                    id: "c1".into(),
                    name: "clock".into(),
                    arguments: serde_json::json!({}),
                }));
            }
            sink(Chunk::Done);
            Ok(())
        }
    }

    #[test]
    fn direct_voice_command_obeys_business_permissions() {
        let registry = Registry::standard();
        for allowed in [true, false] {
            let (emit, log) = emitter();
            let mut context = ctx();
            context.permissions.business = allowed;
            let mut history = vec![Msg::user(
                "Hol in zwei Stunden so viel Geld wie möglich ran.",
            )];
            block(run_turn(
                &ClockThenText,
                &registry,
                &context,
                &emit,
                &AllowAll,
                "",
                &mut history,
                1,
            ))
            .unwrap();
            let events = log.lock().unwrap();
            let research_panel = events.iter().find_map(|event| match event {
                UiEvent::Panel { kind, data, .. } if kind == "earning_research" => Some(data),
                _ => None,
            });
            assert_eq!(research_panel.is_some(), allowed);
            if let Some(panel) = research_panel {
                assert_eq!(
                    panel["deadline"].as_i64().unwrap() - panel["started"].as_i64().unwrap(),
                    7200
                );
            }
            assert!(!events
                .iter()
                .any(|event| matches!(event, UiEvent::Panel { kind, .. } if kind == "clock")));
            assert!(events
                .iter()
                .any(|event| matches!(event, UiEvent::Speak { .. })));
        }
    }

    #[test]
    fn full_turn_runs_tool_and_emits_panel_and_done() {
        let (emit, log) = emitter();
        let reg = Registry::standard();
        let mut history = vec![Msg::user("Wie spät ist es?")];
        block(run_turn(
            &ClockThenText,
            &reg,
            &ctx(),
            &emit,
            &AllowAll,
            "",
            &mut history,
            1,
        ))
        .unwrap();
        let events = log.lock().unwrap();
        assert!(events
            .iter()
            .any(|e| matches!(e, UiEvent::Panel { kind, .. } if kind == "clock")));
        assert!(events
            .iter()
            .any(|e| matches!(e, UiEvent::Activity { status, .. } if status == "done")));
        assert!(events
            .iter()
            .any(|e| matches!(e, UiEvent::AssistantDone { .. })));
        assert!(events.iter().any(|e| matches!(e, UiEvent::Speak { .. })));
    }
}
