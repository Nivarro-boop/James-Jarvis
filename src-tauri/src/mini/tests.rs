use super::*;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn call(id: &str, actions: Value) -> Value {
    json!({"status":"completed","output":[
      {"type":"reasoning","encrypted_content":"opaque"},
      {"type":"computer_call","status":"completed","call_id":id,"actions":actions,"pending_safety_checks":[]}
    ]})
}
fn click() -> Value {
    json!({"type":"click","button":"left","x":15,"y":23})
}
fn task(control: bool) -> Task {
    Task {
        prompt: "Tippe Hallo".into(),
        model: Model::Mini,
        control,
    }
}

#[test]
fn action_batches_fail_closed_before_the_first_click() {
    for invalid in [
        json!({"type":"drag","path":[]}),
        json!({"type":"click","x":99,"y":0,"button":"left"}),
        json!({"type":"move","x":0,"y":-1}),
        json!({"type":"move","x":2,"y":0,"keys":["alt"]}),
        json!({"type":"scroll","scroll_x":0,"scroll_y":-3000,"x":1,"y":2}),
        json!({"type":"type","text":"Abc\nSenden"}),
        json!({"type":"type","text":"\u{202e}a"}),
        json!({"type":"type","text":"a".repeat(401)}),
        json!({"type":"keypress","keys":["Enter"]}),
        json!({"type":"keypress","keys":["ctrl","a"]}),
        json!({"type":"type","text":"x","skip_approval":true}),
        json!({"type":"click","button":"right","x":0,"y":0}),
    ] {
        assert!(api::parse(call("a", json!([click(), invalid])), 99, 99).is_err());
    }
    assert!(api::parse(call("x",json!([click(),{"type":"type","text":"Hallo Welt!"},{"type":"keypress","keys":["Tab"]},{"type":"scroll","x":1,"y":3,"scroll_x":0,"scroll_y":-125}])),99,99).is_ok());
}

#[test]
fn incomplete_refused_mixed_and_flagged_replies_require_a_handoff() {
    let valid = call("x", json!([click()]));
    for (field, new_value) in [
        ("/status", json!("incomplete")),
        ("/output/1/status", json!("in_progress")),
        (
            "/output/1/pending_safety_checks",
            json!([{"id":"s","code":"user_confirmation"}]),
        ),
        ("/output/1/pending_safety_checks", Value::Null),
        ("/output/1/call_id", json!("")),
        ("/output/0", valid["output"][1].clone()),
        ("/output/0", json!({"type":"function_call"})),
        (
            "/output/0",
            json!({"type":"message","role":"assistant","status":"completed","content":[{"type":"refusal"}]}),
        ),
    ] {
        let mut reply = valid.clone();
        *reply.pointer_mut(field).unwrap() = new_value;
        assert!(api::parse(reply, 100, 100).is_err(), "{field}");
    }
    assert!(serde_json::from_value::<Task>(
        json!({"model":"skydive-mini","prompt":"x","control":true})
    )
    .is_err());
    assert!(serde_json::from_value::<Task>(
        json!({"model":"gpt-6.1-terra","prompt":"x","control":false})
    )
    .is_ok());
}

#[derive(Default)]
struct Fixture(Mutex<Vec<Action>>);
impl Desktop for Fixture {
    fn capture(&self, window: &str) -> Result<Frame> {
        let count = self.0.lock().unwrap().len();
        Ok(Frame {
            target: Target {
                id: window.into(),
                title: "test".into(),
                program: "notepad.exe".into(),
                control: true,
            },
            image: format!("data:image/jpeg;base64,image{count}"),
            width: 100,
            height: 100,
            native: (100, 100),
            focus: 1,
        })
    }
    fn apply(&self, expected: &Frame, action: &Action, stop: &Stop) -> Result<()> {
        stop.check()?;
        ensure!(self.capture("123")? == *expected, "Bild geändert.");
        self.0.lock().unwrap().push(action.clone());
        Ok(())
    }
}

async fn server(responses: Vec<Value>) -> (String, tokio::task::JoinHandle<Vec<Value>>) {
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/v1/responses", server.local_addr().unwrap());
    let handle = tokio::spawn(async move {
        let mut history = vec![];
        for response in responses {
            let (mut socket, _) = server.accept().await.unwrap();
            let mut bytes = Vec::new();
            let mut chunk = [0; 4096];
            loop {
                let got = socket.read(&mut chunk).await.unwrap();
                assert!(got > 0);
                bytes.extend_from_slice(&chunk[..got]);
                if let Some(end) = bytes.windows(4).position(|p| p == b"\r\n\r\n") {
                    let header = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
                    assert!(header.starts_with("post /v1/responses "));
                    assert!(header.contains("authorization: bearer placeholder"));
                    let len = header
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "))
                        .unwrap()
                        .parse::<usize>()
                        .unwrap();
                    if bytes.len() >= end + 4 + len {
                        history.push(serde_json::from_slice::<Value>(&bytes[end + 4..]).unwrap());
                        break;
                    }
                }
            }
            let body = response.to_string();
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",body.len(),body).as_bytes()).await.unwrap();
        }
        history
    });
    (endpoint, handle)
}

