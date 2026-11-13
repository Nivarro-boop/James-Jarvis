//! Die Gesprächs-Schleife: fragt den Provider, führt Tools aus, meldet alles ans UI.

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

/// Teilt Text in Sätze (fürs satzweise Vorlesen).
pub fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        cur.push(c);
        let ends = matches!(c, '.' | '!' | '?' | '…' | '\n');
        let next_space = chars.peek().map(|n| n.is_whitespace()).unwrap_or(true);
        if ends && next_space {
            let s = cur.trim().to_string();
            if !s.is_empty() {
                out.push(s);
            }
            cur.clear();
        }
    }
    let s = cur.trim().to_string();
    if !s.is_empty() {
        out.push(s);
    }
    out
}

const MAX_STEPS: usize = 6;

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
    for _ in 0..MAX_STEPS {
        emit(UiEvent::State { state: "thinking".into() });

        let mut buffer = String::new();
        let mut calls = Vec::new();
        let mut limited: Option<(String, String)> = None;

        {
            let specs = registry.specs();
            let turn_data = Turn { system, messages: history, tools: &specs };
            let mut sink = |chunk: Chunk| match chunk {
                Chunk::Text(t) => {
                    buffer.push_str(&t);
                    emit(UiEvent::AssistantDelta { turn, text: t });
                }
                Chunk::ToolCall(tc) => calls.push(tc),
                Chunk::LimitReached { code, message } => limited = Some((code, message)),
                Chunk::Done => {}
            };
            provider.run(turn_data, &mut sink).await?;
        }

        if let Some((code, message)) = limited {
            emit(UiEvent::Panel {
                id: new_id(),
                kind: "limit".into(),
                title: "ChatGPT-Limit erreicht".into(),
                data: serde_json::json!({ "code": code, "message": message }),
            });
            emit(UiEvent::AssistantDone { turn, text: message });
            emit(UiEvent::State { state: "idle".into() });
            return Ok(());
        }

        // Antwort des Modells in den Verlauf.
        let mut assistant = Msg::assistant(buffer.clone());
        if !calls.is_empty() {
            assistant.tool_calls = Some(calls.clone());
        }
        history.push(assistant);

        if calls.is_empty() {
            for sentence in split_sentences(&buffer) {
                emit(UiEvent::Speak { turn, text: sentence });
            }
            emit(UiEvent::AssistantDone { turn, text: buffer });
            emit(UiEvent::State { state: "idle".into() });
            return Ok(());
        }

        // Tools ausführen, Ergebnisse zurück in den Verlauf.
        for call in calls {
            let tool = match registry.get(&call.name) {
                Some(t) => t,
                None => {
                    history.push(Msg::tool_result(&call.id, format!("Unbekanntes Tool: {}", call.name)));
                    continue;
                }
            };
            let label = tool.label(&call.arguments);
            emit(UiEvent::Activity {
                id: call.id.clone(),
                tool: call.name.clone(),
                label: label.clone(),
                status: "running".into(),
                detail: None,
            });

            if tool.risk() == Risk::Confirm {
                let ok = confirm.ask(&call.id, &label, &call.name).await;
                if !ok {
                    emit(UiEvent::Activity {
                        id: call.id.clone(),
                        tool: call.name.clone(),
                        label: label.clone(),
                        status: "denied".into(),
                        detail: None,
                    });
                    history.push(Msg::tool_result(&call.id, "Vom Nutzer abgelehnt."));
                    continue;
                }
            }

            match tool.run(call.arguments.clone(), ctx).await {
                Ok(outcome) => {
                    if let Some((kind, title, data)) = outcome.panel {
                        emit(UiEvent::Panel { id: new_id(), kind, title, data });
                    }
                    emit(UiEvent::Activity {
                        id: call.id.clone(),
                        tool: call.name.clone(),
                        label,
                        status: "done".into(),
                        detail: Some(outcome.summary.clone()),
                    });
                    history.push(Msg::tool_result(&call.id, outcome.summary));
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

    emit(UiEvent::Error { message: "Zu viele Schritte – abgebrochen.".into() });
    emit(UiEvent::State { state: "idle".into() });
    Ok(())
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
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
        ToolCtx { db: Arc::new(Db::memory().unwrap()), http: reqwest::Client::new(), city: "Wien".into() }
    }

    fn block<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(f)
    }

    #[test]
    fn sentences_split_on_punctuation() {
        let s = split_sentences("Hallo Welt. Wie geht es dir? Gut!");
        assert_eq!(s, vec!["Hallo Welt.", "Wie geht es dir?", "Gut!"]);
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
    fn full_turn_runs_tool_and_emits_panel_and_done() {
        let (emit, log) = emitter();
        let reg = Registry::standard();
        let mut history = vec![Msg::user("Wie spät ist es?")];
        block(run_turn(&ClockThenText, &reg, &ctx(), &emit, &AllowAll, "", &mut history, 1)).unwrap();
        let events = log.lock().unwrap();
        assert!(events.iter().any(|e| matches!(e, UiEvent::Panel { kind, .. } if kind == "clock")));
        assert!(events.iter().any(|e| matches!(e, UiEvent::Activity { status, .. } if status == "done")));
        assert!(events.iter().any(|e| matches!(e, UiEvent::AssistantDone { .. })));
        assert!(events.iter().any(|e| matches!(e, UiEvent::Speak { .. })));
    }
}
