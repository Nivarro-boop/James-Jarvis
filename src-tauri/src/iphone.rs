use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use serde_json::{json, Value};
use std::{
    io,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
    time::timeout,
};

const PAGE: &str = include_str!("iphone.html");
const LIFE: Duration = Duration::from_secs(600);
static CURRENT: Mutex<Option<Session>> = Mutex::new(None);

struct Ticket {
    data: Vec<u8>,
    kind: &'static str,
    id: String,
}
struct Session {
    path: String,
    task: JoinHandle<()>,
    start: Instant,
    seen: Instant,
    device: String,
    name: String,
    ticket: Option<Ticket>,
    delivered: bool,
}

fn token() -> String {
    let mut bytes = [0u8; 24];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub(super) fn kind(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"%PDF-") {
        Some("pdf")
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if data.starts_with(&[255, 216, 255]) {
        Some("jpg")
    } else if data.starts_with(b"GIF89a") || data.starts_with(b"GIF87a") {
        Some("gif")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else if data.get(4..12) == Some(b"ftypheic") {
        Some("heic")
    } else if crate::apple_wallet::pass_bundle(data) {
        Some("pkpass")
    } else {
        None
    }
}

pub(super) fn content_type(ext: &str) -> &'static str {
    match ext {
        "pkpass" => "application/vnd.apple.pkpass",
        "pdf" => "application/pdf",
        "jpg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        _ => "application/octet-stream",
    }
}

#[tauri::command]
pub async fn phone_pair(name: String) -> Result<Value, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err("Bitte den iPhone-Namen eingeben.".into());
    }
    let ip = crate::apple_wallet::local_ip().map_err(|_| "Kein privates WLAN gefunden.")?;
    let listener = TcpListener::bind((ip, 0))
        .await
        .map_err(|_| "Verbindung nicht möglich.")?;
    let path = format!("/{}/", token());
    let url = format!(
        "http://{}{path}",
        listener
            .local_addr()
            .map_err(|_| "Keine Netzwerkadresse.")?
    );
    let id = path.clone();
    let task = crate::runtime::spawn(async move {
        let _ = timeout(LIFE, async {
            while let Ok((socket, peer)) = listener.accept().await {
                if !matches!(peer.ip(),std::net::IpAddr::V4(ip) if ip.is_private()) {
                    continue;
                }
                let _ = timeout(Duration::from_secs(10), respond(socket, &id)).await;
            }
        })
        .await;
        let mut current = CURRENT.lock().unwrap();
        if current.as_ref().is_some_and(|s| s.path == id) {
            *current = None;
        }
    });
    let start = Instant::now();
    if let Some(old) = CURRENT.lock().unwrap().replace(Session {
        path,
        task,
        start,
        seen: start,
        device: String::new(),
        name: name.into(),
        ticket: None,
        delivered: false,
    }) {
        old.task.abort();
    }
    Ok(json!({"url":url}))
}

#[tauri::command]
pub fn phone_status(stop: bool) -> Value {
    let mut session = CURRENT.lock().unwrap();
    if stop {
        if let Some(old) = session.take() {
            old.task.abort();
        }
    }
    let Some(s) = session.as_ref() else {
        return Value::Null;
    };
    json!({"id":s.path,"name":s.name,"connected":!s.device.is_empty() && s.seen.elapsed().as_secs()<8,
        "code":s.device.get(..6),"pending":s.ticket.is_some(),"delivered":s.delivered,
        "seconds":LIFE.saturating_sub(s.start.elapsed()).as_secs()})
}

#[tauri::command]
pub fn phone_send(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("Keine Datei.".into());
    };
    if data.is_empty() || data.len() > 20 * 1024 * 1024 {
        return Err("Datei muss zwischen 1 Byte und 20 MB groß sein.".into());
    }
    let ext = kind(data).ok_or("Bitte PDF, Bild oder Originalpass wählen.")?;
    let mut current = CURRENT.lock().unwrap();
    let session = current.as_mut().ok_or("Bitte das iPhone verbinden.")?;
    if request
        .headers()
        .get("x-james-session")
        .and_then(|v| v.to_str().ok())
        != Some(session.path.as_str())
        || session.device.is_empty()
        || session.seen.elapsed().as_secs() >= 8
        || session.start.elapsed() >= LIFE
    {
        return Err("Bitte die Verbindung und den Code prüfen.".into());
    }
    if session.ticket.is_some() {
        return Err("Ein Ticket wartet noch auf Annahme.".into());
    }
    session.ticket = Some(Ticket {
        data: data.clone(),
        kind: ext,
        id: token(),
    });
    session.delivered = false;
    Ok(())
}

