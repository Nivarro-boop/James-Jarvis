use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use std::{
    io::{self, Cursor},
    net::{Ipv4Addr, UdpSocket},
    sync::Mutex,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
    time::timeout,
};

static SHARE: Mutex<Option<(String, JoinHandle<()>)>> = Mutex::new(None);
const TTL: Duration = Duration::from_secs(120);
const LANDING: &[u8] = br#"<!doctype html><html lang="de"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>James | Ticket</title><style>body{background:#121523;color:white;font:18px system-ui;margin:12vh 8vw}a{display:block;background:white;color:black;border-radius:14px;padding:18px;text-decoration:none;text-align:center;font-weight:600}</style><h1>Dein Ticket</h1><p>In Safari &ouml;ffnen. Pr&uuml;fe den Pass und tippe auf Hinzuf&uuml;gen.</p><a href="ticket.pkpass">In Apple Wallet &ouml;ffnen</a></html>"#;

// Nur den Aufbau prüfen. Die Signatur prüft Wallet am unveränderten Original.
pub(super) fn pass_bundle(data: &[u8]) -> bool {
    if data.len() > 20 * 1024 * 1024 {
        return false;
    }
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(data)) else {
        return false;
    };
    ["pass.json", "manifest.json", "signature"]
        .iter()
        .all(|name| {
            zip.by_name(name)
                .is_ok_and(|entry| entry.is_file() && entry.size() > 0)
        })
}

pub(super) fn local_ip() -> io::Result<Ipv4Addr> {
    // UDP-Routenwahl ohne Senden von Daten.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect(("192.0.2.1", 80))?;
    match socket.local_addr()?.ip() {
        std::net::IpAddr::V4(ip) if ip.is_private() => Ok(ip),
        _ => Err(io::Error::other("Kein privates IPv4-Netz")),
    }
}

async fn respond(mut socket: TcpStream, path: &str, data: &[u8]) -> io::Result<bool> {
    let mut buf = [0; 8192];
    let mut used = 0;
    while !buf[..used].windows(4).any(|s| s == b"\r\n\r\n") {
        let n = socket.read(&mut buf[used..]).await?;
        if n == 0 {
            return Ok(false);
        }
        used += n;
    }
    let line = std::str::from_utf8(&buf[..used])
        .unwrap_or_default()
        .lines()
        .next()
        .unwrap_or_default();
    let mut req = line.split_ascii_whitespace();
    let method = req.next().unwrap_or_default();
    let target = req.next().unwrap_or_default();
    let pass = target == format!("{path}ticket.pkpass");
    if !matches!(method, "GET" | "HEAD") || !(target == path || pass) {
        socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
            .await?;
        return Ok(false);
    }
    let (mime, body) = if pass {
        ("application/vnd.apple.pkpass", data)
    } else {
        ("text/html; charset=utf-8", LANDING)
    };
    let headers = format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n",body.len());
    socket.write_all(headers.as_bytes()).await?;
    if method == "GET" {
        socket.write_all(body).await?;
    }
    socket.shutdown().await?;
    Ok(pass && method == "GET")
}

async fn serve(listener: TcpListener, path: String, data: Vec<u8>) {
    while let Ok((socket, peer)) = listener.accept().await {
        if !(peer.ip().is_loopback()
            || matches!(peer.ip(), std::net::IpAddr::V4(ip) if ip.is_private()))
        {
            continue;
        }
        if matches!(
            timeout(Duration::from_secs(8), respond(socket, &path, &data)).await,
            Ok(Ok(true))
        ) {
            break;
        }
    }
}

#[tauri::command]
pub async fn wallet_start(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("Keine Passdatei.".into());
    };
    if !pass_bundle(data) {
        return Err("Bitte die originale .pkpass-Datei vom Anbieter auswählen.".into());
    }
    let ip = local_ip().map_err(|_| {
        "Kein privates Netzwerk gefunden. Verbinde PC und iPhone mit demselben WLAN."
    })?;
    let listener = TcpListener::bind((ip, 0))
        .await
        .map_err(|_| "Lokale Freigabe nicht möglich.")?;
    let mut secret = [0u8; 24];
    OsRng.fill_bytes(&mut secret);
    let path = format!("/{}/", URL_SAFE_NO_PAD.encode(secret));
    let url = format!(
        "http://{}{path}",
        listener
            .local_addr()
            .map_err(|_| "Keine Netzwerkadresse.")?
    );
    let data = data.clone();
    let task = crate::runtime::spawn(async move {
        let _ = timeout(TTL, serve(listener, path, data)).await;
    });
    if let Some((_, old)) = SHARE.lock().unwrap().replace((url.clone(), task)) {
        old.abort();
    }
    Ok(url)
}

#[tauri::command]
pub fn wallet_active(url: String, stop: bool) -> bool {
    let mut share = SHARE.lock().unwrap();
    if let Some((current, task)) = share.as_ref() {
        if current == &url {
            if !stop && !task.is_finished() {
                return true;
            }
            task.abort();
            *share = None;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_pass_manifest_and_signature_entries() {
        use std::io::Write;
        for signed in [false, true] {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            let mut entries = vec!["pass.json", "manifest.json"];
            if signed {
                entries.push("signature");
            }
            for entry in entries {
                writer
                    .start_file(
                        entry,
                        zip::write::SimpleFileOptions::default()
                            .compression_method(zip::CompressionMethod::Stored),
                    )
                    .unwrap();
                writer.write_all(b"fixture").unwrap();
            }
            assert_eq!(pass_bundle(&writer.finish().unwrap().into_inner()), signed);
        }
    }
    #[tokio::test]
    async fn pass_is_available_once_after_preview() {
        assert!(!pass_bundle(b"%PDF-1.0"));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(serve(listener, "/secret/".into(), b"original".to_vec()));
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        assert_eq!(
            http.get(format!("{base}/bad/"))
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
        assert!(http
            .get(format!("{base}/secret/"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
            .contains("ticket.pkpass"));
        let url = format!("{base}/secret/ticket.pkpass");
        assert_eq!(http.head(&url).send().await.unwrap().status(), 200);
        let pass = http.get(&url).send().await.unwrap();
        assert_eq!(
            pass.headers()["content-type"],
            "application/vnd.apple.pkpass"
        );
        assert_eq!(pass.bytes().await.unwrap().as_ref(), b"original");
        timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        assert!(http.get(&url).send().await.is_err());
    }
}
