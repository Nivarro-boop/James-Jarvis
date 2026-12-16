use super::endurance::{Checkpoint, Limits, Run};
use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

fn limits() -> Limits {
    Limits {
        minutes: 30,
        tokens: 2_000_000,
    }
}

fn hooks(emit: &Emitter) -> TurnHooks {
    TurnHooks {
        endurance: Some(Run::new(
            Checkpoint::new(limits(), "test".into()),
            emit.clone(),
        )),
        ..Default::default()
    }
}

struct LongTask(AtomicUsize);

#[async_trait]
impl Provider for LongTask {
    fn id(&self) -> &'static str {
        "test"
    }
    async fn run(&self, turn: Turn<'_>, sink: &mut providers::Sink<'_>) -> anyhow::Result<()> {
        let step = self.0.fetch_add(1, Ordering::SeqCst);
        match step {
            0 => {
                assert!(turn.tools.is_empty());
                sink(Chunk::Text("Plan: Rechenergebnisse vergleichen".into()));
            }
            1..=24 => {
                assert!(turn.messages[0].content.contains("Rechenergebnisse"));
                assert!(!turn.tools.iter().any(|tool| tool.name == "start_autopilot"));
                sink(Chunk::ToolCall(providers::ToolCall {
                    id: step.to_string(),
                    name: "calc".into(),
                    arguments: json!({"expr": format!("{step}+1")}),
                }));
            }
            25 => sink(Chunk::Text("Vorläufiges Ergebnis".into())),
            26 => {
                assert!(turn.tools.is_empty());
                assert!(turn
                    .messages
                    .iter()
                    .any(|m| m.content == "Vorläufiges Ergebnis"));
                sink(Chunk::Text("Geprüftes Ergebnis".into()));
            }
            _ => panic!("Nach der Schlussprüfung darf kein weiterer Aufruf folgen."),
        }
        Ok(())
    }
}

#[tokio::test]
async fn long_task_passes_both_normal_limits_and_speaks_only_the_review() {
    let (emit, log) = emitter();
    let hooks = hooks(&emit);
    let mut history = vec![Msg::user("Vergleiche Zahlen")];
    run_turn_with_hooks(
        &LongTask(AtomicUsize::new(0)),
        &Registry::standard(),
        &ctx(),
        &emit,
        &DenyAll,
        "test",
        &mut history,
        1,
        &hooks,
    )
    .await
    .unwrap();
    let state = hooks.endurance.as_ref().unwrap().state();
    assert_eq!((state.rounds, state.tools), (27, 24));
    assert!(state.tokens_used > 0 && state.draft.is_empty());
    assert_eq!(history.last().unwrap().content, "Geprüftes Ergebnis");
    let log = log.lock().unwrap();
    assert_eq!(
        log.iter()
            .filter(|ev| matches!(ev, UiEvent::Speak { .. }))
            .count(),
        1
    );
    assert!(!log
        .iter()
        .any(|ev| matches!(ev, UiEvent::AssistantDelta { .. })));
    assert_eq!(
        log.iter()
            .filter(|ev| matches!(ev, UiEvent::Activity{status,..} if status=="done"))
            .count(),
        24
    );
}

#[tokio::test]
async fn resume_a_saved_draft_goes_straight_to_review() {
    let (emit, _) = emitter();
    let mut saved = Checkpoint::new(limits(), "test".into());
    saved.plan = "Vergleichen".into();
    saved.draft = "Vorläufiges Ergebnis".into();
    saved.rounds = 99;
    let hooks = TurnHooks {
        endurance: Some(Run::new(saved.resume(limits()), emit.clone())),
        ..Default::default()
    };
    let mut history = vec![Msg::user("Fortsetzung")];
    run_turn_with_hooks(
        &LongTask(AtomicUsize::new(26)),
        &Registry::standard(),
        &ctx(),
        &emit,
        &DenyAll,
        "",
        &mut history,
        1,
        &hooks,
    )
    .await
    .unwrap();
    assert_eq!(hooks.endurance.unwrap().state().rounds, 1);
    assert_eq!(history.len(), 2);
}

struct Repeater(AtomicUsize);
#[async_trait]
impl Provider for Repeater {
    fn id(&self) -> &'static str {
        "test"
    }
    async fn run(&self, turn: Turn<'_>, sink: &mut providers::Sink<'_>) -> anyhow::Result<()> {
        if turn.tools.is_empty() {
            sink(Chunk::Text("Plan".into()));
        } else {
            sink(Chunk::ToolCall(providers::ToolCall {
                id: self.0.fetch_add(1, Ordering::SeqCst).to_string(),
                name: "clock".into(),
                arguments: json!({}),
            }));
        }
        Ok(())
    }
}

#[tokio::test]
async fn stops_on_repeated_tool_batches_even_with_new_ids() {
    let (emit, log) = emitter();
    let error = run_turn_with_hooks(
        &Repeater(AtomicUsize::new(0)),
        &Registry::standard(),
        &ctx(),
        &emit,
        &DenyAll,
        "",
        &mut vec![Msg::user("Prüfe")],
        1,
        &hooks(&emit),
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("zweimal"));
    assert_eq!(
        log.lock()
            .unwrap()
            .iter()
            .filter(|ev| matches!(ev, UiEvent::Activity{status,..} if status=="done"))
            .count(),
        2
    );
}

#[tokio::test]
async fn planning_never_executes_a_model_supplied_action() {
    let (emit, log) = emitter();
    let error = run_turn_with_hooks(
        &CallOnce("clock"),
        &Registry::standard(),
        &ctx(),
        &emit,
        &AllowAll,
        "",
        &mut vec![Msg::user("Plan")],
        1,
        &hooks(&emit),
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("Planungs"));
    assert!(!log
        .lock()
        .unwrap()
        .iter()
        .any(|ev| matches!(ev, UiEvent::Activity { .. })));
}