fn route(path: &str, target: &str) -> Option<(&'static str, Vec<u8>, Option<String>)> {
    let suffix = target.strip_prefix(path)?;
    if suffix.is_empty() {
        return Some(("text/html; charset=utf-8", PAGE.as_bytes().to_vec(), None));
    }
    let (device, action) = suffix.split_once('/')?;
    if device.len() != 48 || !device.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut state = CURRENT.lock().unwrap();
    let s = state.as_mut()?;
    if s.path != path || s.start.elapsed() >= LIFE {
        return None;
    }
    if s.device.is_empty() && action == "status" {
        s.device = device.into();
    }
    if s.device != device {
        return None;
    }
    s.seen = Instant::now();
    if action == "status" {
        let ticket = s.ticket.as_ref().map(|t| format!("{}.{}", t.id, t.kind));
        let body = json!({"name":s.name,"ticket":ticket});
        return Some(("application/json", body.to_string().into_bytes(), None));
    }
    let ticket = s.ticket.as_ref()?;
    if action != format!("{}.{}", ticket.id, ticket.kind) {
        return None;
    }
    Some((
        content_type(ticket.kind),
        ticket.data.clone(),
        Some(ticket.id.clone()),
    ))
}

async fn respond(mut socket: TcpStream, path: &str) -> io::Result<()> {
    let mut buf = [0; 8192];
    let mut n = 0;
    while !buf[..n].windows(4).any(|s| s == b"\r\n\r\n") {
        let read = socket.read(&mut buf[n..]).await?;
        if read == 0 {
            return Ok(());
        }
        n += read;
    }
    let mut line = std::str::from_utf8(&buf[..n])
        .unwrap_or_default()
        .lines()
        .next()
        .unwrap_or_default()
        .split_ascii_whitespace();
    let method = line.next().unwrap_or_default();
    let target = line.next().unwrap_or_default();
    let Some((mime, body, delivery)) = matches!(method, "HEAD" | "GET")
        .then(|| route(path, target))
        .flatten()
    else {
        return socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
            .await;
    };
    let headers=format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n",body.len());
    socket.write_all(headers.as_bytes()).await?;
    if method == "HEAD" {
        return Ok(());
    }
    socket.write_all(&body).await?;
    socket.shutdown().await?;
    if let Some(id) = delivery {
        if let Some(s) = CURRENT.lock().unwrap().as_mut() {
            if s.ticket.as_ref().is_some_and(|t| t.id == id) {
                s.ticket = None;
                s.delivered = true;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn only_paired_browser_can_collect_ticket_once() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/secret/", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                respond(socket, "/secret/").await.unwrap();
            }
        });
        let start = Instant::now();
        *CURRENT.lock().unwrap() = Some(Session {
            path: "/secret/".into(),
            task,
            start,
            seen: start,
            device: String::new(),
            name: "Max iPhone".into(),
            ticket: None,
            delivered: false,
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let first = format!("{base}{}/", "a".repeat(48));
        let other = format!("{base}{}/", "b".repeat(48));
        let body = client
            .get(format!("{first}status"))
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(body["name"], "Max iPhone");
        CURRENT.lock().unwrap().as_mut().unwrap().ticket = Some(Ticket {
            data: b"%PDF-1".to_vec(),
            kind: "pdf",
            id: "123".into(),
        });
        assert_eq!(
            client
                .get(format!("{other}123.pdf"))
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
        let response = client.get(format!("{first}123.pdf")).send().await.unwrap();
        assert_eq!(response.headers()["content-type"], "application/pdf");
        assert_eq!(response.bytes().await.unwrap().as_ref(), b"%PDF-1");
        assert_eq!(
            client
                .get(format!("{first}123.pdf"))
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
        assert_eq!(phone_status(false)["delivered"], true);
        assert_eq!(phone_status(true), Value::Null);
    }
    #[test]
    fn ticket_formats() {
        assert_eq!(kind(b"%PDF-1.6"), Some("pdf"));
        assert_eq!(kind(b"\x89PNG\r\n\x1a\n"), Some("png"));
        assert_eq!(kind(b"<html>"), None);
        assert!(route("/secret/", "/other/").is_none());
    }
}
