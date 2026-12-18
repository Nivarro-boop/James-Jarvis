use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

fn item(label: &str, x: u32) -> Spot {
    Spot {
        label: label.into(),
        x,
        y: 30,
        width: 12,
        height: 10,
        source: Source::Control,
        role: Role::Other,
    }
}

fn plan(prompt: &str, mode: Mode) -> Task {
    Task::Plan {
        prompt: prompt.into(),
        mode,
        pin: None,
        assist: true,
    }
}

#[test]
fn command_parser_preserves_dictation_and_handles_spoken_chains() {
    use Step::*;
    assert_eq!(
        planner::parse("Bitte klicke auf „Suchen“, dann tippe Köln und dann Bonn").unwrap(),
        vec![
            Point(Pointer::Click, "Suchen".into()),
            Type("Köln und dann Bonn".into())
        ]
    );
    assert_eq!(
        planner::parse("Scrolle zwei Mal nach unten. Danach drücke Tab\nTippe: Hallo Welt!")
            .unwrap(),
        vec![Scroll(2), Key("tab".into()), Type("Hallo Welt!".into())]
    );
    assert_eq!(
        planner::parse("Wo finde ich die Schriftgröße?").unwrap(),
        vec![Point(Pointer::Show, "Schriftgröße".into())]
    );
    assert_eq!(
        planner::parse("move → scroll down 4 → press home").unwrap(),
        vec![
            Point(Pointer::Move, "".into()),
            Scroll(4),
            Key("home".into())
        ]
    );
    assert_eq!(
        planner::parse("Doppelklick auf Datei").unwrap(),
        vec![Point(Pointer::Double, "Datei".into())]
    );
    assert_eq!(
        planner::parse("Tippe „Café: ÄÖÜ.“").unwrap(),
        vec![Type("Café: ÄÖÜ.".into())]
    );
}

#[test]
fn hostile_and_unbounded_inputs_fail_before_execution() {
    for input in [
        "",
        "Drücke Enter",
        "press ctrl+V",
        "tippe Hallo\tWelt",
        "scroll down 99999",
        "Drücke Alt+F4",
        "tippe abc\u{202e}d",
    ] {
        assert!(planner::parse(input).is_err(), "{input}");
    }
    assert!(planner::parse(&"Tab\n".repeat(13)).is_err());
    assert!(planner::parse(&"q".repeat(2001)).is_err());
    assert!(planner::parse(&format!("Tippe {}", "🍎".repeat(201))).is_err());
    assert!(Action::Move { x: 100, y: 12 }.validate(100, 50).is_err());
    assert!(Action::Scroll {
        x: 1,
        y: 0,
        scroll_y: i32::MIN
    }
    .validate(10, 10)
    .is_err());
    for req in [
        json!({"kind":"approve","x":1}),
        json!({"kind":"approve","action":"click"}),
        json!({"kind":"click","x":1,"y":1}),
        json!({"kind":"plan","mode":"drive","prompt":"Tab","assist":false,"model":"api"}),
        json!({"kind":"plan","mode":"drive","prompt":"Tab","assist":false,"pin":{"x":4,"y":3,"automatic":true}}),
    ] {
        assert!(serde_json::from_value::<Task>(req).is_err());
    }
}

#[test]
fn visual_names_match_umlauts_and_distinguish_duplicates() {
    let mut spots = vec![
        item("Nicht speichern", 4),
        item("Speichern", 30),
        item("SPEICHERN", 70),
        item("Schriftgröße", 90),
    ];
    let mut ocr = item("Speichern", 31);
    ocr.source = Source::Word;
    spots.push(ocr);
    let screen = Screen { spots };
    assert_eq!(
        screen.matches("speichern"),
        vec![item("Speichern", 30), item("SPEICHERN", 70)]
    );
    assert_eq!(screen.matches("schriftgroesse")[0].x, 90);
    assert!(screen.matches("beliebig").is_empty());
    assert_eq!(screen.numbered().len(), 4);
}

