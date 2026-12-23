use super::*;

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
const TO: &str = "phone@example.org";

fn setup(api: String) -> (Worker, Watch) {
    let secrets = Arc::new(Secrets::memory());
    secrets.set(phone_mail::KEY, TO).unwrap();
    secrets.set("google_session", "mock").unwrap();
    assert!(Watch::load(&secrets).is_none());
    let w = Watch {
        binding: binding(&secrets, TO).unwrap(),
        since: 1000,
        ..Watch::default()
    };
    w.save(&secrets).unwrap();
    let mut settings = Settings::default();
    settings.tool_permissions.google_write = true;
    (
        Worker {
            settings: Arc::new(Mutex::new(settings)),
            secrets,
            lock: Arc::new(AsyncMutex::new(())),
            http: reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(3))
                .build()
                .unwrap(),
            api,
        },
        w,
    )
}

#[test]
fn permission_account_address_or_opt_out_stop_delivery() {
    let (worker, w) = setup(String::new());
    assert!(worker.active(&w, TO));
    assert!(!worker.active(&w, "other@example.org"));
    worker.settings.lock().unwrap().tool_permissions.google_read = false;
    assert!(!worker.active(&w, TO));
    worker.settings.lock().unwrap().tool_permissions.google_read = true;
    worker.secrets.set("google_session", "other").unwrap();
    assert!(!worker.active(&w, TO));
    worker.secrets.set("google_session", "mock").unwrap();
    disable(&worker.secrets).unwrap();
    assert!(!worker.active(&w, TO));
}

#[test]
fn delivery_needs_both_google_permissions() {
    assert!(can_deliver(&[Access::Gmail, Access::Send]));
    for granted in [&[][..], &[Access::Gmail], &[Access::Send, Access::Events]] {
        assert!(!can_deliver(granted));
    }
}

#[test]
fn ignores_history_sent_messages_spam_and_loops() {
    let mut msg = json!({"internalDate":"1000","labelIds":["INBOX"],"payload":{}});
    assert_eq!(incoming(&msg, 1000, 2000), Some(1000));
    assert_eq!(incoming(&msg, 1001, 2000), None);
    assert_eq!(incoming(&msg, 100, 999), None);
    for label in ["SENT", "DRAFT", "SPAM", "TRASH"] {
        msg["labelIds"] = json!([label]);
        assert_eq!(incoming(&msg, 1000, 2000), None);
    }
    msg["labelIds"] = json!(["INBOX"]);
    for (name, value) in [("X-James-Ticket", "1"), ("subject", "James - Dein Ticket")] {
        msg["payload"]["headers"] = json!([{"name":name,"value":value}]);
        assert_eq!(incoming(&msg, 1000, 2000), None);
    }
}

#[test]
fn only_ticket_parts_of_matching_type() {
    let msg = json!({"parts":[{"parts":[
        {"filename":"Boarding_Pass.PDF","body":{"size":9}},
        {"filename":"Ticket-Rechnung.pdf","body":{"size":4}},
        {"filename":"ticket.png.exe","body":{"size":1}},
        {"filename":"logo_ticket.png","body":{"size":1}},
        {"filename":"Ticket.pdf","body":{"size":LIMIT+1}},
        {"filename":"Steuern.pdf","body":{"size":22}},
        {"filename":"E-Ticket.png","body":{"size":12}},
        {"mimeType":"message/rfc822","parts":[{"filename":"ticket.pdf","body":{"size":2}}]}
    ]}]});
    let mut out = vec![];
    candidates(&msg, "deinticket", &mut out);
    assert_eq!(
        out.iter().map(|(_, e)| *e).collect::<Vec<_>>(),
        ["pdf", "png"]
    );
    out.clear();
    candidates(&msg, "supportticket", &mut out);
    assert!(out.is_empty());
    assert!(decode(&json!({"data":URL_SAFE_NO_PAD.encode(b"MZ")}), "pdf").is_none());
}

#[test]
fn booking_confirmation_requires_a_ticket_filename() {
    let part = json!({"parts":[
        {"filename":"Fahrkarte-23.pdf","body":{"size":32}},
        {"filename":"Bestellnummer-23.pdf","body":{"size":32}},
        {"filename":"Rechnung.pdf","body":{"size":32}}
    ]});
    let mut found = vec![];
    candidates(&part, &compact("Ihre Buchungsbestätigung"), &mut found);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].1, "pdf");
}

