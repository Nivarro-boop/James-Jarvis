//! Bound decoded response bodies too, not just Content-Length (gzip/chunked).
use crate::security::MAX_RESPONSE_BYTES;
use async_trait::async_trait;
use serde_json::Value;

#[async_trait]
pub trait ResponseExt {
    async fn bounded_json(self) -> anyhow::Result<Value>;
    /// Raw body (e.g. audio), with the same size limit.
    async fn bounded_bytes(self) -> anyhow::Result<Vec<u8>>;
}

#[async_trait]
impl ResponseExt for reqwest::Response {
    async fn bounded_json(mut self) -> anyhow::Result<Value> {
        if self
            .content_length()
            .is_some_and(|size| size > MAX_RESPONSE_BYTES as u64)
        {
            anyhow::bail!("Netzwerkantwort überschreitet die Größenbegrenzung.");
        }
        let mut body = Vec::new();
        while let Some(chunk) = self.chunk().await? {
            if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                anyhow::bail!("Netzwerkantwort überschreitet die Größenbegrenzung.");
            }
            body.extend_from_slice(&chunk);
        }
        // Do not echo response bodies, which may contain credentials or mail.
        serde_json::from_slice(&body)
            .map_err(|_| anyhow::anyhow!("Dienst lieferte keine gültige JSON-Antwort."))
    }

    async fn bounded_bytes(mut self) -> anyhow::Result<Vec<u8>> {
        if self
            .content_length()
            .is_some_and(|size| size > MAX_RESPONSE_BYTES as u64)
        {
            anyhow::bail!("Netzwerkantwort überschreitet die Größenbegrenzung.");
        }
        let mut body = Vec::new();
        while let Some(chunk) = self.chunk().await? {
            if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                anyhow::bail!("Netzwerkantwort überschreitet die Größenbegrenzung.");
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn response(headers: &str, body: &[u8]) -> reqwest::Response {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let data = [headers.as_bytes(), body].concat();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let _ = socket.read(&mut request).await;
            let _ = socket.write_all(&data).await;
        });
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{address}/"))
            .send()
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn accepts_json_but_rejects_advertised_and_streamed_oversize() {
        let good = response(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n",
            b"{}",
        )
        .await;
        assert_eq!(good.bounded_json().await.unwrap(), serde_json::json!({}));
        let declared = response(
            "HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\nConnection: close\r\n\r\n",
            b"{}",
        )
        .await;
        assert!(declared
            .bounded_json()
            .await
            .unwrap_err()
            .to_string()
            .contains("Größenbegrenzung"));
        let streamed = response(
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n",
            &vec![b' '; MAX_RESPONSE_BYTES + 1],
        )
        .await;
        assert!(streamed
            .bounded_json()
            .await
            .unwrap_err()
            .to_string()
            .contains("Größenbegrenzung"));
    }
}