#[derive(Default)]
struct Fixture {
    input: Mutex<Vec<Action>>,
    points: Mutex<Vec<Point>>,
    labels: Mutex<Vec<Spot>>,
    scans: AtomicUsize,
    revision: AtomicUsize,
}
impl Desktop for Fixture {
    fn capture(&self, id: &str) -> Result<Frame> {
        Ok(Frame {
            target: Target {
                id: id.into(),
                title: "Lokal".into(),
                program: "notepad.exe".into(),
                control: id == "edit",
            },
            image: format!("local-{}", self.revision.load(Ordering::SeqCst)),
            width: 120,
            height: 60,
            native: (240, 120),
            focus: 1,
        })
    }
    fn inspect(&self, _: &Frame) -> Result<Screen> {
        self.scans.fetch_add(1, Ordering::SeqCst);
        Ok(Screen {
            spots: self.labels.lock().unwrap().clone(),
        })
    }
    fn point(&self, frame: &Frame, point: Point, stop: &Stop) -> Result<()> {
        stop.check()?;
        ensure!(point.x < frame.width && point.y < frame.height, "außerhalb");
        self.points.lock().unwrap().push(point);
        Ok(())
    }
    fn apply(&self, expected: &Frame, action: &Action, stop: &Stop) -> Result<()> {
        stop.check()?;
        ensure!(*expected == self.capture("edit")?, "Fenster geändert.");
        self.input.lock().unwrap().push(action.clone());
        self.revision.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

async fn setup(window: &str) -> (Controller, Stop, Arc<Fixture>, Session) {
    let c = Controller::default();
    let stop = c.begin(&Uuid::new_v4().to_string()).unwrap();
    let d = Arc::new(Fixture::default());
    *d.labels.lock().unwrap() = vec![item("Suche", 20), item("Öffnen", 40), item("Öffnen", 60)];
    let run = Session::preview(d.clone(), window.into(), Some("test.gguf".into()))
        .await
        .unwrap();
    (c, stop, d, run)
}

#[tokio::test]
async fn dry_run_and_guide_only_point_without_sending_input() {
    for mode in [Mode::Guide, Mode::Probe] {
        let (_c, stop, d, mut s) = setup("edit").await;
        s.advance(None, &stop, plan("Klicke Suche\nTippe Hi", mode))
            .await
            .unwrap();
        assert_eq!(s.view.plan.len(), 2);
        assert!(s.advance(None, &stop, Task::Approve {}).await.is_err());
        s.advance(None, &stop, Task::Point {}).await.unwrap();
        assert_eq!(d.points.lock().unwrap()[0], Point { x: 20, y: 30 });
        let next = s.advance(None, &stop, Task::Next {}).await;
        assert_eq!(next.is_ok(), mode == Mode::Guide);
        assert!(d.input.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn drive_checks_each_step_and_resolves_targets_after_changes() {
    let (_c, stop, d, mut s) = setup("edit").await;
    s.advance(
        None,
        &stop,
        plan("Drücke Tab → Klicke Suche → Tippe James", Mode::Drive),
    )
    .await
    .unwrap();
    assert_eq!(d.scans.load(Ordering::SeqCst), 0);
    assert_eq!(s.view.phase, Phase::Approval);
    assert!(s.advance(None, &stop, Task::Next {}).await.is_err());
    *d.labels.lock().unwrap() = vec![item("Suche", 70)];
    s.advance(None, &stop, Task::Approve {}).await.unwrap();
    assert_eq!(s.view.action, Some(Action::Click { x: 70, y: 30 }));
    assert_eq!(d.input.lock().unwrap().len(), 1);
    s.advance(None, &stop, Task::Approve {}).await.unwrap();
    assert_eq!(s.view.executed, 2);
    s.advance(None, &stop, Task::Approve {}).await.unwrap();
    assert_eq!(s.view.phase, Phase::Done);
    assert_eq!(s.view.executed, 3);
    assert_eq!(s.view.requests, 0);
    assert_eq!(
        d.input.lock().unwrap()[2],
        Action::Type {
            text: "James".into()
        }
    );
}

#[tokio::test]
async fn ambiguous_names_require_selection_and_separate_approval() {
    let (_c, stop, d, mut s) = setup("edit").await;
    s.advance(None, &stop, plan("Klicke Öffnen", Mode::Drive))
        .await
        .unwrap();
    assert_eq!(s.view.phase, Phase::Choose);
    assert!(s.advance(None, &stop, Task::Approve {}).await.is_err());
    assert!(s
        .advance(None, &stop, Task::Pick { index: 80 })
        .await
        .is_err());
    s.advance(None, &stop, Task::Pick { index: 1 })
        .await
        .unwrap();
    assert_eq!(s.view.action, Some(Action::Click { x: 60, y: 30 }));
    d.revision.fetch_add(1, Ordering::SeqCst);
    assert!(s.advance(None, &stop, Task::Approve {}).await.is_err());
    assert!(d.input.lock().unwrap().is_empty());
}

#[tokio::test]
async fn live_preview_sends_only_changed_images_and_cannot_switch_into_drive() {
    let (_c, stop, d, mut s) = setup("other").await;
    s.advance(None, &stop, Task::Refresh {}).await.unwrap();
    assert!(s.view().frame.image.is_empty());
    d.revision.store(1, Ordering::SeqCst);
    s.advance(None, &stop, Task::Refresh {}).await.unwrap();
    assert_eq!(s.view().frame.image, "local-1");
    assert!(s
        .advance(None, &stop, plan("Klicke Suche", Mode::Drive))
        .await
        .is_err());
    s.advance(None, &stop, plan("Übersicht", Mode::Guide))
        .await
        .unwrap();
    s.advance(None, &stop, Task::Pick { index: 0 })
        .await
        .unwrap();
    assert!(s.advance(None, &stop, Task::Refresh {}).await.is_err());
    assert_eq!(s.view.phase, Phase::Guide);
    assert!(d.input.lock().unwrap().is_empty());
}

#[tokio::test]
async fn pin_works_without_ocr_or_language_model() {
    let (_c, stop, d, mut s) = setup("edit").await;
    let request = |x| Task::Plan {
        prompt: "Klicke hier".into(),
        pin: Some(Point { x, y: 15 }),
        mode: Mode::Drive,
        assist: false,
    };
    assert!(s.advance(None, &stop, request(120)).await.is_err());
    s.advance(None, &stop, request(50)).await.unwrap();
    assert_eq!(s.view.action, Some(Action::Click { x: 50, y: 15 }));
    assert_eq!(d.scans.load(Ordering::SeqCst), 0);
    assert!(d.input.lock().unwrap().is_empty());
}

struct Local(String);
#[async_trait::async_trait]
impl Brain for Local {
    async fn generate(&self, _system: &'static str, input: String) -> Result<String> {
        assert!(
            !input.contains("local-0")
                && !input.contains("notepad.exe")
                && !input.contains("base64")
        );
        assert!(input.contains("Suche"));
        Ok(self.0.clone())
    }
}

#[tokio::test]
async fn local_planner_can_only_address_current_observed_ids_or_literal_user_text() {
    let screen = Screen {
        spots: vec![item("Suche", 90)],
    };
    for output in [
        json!({"aktion":"klick","nummer":0,"text":"x"}),
        json!({"aktion":"klick","nummer":2,"text":"x"}),
        json!({"aktion":"tippen","text":"Beliebig"}),
        json!({"aktion":"klick","nummer":1,"text":"x","x":5}),
        json!({"aktion":"shell","text":"x"}),
    ] {
        assert!(
            decision::decide(&Local(output.to_string()), "Test", &screen, &[], (110, 50))
                .await
                .is_err()
        );
    }
    let (_c, stop, d, mut s) = setup("edit").await;
    let local = Local(json!({"aktion":"klick","nummer":1,"text":"Öffne die Suche."}).to_string());
    s.advance(
        Some(&local),
        &stop,
        plan("Durchsuche die Seite nach dem Eintrag", Mode::Drive),
    )
    .await
    .unwrap();
    assert_eq!(s.view.phase, Phase::Approval);
    assert_eq!(s.view.requests, 1);
    assert_eq!(s.view.action, Some(Action::Click { x: 20, y: 30 }));
    assert!(d.input.lock().unwrap().is_empty());
    let done = Local(json!({"aktion":"antwort","text":"Hier ist die Suche."}).to_string());
    s.advance(Some(&done), &stop, Task::Approve {})
        .await
        .unwrap();
    assert_eq!(
        (s.view.phase, s.view.requests, s.view.executed),
        (Phase::Done, 2, 1)
    );
}

#[tokio::test]
async fn single_use_approval_cancel_and_deadline() {
    let (c, _old, d, s) = setup("edit").await;
    let id = Uuid::new_v4().to_string();
    let guard = c.begin(&id).unwrap();
    assert!(_old.check().is_err());
    let view = c.publish(&id, &guard, s).unwrap();
    let ticket = view.ticket.unwrap();
    let (stop, mut run) = c.checkout(&id, &ticket).unwrap();
    assert!(c.checkout(&id, &ticket).is_err());
    run.advance(None, &stop, plan("Drücke Tab", Mode::Drive))
        .await
        .unwrap();
    let proposal = c.publish(&id, &stop, run).unwrap();
    assert!(c.checkout(&id, &ticket).is_err());
    c.cancel(Some("other"));
    assert!(stop.check().is_ok());
    let guard = stop.clone();
    let waiting =
        tokio::spawn(async move { guard.until(std::future::pending::<Result<()>>()).await });
    c.cancel(Some(&id));
    assert!(tokio::time::timeout(Duration::from_secs(2), waiting)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert!(c.checkout(&id, &proposal.ticket.unwrap()).is_err());
    let mut next = c.begin(&id).unwrap();
    next.deadline = Instant::now();
    assert!(next.check().is_err());
    assert!(d.input.lock().unwrap().is_empty());
}

#[tokio::test]
async fn navigation_approval_is_restricted_to_explicit_navigation_sequences() {
    for prompt in [
        "Tab",
        "Tab\nTippe James",
        "Klicke Suche\nTab",
        "Tab\nZeige Suche",
        "Tab\nLies den Text",
    ] {
        let (_c, stop, d, mut s) = setup("edit").await;
        s.advance(None, &stop, plan(prompt, Mode::Drive))
            .await
            .unwrap();
        assert!(!s.view().navigation);
        assert!(s.advance(None, &stop, Task::Navigate {}).await.is_err());
        assert!(d.input.lock().unwrap().is_empty());
    }
    let controller = Controller::default();
    let stop = controller.begin(&Uuid::new_v4().to_string()).unwrap();
    let mut s = Session::preview(Arc::new(Practice::default()), PRACTICE.into(), None)
        .await
        .unwrap();
    let initial = s.view.frame.image.clone();
    s.advance(
        None,
        &stop,
        plan("Drücke Tab, dann scrolle nach unten", Mode::Drive),
    )
    .await
    .unwrap();
    assert!(s.view().navigation);
    s.advance(None, &stop, Task::Navigate {}).await.unwrap();
    assert_eq!((s.view.phase, s.view.executed), (Phase::Done, 2));
    assert_ne!(s.view.frame.image, initial);
    assert!(!s.view().navigation);
}

#[tokio::test]
async fn practice_run_never_executes_markup_or_switches_to_a_real_window() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let d = Arc::new(Practice::default());
    assert!(d.capture("1:99").is_err());
    let controller = Controller::default();
    let stop = controller.begin(&Uuid::new_v4().to_string()).unwrap();
    let mut s = Session::preview(d.clone(), PRACTICE.into(), None)
        .await
        .unwrap();
    s.advance(
        None,
        &stop,
        plan(
            "Klicke auf das Feld Suche, dann tippe <title>&",
            Mode::Drive,
        ),
    )
    .await
    .unwrap();
    for _ in 0..2 {
        assert_eq!(s.view.phase, Phase::Approval);
        s.advance(None, &stop, Task::Approve {}).await.unwrap();
    }
    assert_eq!(s.view.phase, Phase::Done);
    let svg = String::from_utf8(
        STANDARD
            .decode(s.view.frame.image.split_once(',').unwrap().1)
            .unwrap(),
    )
    .unwrap();
    assert!(svg.contains("&lt;title&gt;&amp;") && !svg.contains("<title>"));
}

#[test]
fn spoken_requests_ignore_the_wake_phrase_and_preserve_quoted_text() {
    assert_eq!(
        planner::parse("Hey James, zeig mir bitte die Suche.").unwrap(),
        vec![Step::Point(Pointer::Show, "Suche".into())]
    );
    assert_eq!(
        planner::parse("Bitte klicke den Button „Merken“ an, dann tippe James, bitte.").unwrap(),
        vec![
            Step::Point(Pointer::Click, "Merken".into()),
            Step::Type("James, bitte.".into())
        ]
    );
    assert_eq!(
        planner::parse("James Mini, scrolle ein Mal nach unten.").unwrap(),
        vec![Step::Scroll(1)]
    );
    assert_eq!(
        planner::parse("Show me the Search").unwrap(),
        vec![Step::Point(Pointer::Show, "Search".into())]
    );
}

#[tokio::test]
async fn a_spoken_exact_label_only_guides_even_when_drive_and_a_model_are_available() {
    let (_c, stop, d, mut s) = setup("edit").await;
    let local = Local("unused".into());
    *d.labels.lock().unwrap() = vec![item("Merken", 25)];
    s.advance(Some(&local), &stop, plan("Merken", Mode::Drive))
        .await
        .unwrap();
    assert_eq!(s.view.phase, Phase::Guide);
    assert_eq!(s.view.requests, 0);
    assert!(s.advance(None, &stop, Task::Approve {}).await.is_err());
    assert!(d.input.lock().unwrap().is_empty());
}

#[tokio::test]
async fn control_questions_use_visible_roles_without_inference_or_input() {
    for question in [
        "Wie heisst die Schaltflaeche, mit der ich den Bergsee als Favoriten speichern kann?",
        "Wie heißt die Schaltfläche für meine Favoriten?",
        "Wo kann ich die Route als Favorit speichern?",
        "Which button saves this place to favorites?",
        "Wo finde ich die Funktion zum Favorisieren?",
    ] {
        for mode in [Mode::Guide, Mode::Drive, Mode::Probe] {
            let c = Controller::default();
            let stop = c.begin(&Uuid::new_v4().to_string()).unwrap();
            let d = Arc::new(Practice::default());
            let mut s = Session::preview(d.clone(), PRACTICE.into(), Some("test.gguf".into()))
                .await
                .unwrap();
            let before = d.capture(PRACTICE).unwrap();
            s.advance(
                Some(&Local("Keine KI erwartet".into())),
                &stop,
                plan(question, mode),
            )
            .await
            .unwrap();
            assert_eq!(s.view.requests, 0, "{question}");
            assert_eq!(
                s.view.action,
                Some(Action::Move { x: 761, y: 468 }),
                "{question}"
            );
            assert!(s.view.message.contains("„Merken“") && s.view.message.contains("unten rechts"));
            assert!(s.advance(None, &stop, Task::Approve {}).await.is_err());
            assert_eq!(d.capture(PRACTICE).unwrap(), before);
        }
    }
}

#[tokio::test]
async fn ambiguous_hints_are_always_shown_even_in_drive_mode() {
    let (_c, stop, d, mut s) = setup("edit").await;
    *d.labels.lock().unwrap() = [20, 75]
        .map(|x| Spot {
            role: Role::Button,
            ..item("Drucken", x)
        })
        .to_vec();
    s.advance(
        None,
        &stop,
        plan(
            "Welche Schaltfläche brauche ich zum Ausdrucken?",
            Mode::Drive,
        ),
    )
    .await
    .unwrap();
    assert_eq!(s.view.phase, Phase::Choose);
    s.advance(None, &stop, Task::Pick { index: 1 })
        .await
        .unwrap();
    assert_eq!(s.view.phase, Phase::Guide);
    assert_eq!(s.view.action, Some(Action::Move { x: 75, y: 30 }));
    assert!(s.advance(None, &stop, Task::Approve {}).await.is_err());
    assert!(d.input.lock().unwrap().is_empty());
}

#[test]
fn hints_distinguish_fields_from_buttons_and_do_not_guess_negated_actions() {
    let screen = Screen {
        spots: vec![
            Spot {
                role: Role::Text,
                ..item("Speichern", 8)
            },
            Spot {
                role: Role::Button,
                ..item("Nicht speichern", 28)
            },
            Spot {
                role: Role::Field,
                ..item("Suche", 48)
            },
            Spot {
                role: Role::Button,
                ..item("Suche", 68)
            },
            Spot {
                role: Role::Menu,
                ..item("Speichern unter…", 88)
            },
            Spot {
                role: Role::Button,
                ..item("Merken", 108)
            },
        ],
    };
    let targets = |goal| hints::targets(&screen, goal, false);
    assert!(targets("Wie kann ich speichern?").is_empty());
    assert!(targets("Wie kann ich ein Lesezeichen entfernen?").is_empty());
    assert!(targets("Wie kann ich das nicht merken?").is_empty());
    assert!(targets("Wo kann ich meine Favoriten öffnen?").is_empty());
    assert_eq!(targets("Wie heißt das Suchfeld?")[0].x, 48);
    assert_eq!(targets("Welcher Button ist für die Suche?")[0].x, 68);
    assert_eq!(targets("Wo kann ich Speichern unter wählen?")[0].x, 88);
}

#[tokio::test]
async fn free_questions_cannot_turn_model_output_into_clicks() {
    let (_c, stop, d, mut s) = setup("edit").await;
    let reply = r#"{"aktion":"klick","nummer":1,"text":"Klicke auf Suche"}"#;
    let answer = Local(reply.into());
    s.advance(
        Some(&answer),
        &stop,
        plan("Was ist auf dieser Seite zu sehen?", Mode::Drive),
    )
    .await
    .unwrap();
    assert_eq!(s.view.phase, Phase::Done);
    assert_eq!(s.view.requests, 1);
    assert!(s.view.action.is_none());
    assert!(!s.view.message.contains("klick"));
    assert!(s.advance(None, &stop, Task::Approve {}).await.is_err());
    assert!(d.input.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_question_without_an_installed_model_can_locate_real_fields() {
    let (_c, stop, d, mut s) = setup("other").await;
    *d.labels.lock().unwrap() = vec![Spot {
        role: Role::Field,
        ..item("Search", 86)
    }];
    s.advance(None, &stop, plan("Wie kann ich hier suchen?", Mode::Guide))
        .await
        .unwrap();
    assert_eq!(s.view.action, Some(Action::Move { x: 86, y: 30 }));
    assert!(s.view.message.contains("Eingabefeld"));
    assert_eq!(s.view.requests, 0);
}

#[test]
fn duplicate_labels_prefer_the_real_control_in_both_orders() {
    let caption = Spot {
        role: Role::Text,
        ..item("Merken", 40)
    };
    let button = Spot {
        role: Role::Button,
        ..item("Merken", 41)
    };
    for spots in [
        vec![caption.clone(), button.clone()],
        vec![button.clone(), caption],
    ] {
        let screen = Screen { spots };
        assert_eq!(screen.numbered(), vec![&button]);
        assert_eq!(
            hints::targets(
                &screen,
                "Wo kann ich die Route als Favorit speichern?",
                false
            ),
            vec![button.clone()]
        );
    }
}

#[tokio::test]
async fn local_question_formats_only_matching_visible_rows_as_readable_text() {
    let screen = Screen {
        spots: vec![
            item("Suche", 10),
            Spot {
                role: Role::Button,
                ..item("Merken", 40)
            },
            Spot {
                role: Role::Title,
                ..item("Bergsee", 70)
            },
        ],
    };
    let title = "Die Überschrift lautet „Bergsee“.";
    for (response, expected) in [
        (
            r#"{"aktion":"antwort","text":"[3, \"Überschrift\", \"Bergsee\"]"}"#,
            title,
        ),
        ("[3, Überschrift, Bergsee]", title),
        ("[3,Überschrift,Bergsee]", title),
        (r#"[3, "Überschrift", "Bergsee"]"#, title),
        ("```json\n[[3,\"Überschrift\",\"Bergsee\"]]\n```", title),
        (
            r#"[[2,"Schaltfläche","Merken"],[3,"Überschrift","Bergsee"]]"#,
            "Schaltfläche „Merken“\nDie Überschrift lautet „Bergsee“.",
        ),
        (r#"{"aktion":"antwort","text":"  Bergsee  "}"#, "Bergsee"),
        ("Das Ziel ist Bergsee.", "Das Ziel ist Bergsee."),
    ] {
        let reply = decision::answer(&Local(response.into()), "Was steht hier?", &screen)
            .await
            .unwrap();
        assert_eq!(reply.message, expected);
        assert!(reply.action.is_none() && reply.spot.is_none() && !reply.more);
    }
}

#[tokio::test]
async fn invalid_or_mixed_model_rows_are_never_passed_on() {
    let screen = Screen {
        spots: vec![item("Suche", 10)],
    };
    for response in [
        "[0, Element, Suche]",
        "[1, Schaltfläche, Suche]",
        "[1, Element, Suche, Weiter]",
        "[18446744073709551616, Element, Suche]",
        r#"[0,"Element","Suche"]"#,
        r#"[2,"Element","Suche"]"#,
        r#"[1,"Schaltfläche","Suche"]"#,
        r#"[1,"Element","Anderer Text"]"#,
        r#"[1,"Element","Suche","Weiter"]"#,
        r#"[[1,"Element","Suche"],[2,"Element","Unbekannt"]]"#,
        r#"{"aktion":"klick","nummer":1,"text":"Weiter","zusatz":true}"#,
        "```json\n{\"aktion\":\"tippen\",\"text\":\"Weiter\"}\n```",
        "[",
        "[]",
        "{}",
        "```json\n```",
    ] {
        let reply = decision::answer(&Local(response.into()), "Was steht hier?", &screen)
            .await
            .unwrap();
        assert!(
            reply.message.contains("keine eindeutige Antwort"),
            "{response}"
        );
        assert!(reply.action.is_none() && reply.spot.is_none() && !reply.more);
    }
}

#[tokio::test]
async fn plain_model_rows_preserve_commas_and_cannot_extend_a_label() {
    let screen = Screen {
        spots: vec![item("Suche", 10), item("Bergsee, Tirol", 60)],
    };
    for (row, matches) in [
        ("[2, Element, Bergsee, Tirol]", true),
        ("[2, Element, Bergsee]", false),
        ("[2, Element, Bergsee, Tirol, Weiter]", false),
    ] {
        let reply = decision::answer(&Local(row.into()), "Welcher Ort?", &screen)
            .await
            .unwrap();
        assert_eq!(reply.message == "Element „Bergsee, Tirol“", matches);
        assert!(reply.action.is_none());
    }
}