#[test]
fn wallet_event_and_boarding_pass_but_no_loyalty_card() {
    use std::io::Write;
    for (key, valid) in [
        ("eventTicket", true),
        ("boardingPass", true),
        ("storeCard", false),
    ] {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["pass.json", "manifest.json", "signature"] {
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer
                .write_all(json!({(key):{}}).to_string().as_bytes())
                .unwrap();
        }
        let bytes = writer.finish().unwrap().into_inner();
        let body = json!({"data":URL_SAFE_NO_PAD.encode(&bytes)});
        assert_eq!(decode(&body, "pkpass").is_some(), valid);
    }
}

async fn exchange(listener: &TcpListener, path: &str, status: u16, response: Value) -> String {
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let n = socket.read(&mut chunk).await.unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&chunk[..n]);
        if let Some((headers, body)) = std::str::from_utf8(&bytes).unwrap().split_once("\r\n\r\n") {
            let len = headers
                .lines()
                .find_map(|s| {
                    s.to_lowercase()
                        .strip_prefix("content-length: ")
                        .map(|s| s.parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if body.len() >= len {
                break;
            }
        }
    }
    let request = String::from_utf8(bytes).unwrap();
    assert!(request.starts_with(path));
    let body = response.to_string();
    socket
        .write_all(
            format!(
                "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    request
}

#[tokio::test]
async fn nested_gmail_delivery_and_dedup_after_restart() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (worker, mut w) = setup(format!(
        "http://{}/messages",
        listener.local_addr().unwrap()
    ));
    let server = tokio::spawn(async move {
        let msg = json!({"internalDate":"1100","labelIds":["INBOX"],"payload":{
                "headers":[{"name":"Subject","value":"Deine Tickets"},{"name":"To","value":"other@example.org"}],
                "parts":[{"filename":"Ticket.pdf","body":{"attachmentId":"att","size":8}},
                {"filename":"Rechnung.pdf","body":{"size":42,"attachmentId":"bill"}}]}});
        let body = json!({"data":URL_SAFE_NO_PAD.encode(b"%PDF-1.6")});
        exchange(
            &listener,
            "GET /messages?",
            200,
            json!({"messages":[{"id":"a"}]}),
        )
        .await;
        exchange(&listener, "GET /messages/a?", 200, msg.clone()).await;
        exchange(
            &listener,
            "GET /messages/a/attachments/att",
            200,
            body.clone(),
        )
        .await;
        let post = exchange(&listener, "POST /messages/send ", 200, json!({"id":"sent"})).await;
        let raw: Value = serde_json::from_str(post.split_once("\r\n\r\n").unwrap().1).unwrap();
        let mail = String::from_utf8(
            URL_SAFE_NO_PAD
                .decode(raw["raw"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(mail.starts_with("To: phone@example.org\r\n"));
        assert!(mail.contains("X-James-Ticket: 1"));
        assert!(!mail.contains("other@example.org"));
        exchange(
            &listener,
            "GET /messages?",
            200,
            json!({"messages":[{"id":"a"}],"nextPageToken":"next"}),
        )
        .await;
        let next = exchange(
            &listener,
            "GET /messages?",
            200,
            json!({"messages":[{"id":"b"}]}),
        )
        .await;
        assert!(next.contains("pageToken=next"));
        exchange(&listener, "GET /messages/b?", 200, msg).await;
        exchange(&listener, "GET /messages/b/attachments/att", 200, body).await;
    });
    worker.scan(&mut w, TO, "fake", 1200).await.unwrap();
    w.save(&worker.secrets).unwrap();
    let mut restarted = Watch::load(&worker.secrets).unwrap();
    worker.scan(&mut restarted, TO, "fake", 1300).await.unwrap();
    server.await.unwrap();
    assert_eq!((restarted.sent, restarted.uncertain), (1, 0));
}

#[tokio::test]
async fn retry_rate_limit_but_never_retry_uncertain_delivery() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (worker, mut w) = setup(format!(
        "http://{}/messages",
        listener.local_addr().unwrap()
    ));
    let server = tokio::spawn(async move {
        for status in [429, 503] {
            exchange(&listener, "POST /messages/send ", status, json!({})).await;
        }
    });
    assert!(worker
        .deliver(&mut w, TO, "fake", "pdf", b"%PDF-1.6")
        .await
        .is_err());
    assert!(w.files.is_empty());
    worker
        .deliver(&mut w, TO, "fake", "pdf", b"%PDF-1.6")
        .await
        .unwrap();
    server.await.unwrap();
    let mut restarted = Watch::load(&worker.secrets).unwrap();
    worker
        .deliver(&mut restarted, TO, "fake", "pdf", b"%PDF-1.6")
        .await
        .unwrap();
    assert_eq!((restarted.sent, restarted.uncertain), (0, 1));
}
