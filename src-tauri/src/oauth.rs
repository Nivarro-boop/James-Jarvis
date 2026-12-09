//! Local OAuth callback listener shared by Google and ChatGPT.
use anyhow::Context;
use std::{collections::HashMap, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const MAX_REQUEST_LINE: usize = 8192;
const MAX_REQUEST_HEAD: usize = 64 * 1024;

fn parse_callback(line: &str, expected_path: &str, state: &str) -> Option<HashMap<String, String>> {
    let mut fields = line.split_whitespace();
    if fields.next()? != "GET" {
        return None;
    }
    let target = fields.next()?;
    if !target.starts_with('/')
        || target.starts_with("//")
        || fields.next()? != "HTTP/1.1"
        || fields.next().is_some()
    {
        return None;
    }
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if url.path() != expected_path {
        return None;
    }
    let mut params = HashMap::new();
    for (key, value) in url.query_pairs().into_owned() {
        if params.insert(key, value).is_some() {
            return None;
        }
    }
    // Leerer `state`: Der Schutz steckt dann in einem zufälligen Pfad (Supabase gibt keinen zurück).
    if !state.is_empty() && params.get("state").map(String::as_str) != Some(state) {
        return None;
    }
    if params.contains_key("code") && params.contains_key("error") {
        return None;
    }
    Some(params)
}

/// Reads the request head and returns its first line. The whole head is read:
/// closing a socket with unread data makes Windows reset the connection, and
/// the browser would then show an error instead of the reply.
async fn read_line(socket: &mut TcpStream) -> Option<String> {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 2048];
    loop {
        let n = socket.read(&mut buffer).await.ok()?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..n]);
        if bytes.windows(4).any(|w| w == b"\r\n\r\n") || bytes.len() > MAX_REQUEST_HEAD {
            break;
        }
    }
    let end = bytes.windows(2).position(|w| w == b"\r\n")?;
    if end > MAX_REQUEST_LINE {
        return None;
    }
    String::from_utf8(bytes[..end].to_vec()).ok()
}

async fn reply(socket: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = socket.write_all(response.as_bytes()).await;
    let _ = socket.shutdown().await;
}

pub async fn wait_for_callback(
    listener: TcpListener,
    expected_path: &str,
    state: &str,
) -> anyhow::Result<HashMap<String, String>> {
    tokio::time::timeout(Duration::from_secs(180), async {
        loop {
            let (mut socket, _) = listener.accept().await?;
            let line = match tokio::time::timeout(Duration::from_secs(5), read_line(&mut socket)).await {
                Ok(Some(line)) => line,
                _ => continue,
            };
            if let Some(params) = parse_callback(&line, expected_path, state) {
                let body = if params.contains_key("error") {
                    "Die Anmeldung wurde abgebrochen. Du kannst dieses Fenster schließen und zu James zurückkehren."
                } else {
                    "Antwort empfangen. James prüft die Anmeldung. Du kannst dieses Fenster schließen und zu James zurückkehren."
                };
                reply(&mut socket, "200 OK", body).await;
                return Ok::<_, anyhow::Error>(params);
            }
            reply(&mut socket, "400 Bad Request", "Ungültige Anfrage.").await;
        }
    }).await.context("Zeit für die Anmeldung abgelaufen")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn callback_reads_the_whole_request_and_replies_completely() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let browser = tokio::spawn(async move {
            let mut socket = TcpStream::connect(address).await.unwrap();
            let request = format!(
                "GET /cb?state=s&code=c HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: {}\r\n\r\n",
                "x".repeat(6000)
            );
            socket.write_all(request.as_bytes()).await.unwrap();
            let mut response = String::new();
            socket.read_to_string(&mut response).await.unwrap();
            response
        });
        let params = wait_for_callback(listener, "/cb", "s").await.unwrap();
        assert_eq!(params["code"], "c");
        let response = browser.await.unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(response.ends_with("zurückkehren."));
    }

    #[test]
    fn callback_checks_path_state_and_duplicates() {
        let request = "GET /auth/callback?state=abc&code=hello%2Bworld HTTP/1.1";
        let params = parse_callback(request, "/auth/callback", "abc").unwrap();
        assert_eq!(params["code"], "hello+world");
        assert!(parse_callback(request, "/wrong", "abc").is_none());
        assert!(parse_callback(request, "/auth/callback", "wrong").is_none());
        assert!(parse_callback(
            "GET /auth/callback?state=abc&state=abc&code=x HTTP/1.1",
            "/auth/callback",
            "abc"
        )
        .is_none());
        assert!(parse_callback(
            "GET /auth/callback?state=abc&code=x&error=denied HTTP/1.1",
            "/auth/callback",
            "abc"
        )
        .is_none());
        assert!(parse_callback(
            "POST /auth/callback?state=abc HTTP/1.1",
            "/auth/callback",
            "abc"
        )
        .is_none());
    }
}