#[tokio::test]
async fn real_http_loop_replays_the_call_with_a_new_image_only_after_individual_approvals() {
    let model = call("a1", json!([click(),{"type":"type","text":"Hallo"}]));
    let (endpoint,log)=server(vec![model.clone(),json!({"status":"completed","output":[
        {"role":"assistant","type":"message","status":"completed","content":[{"type":"output_text","text":"Hallo ist sichtbar."}]}]})]).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let api = Api {
        client: &client,
        key: "placeholder",
        fixture: Some(endpoint),
    };
    let driver = Arc::new(Fixture::default());
    let controller = Controller::default();
    let id = Uuid::new_v4().to_string();
    let stop = controller.begin(&id).unwrap();
    let mut view = controller
        .publish(
            &id,
            &stop,
            Session::preview(driver.clone(), "123".into())
                .await
                .unwrap(),
        )
        .unwrap();
    assert_eq!(view.phase, "preview");
    for i in 0..3 {
        let ticket = view.ticket.unwrap();
        assert!(controller.checkout(&id, "invalid").is_err());
        let (stop, mut run) = controller.checkout(&id, &ticket).unwrap();
        assert!(controller.checkout(&id, &ticket).is_err());
        run.advance(driver.clone(), &api, &stop, (i == 0).then(|| task(true)))
            .await
            .unwrap();
        view = controller.publish(&id, &stop, run).unwrap();
        assert!(controller.checkout(&id, &ticket).is_err());
        assert_eq!(view.executed, i);
        assert_eq!(driver.0.lock().unwrap().len(), i);
        if i < 2 {
            assert_eq!(view.phase, "approval");
        }
    }
    assert!(view.ticket.is_none());
    assert_eq!(view.phase, "done");
    assert_eq!(view.message, "Hallo ist sichtbar.");
    let history = log.await.unwrap();
    assert_eq!(history.len(), 2);
    let req = &history[0];
    assert_eq!(req["store"], false);
    assert_eq!(req["model"], "gpt-5.4-mini");
    assert_eq!(req["tools"], json!([{"type":"computer"}]));
    assert_eq!(req["input"][0]["content"][1]["detail"], "original");
    assert!(req["input"][0]["content"][1]["image_url"]
        .as_str()
        .unwrap()
        .ends_with("image0"));
    let items = history[1]["input"].as_array().unwrap();
    assert_eq!(items[1], model["output"][0]);
    assert_eq!(items[2], model["output"][1]);
    assert_eq!(
        items[3],
        api::observation("a1", "data:image/jpeg;base64,image2")
    );
}

#[tokio::test]
async fn guide_and_view_only_targets_cannot_be_upgraded_to_control() {
    let (endpoint, log) = server(vec![
        call("s", json!([{"type":"screenshot"}])),
        call("p", json!([click()])),
    ])
    .await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let api = Api {
        client: &client,
        key: "placeholder",
        fixture: Some(endpoint),
    };
    let driver = Arc::new(Fixture::default());
    let c = Controller::default();
    let id = Uuid::new_v4().to_string();
    let stop = c.begin(&id).unwrap();
    let mut run = Session::preview(driver.clone(), "123".into())
        .await
        .unwrap();
    run.frame.target.control = false;
    assert!(run
        .advance(driver.clone(), &api, &stop, Some(task(true)))
        .await
        .is_err());
    run.advance(driver.clone(), &api, &stop, Some(task(false)))
        .await
        .unwrap();
    assert!(run
        .advance(driver.clone(), &api, &stop, None)
        .await
        .is_err());
    let view = c.publish(&id, &stop, run).unwrap();
    assert_eq!(view.phase, "guide");
    assert!(view.ticket.is_none() && view.action.is_some());
    assert!(driver.0.lock().unwrap().is_empty());
    assert_eq!(log.await.unwrap().len(), 2);
}

#[tokio::test]
async fn cancellation_invalidates_proposals_and_interrupts_pending_network_io() {
    let c = Controller::default();
    let id = Uuid::new_v4().to_string();
    assert!(c.begin("123").is_err());
    let stop = c.begin(&id).unwrap();
    let other = Uuid::new_v4().to_string();
    c.cancel(Some(&other));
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
    let mut next = c.begin(&other).unwrap();
    next.deadline = Instant::now();
    assert!(next.check().is_err());
    assert!(stop.check().is_err());
}

#[tokio::test]
async fn blocked_replays_and_limits_do_not_execute_inputs() {
    let driver = Arc::new(Fixture::default());
    let c = Controller::default();
    let id = Uuid::new_v4().to_string();
    let stop = c.begin(&id).unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let (endpoint, log) = server(vec![
        call("s", json!([{"type":"screenshot"}])),
        call("s", json!([click()])),
    ])
    .await;
    let api = Api {
        client: &client,
        key: "placeholder",
        fixture: Some(endpoint),
    };
    let mut run = Session::preview(driver.clone(), "123".into())
        .await
        .unwrap();
    let mut too_big = task(true);
    too_big.prompt = "ö".repeat(2001);
    assert!(run
        .advance(driver.clone(), &api, &stop, Some(too_big))
        .await
        .is_err());
    assert!(run
        .advance(driver.clone(), &api, &stop, Some(task(true)))
        .await
        .unwrap_err()
        .to_string()
        .contains("Doppelte"));
    assert_eq!(log.await.unwrap().len(), 2);
    run.pending
        .push_back(serde_json::from_value(click()).unwrap());
    run.executed = MAX_INPUTS;
    assert!(run
        .advance(driver.clone(), &api, &stop, None)
        .await
        .is_err());
    assert!(driver.0.lock().unwrap().is_empty());
}
