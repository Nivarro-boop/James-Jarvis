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
        if turn.system.contains("Ausdauer – Zwischenstand") {
            assert!(turn.tools.is_empty());
            sink(Chunk::Text("Die ersten fünf Ergebnisse stimmen.".into()));
            return Ok(());
        }
        let step = self.0.fetch_add(1, Ordering::SeqCst);
        match step {
            0 => {
                assert!(turn.tools.is_empty());
                sink(Chunk::Text("Plan: Rechenergebnisse vergleichen".into()));
            }
            1..=24 => {
                assert!(turn.messages[0].content.contains("Rechenergebnisse"));
                if step > 5 {
                    assert!(turn.messages[0]
                        .content
                        .contains("Die ersten fünf Ergebnisse stimmen."));
                }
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
    assert_eq!((state.rounds, state.tools), (31, 24));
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

struct RequestBatch(Vec<providers::ToolCall>);
#[async_trait]
impl Provider for RequestBatch {
    fn id(&self) -> &'static str {
        "test"
    }
    async fn run(&self, turn: Turn<'_>, sink: &mut providers::Sink<'_>) -> anyhow::Result<()> {
        if turn.tools.is_empty() || turn.messages.iter().any(|m| m.role == "tool") {
            sink(Chunk::Text("Ergebnis".into()));
        } else {
            for call in &self.0 {
                sink(Chunk::ToolCall(call.clone()));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Approvals(Mutex<Vec<(String, bool)>>);
#[async_trait]
impl Confirmer for Approvals {
    async fn ask(&self, _: &str, _: &str, detail: &str, voice: bool) -> bool {
        self.0.lock().unwrap().push((detail.into(), voice));
        // Keine Netzaufrufe, nur lokale Notizen für diesen Test erlauben.
        detail.contains("Werkzeug: add_note")
    }
}

#[tokio::test]
async fn one_click_prompt_for_exact_page_list_and_no_network_after_denial() {
    let (emit, log) = emitter();
    let user = Approvals::default();
    let batch = RequestBatch(
        ["a", "b", "c"]
            .into_iter()
            .map(|id| providers::ToolCall {
                id: id.into(),
                name: "read_webpage".into(),
                arguments: json!({"url":format!("https://example.org/{id}")}),
            })
            .collect(),
    );
    run_turn_with_hooks(
        &batch,
        &Registry::standard(),
        &ctx(),
        &emit,
        &user,
        "",
        &mut vec![Msg::user("Vergleich")],
        1,
        &hooks(&emit),
    )
    .await
    .unwrap();
    let approvals = user.0.lock().unwrap();
    assert_eq!(approvals.len(), 1);
    assert!(!approvals[0].1);
    for id in ["a", "b", "c"] {
        assert!(approvals[0]
            .0
            .contains(&format!("https://example.org/{id}")));
    }
    assert_eq!(
        log.lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e,UiEvent::Activity{status,..} if status=="denied"))
            .count(),
        3
    );
}

#[tokio::test]
async fn separate_local_writes_keep_individual_consent_and_duplicates_are_skipped_before_prompting()
{
    let (emit, _) = emitter();
    let user = Approvals::default();
    let mut context = ctx();
    context.permissions.quick = false;
    let batch = RequestBatch(
        ["Eintrag eins", "Eintrag zwei", "Eintrag eins"]
            .into_iter()
            .enumerate()
            .map(|(i, text)| providers::ToolCall {
                id: i.to_string(),
                name: "add_note".into(),
                arguments: json!({"text":text}),
            })
            .collect(),
    );
    run_turn_with_hooks(
        &batch,
        &Registry::standard(),
        &context,
        &emit,
        &user,
        "",
        &mut vec![Msg::user("Notizen")],
        1,
        &hooks(&emit),
    )
    .await
    .unwrap();
    assert_eq!(user.0.lock().unwrap().len(), 2);
    assert_eq!(context.db.list_notes().unwrap().len(), 2);
}

#[tokio::test]
async fn no_provider_call_when_the_next_prompt_exceeds_the_budget() {
    let (emit, _) = emitter();
    let mut options = limits();
    options.tokens = 50_000;
    let hooks = TurnHooks {
        endurance: Some(Run::new(
            Checkpoint::new(options, "test".into()),
            emit.clone(),
        )),
        ..Default::default()
    };
    let provider = LongTask(AtomicUsize::new(0));
    let err = run_turn_with_hooks(
        &provider,
        &Registry::standard(),
        &ctx(),
        &emit,
        &DenyAll,
        "",
        &mut vec![Msg::user("x".repeat(180_000))],
        1,
        &hooks,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("Tokenbudget"));
    assert_eq!(provider.0.load(Ordering::SeqCst), 0);
}
