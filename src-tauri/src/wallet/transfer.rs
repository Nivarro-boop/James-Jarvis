//! A short-lived, in-memory HTTP response on one selected private IPv4 interface.
//! No route to the filesystem, no public service, no paths supplied by the UI.
use super::Draft;
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use if_addrs::IfAddr;
use rand::{rngs::OsRng, RngCore};
use serde::Serialize;
use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    time::timeout,
};

const LIFETIME: Duration = Duration::from_secs(180);
const MAX_HEAD: usize = 16 * 1024;
const TYPE: &str = "application/vnd.apple.pkpass";

#[derive(Serialize, Clone)]
pub(super) struct Network {
    name: String,
    ip: Ipv4Addr,
    #[serde(skip)]
    mask: Ipv4Addr,
}

impl Network {
    fn accepts(&self, address: SocketAddr) -> bool {
        let SocketAddr::V4(peer) = address else {
            return false;
        };
        let mask = u32::from(self.mask);
        (peer.ip().is_private() || (cfg!(test) && self.ip.is_loopback() && peer.ip().is_loopback()))
            && mask != 0
            && (u32::from(*peer.ip()) & mask) == (u32::from(self.ip) & mask)
    }
}

pub(super) fn networks() -> Result<Vec<Network>> {
    let mut list = Vec::new();
    for interface in
        if_addrs::get_if_addrs().context("Netzwerkadapter konnten nicht gelesen werden.")?
    {
        if interface.is_loopback() || interface.is_p2p() || !interface.is_oper_up() {
            continue;
        }
        if let IfAddr::V4(a) = interface.addr {
            if a.ip.is_private() && (1..=30).contains(&a.prefixlen) {
                list.push(Network {
                    name: interface.name,
                    ip: a.ip,
                    mask: a.netmask,
                });
            }
        }
    }
    list.sort_by_key(|net| {
        (
            !["wlan", "wi-fi", "wifi"]
                .iter()
                .any(|name| net.name.to_lowercase().contains(name)),
            net.ip,
        )
    });
    Ok(list)
}

#[derive(Serialize)]
pub struct Share {
    id: String,
    url: String,
    expires_in: u64,
}

#[derive(PartialEq, Eq, Clone, Copy, Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Preparing,
    Active,
    Downloaded,
    Expired,
    Cancelled,
    Failed,
}

struct Entry {
    id: String,
    phase: Phase,
    // Replacing or dropping the entry closes the old listener.
    _cancel: oneshot::Sender<()>,
}

#[derive(Clone, Default)]
pub struct Transfers(Arc<Mutex<Option<Entry>>>);

impl Transfers {
    pub fn status(&self, id: &str) -> Phase {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .filter(|e| e.id == id)
            .map_or(Phase::Cancelled, |e| e.phase)
    }

    pub fn cancel(&self, id: Option<&str>) {
        let mut current = self.0.lock().unwrap();
        if id.is_none() || current.as_ref().is_some_and(|e| Some(e.id.as_str()) == id) {
            *current = None;
        }
    }

    fn reserve(&self) -> (String, oneshot::Receiver<()>) {
        let (cancel, stopped) = oneshot::channel();
        let id = uuid::Uuid::new_v4().to_string();
        *self.0.lock().unwrap() = Some(Entry {
            id: id.clone(),
            phase: Phase::Preparing,
            _cancel: cancel,
        });
        (id, stopped)
    }

    fn update(&self, id: &str, phase: Phase) -> bool {
        let mut current = self.0.lock().unwrap();
        if let Some(entry) = current.as_mut().filter(|e| e.id == id) {
            entry.phase = phase;
            return true;
        }
        false
    }

    pub async fn create(&self, draft: Draft, issuer: String, ip: Ipv4Addr) -> Result<Share> {
        let draft = draft.validated()?;
        let (id, stopped) = self.reserve();
        let result = async {
            let (network, bytes) = tokio::task::spawn_blocking(move || {
                let net = networks()?.into_iter().find(|n| n.ip == ip).context(
                    "Privates Netzwerk nicht verfügbar. Bitte die Verbindung prüfen und neu laden.",
                )?;
                let data = super::issue(draft, &issuer)?;
                Ok::<_, anyhow::Error>((net, data))
            })
            .await
            .context("Wallet-Pass konnte nicht erstellt werden.")??;
            self.start(&id, stopped, network, bytes, LIFETIME).await
        }
        .await;
        if result.is_err() {
            self.cancel(Some(&id));
        }
        result
    }

    async fn start(
        &self,
        id: &str,
        stopped: oneshot::Receiver<()>,
        network: Network,
        bytes: Vec<u8>,
        lifetime: Duration,
    ) -> Result<Share> {
        let listener = TcpListener::bind((network.ip,0)).await
            .context("Freigabe im lokalen Netzwerk fehlgeschlagen. Bitte die Windows-Firewall für das private Netzwerk prüfen.")?;
        let host = listener.local_addr()?.to_string();
        let mut nonce = [0u8; 24];
        OsRng.fill_bytes(&mut nonce);
        let path = format!("/{}.pkpass", URL_SAFE_NO_PAD.encode(nonce));
        let url = format!("http://{host}{path}");
        if !self.update(id, Phase::Active) {
            bail!("Wallet-Übertragung wurde abgebrochen.");
        }
        // Only a weak reference: closing the window / dropping the owner cancels the transfer.
        let owner = Arc::downgrade(&self.0);
        let key = id.to_owned();
        tokio::spawn(async move {
            let phase = tokio::select! {
                biased;
                _ = stopped => return,
                result = timeout(lifetime,serve(listener, network, host, path, bytes)) => match result {
                    Ok(Ok(())) => Phase::Downloaded,
                    Err(_) => Phase::Expired,
                    Ok(Err(_)) => Phase::Failed,
                }
            };
            if let Some(state) = owner.upgrade() {
                Transfers(state).update(&key, phase);
            }
        });
        Ok(Share {
            id: id.to_owned(),
            url,
            expires_in: lifetime.as_secs(),
        })
    }
}

async fn serve(
    listener: TcpListener,
    network: Network,
    host: String,
    path: String,
    bytes: Vec<u8>,
) -> Result<()> {
    // Serve one client at a time. Two simultaneous valid requests cannot both win.
    loop {
        let (mut socket, peer) = listener.accept().await?;
        if !network.accepts(peer) {
            continue;
        }
        if matches!(
            timeout(
                Duration::from_secs(3),
                respond(&mut socket, &host, &path, &bytes)
            )
            .await,
            Ok(Ok(true))
        ) {
            return Ok(());
        }
    }
}

enum Request {
    Download,
    Head,
    Preview,
    Reject,
}

fn parse(head: &str, host: &str, path: &str) -> Request {
    let mut lines = head.split("\r\n");
    let mut line = lines.next().unwrap_or("").split(' ');
    let method = line.next().unwrap_or_default();
    if line.next() != Some(path) || line.next() != Some("HTTP/1.1") || line.next().is_some() {
        return Request::Reject;
    }
    let mut host_seen = false;
    let mut preview = false;
    for line in lines {
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Request::Reject;
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "host" if !host_seen && value == host => host_seen = true,
            "host" | "transfer-encoding" => return Request::Reject,
            "content-length" if value != "0" => return Request::Reject,
            "purpose" | "sec-purpose" | "x-purpose" | "x-moz" => {
                let value = value.to_ascii_lowercase();
                preview |= value.contains("prefetch") || value.contains("preview");
            }
            _ => {}
        }
    }
    if !host_seen {
        return Request::Reject;
    }
    match method {
        "HEAD" => Request::Head,
        "GET" if preview => Request::Preview,
        "GET" => Request::Download,
        _ => Request::Reject,
    }
}

async fn respond(
    socket: &mut TcpStream,
    host: &str,
    path: &str,
    bytes: &[u8],
) -> std::io::Result<bool> {
    let mut head = Vec::with_capacity(1024);
    let mut buf = [0u8; 1024];
    let request = loop {
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            return Ok(false);
        }
        head.extend_from_slice(&buf[..n]);
        if head.len() > MAX_HEAD {
            break Request::Reject;
        }
        if head.windows(4).any(|s| s == b"\r\n\r\n") {
            break std::str::from_utf8(&head)
                .map(|s| parse(s, host, path))
                .unwrap_or(Request::Reject);
        }
    };
    let headers = match request {
        Request::Download | Request::Head => format!(
            "200 OK\r\nContent-Type: {TYPE}\r\nContent-Disposition: inline; filename=\"James.pkpass\"\r\nContent-Length: {}",bytes.len()),
        Request::Preview => "204 No Content\r\nContent-Length: 0".into(),
        Request::Reject => "404 Not Found\r\nContent-Length: 0".into(),
    };
    let response = format!("HTTP/1.1 {headers}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n");
    socket.write_all(response.as_bytes()).await?;
    if matches!(request, Request::Download) {
        socket.write_all(bytes).await?;
        // Never allow a second download just because the peer closed first.
        let _ = socket.shutdown().await;
        return Ok(true);
    }
    socket.shutdown().await?;
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::Client;

    async fn start(transfers: &Transfers, lifetime: Duration) -> Share {
        let (id, stopped) = transfers.reserve();
        let net = Network {
            name: "test".into(),
            ip: Ipv4Addr::LOCALHOST,
            mask: Ipv4Addr::new(255, 255, 255, 0),
        };
        transfers
            .start(&id, stopped, net, b"pass bytes".to_vec(), lifetime)
            .await
            .unwrap()
    }

    fn client() -> Client {
        Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap()
    }

    #[test]
    fn restricts_downloads_to_the_selected_private_subnet() {
        let net = Network {
            name: "test".into(),
            ip: Ipv4Addr::new(192, 168, 10, 5),
            mask: Ipv4Addr::new(255, 255, 255, 0),
        };
        assert!(net.accepts("192.168.10.17:4455".parse().unwrap()));
        for addr in [
            "192.168.11.17:45",
            "203.0.113.1:42",
            "127.0.0.1:80",
            "[::1]:81",
        ] {
            assert!(!net.accepts(addr.parse().unwrap()));
        }
        for head in [
            "GET /abc HTTP/1.1\r\nHost: test\r\nHost: test",
            "GET /abc HTTP/1.1\r\nHost: invalid",
            "GET /abc HTTP/1.1",
            "GET /abc?extra HTTP/1.1\r\nHost: test",
            "GET /abc HTTP/1.1\r\nHost: test\r\nTransfer-Encoding: chunked",
            "POST /abc HTTP/1.1\r\nHost: test",
        ] {
            assert!(matches!(parse(head, "test", "/abc"), Request::Reject));
        }
    }

    #[tokio::test]
    async fn scanner_preview_and_wrong_urls_do_not_consume_the_only_download() {
        let transfers = Transfers::default();
        let share = start(&transfers, LIFETIME).await;
        let client = client();
        assert_eq!(share.expires_in, 180);
        assert!(share.url.ends_with(".pkpass"));
        assert!(!share.url.contains(&share.id));
        assert_eq!(
            client
                .get(format!("{}x", share.url))
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
        assert_eq!(
            client
                .get(&share.url)
                .header("host", "evil.example")
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
        assert_eq!(
            client
                .get(&share.url)
                .header("Sec-Purpose", "prefetch")
                .send()
                .await
                .unwrap()
                .status(),
            204
        );
        let head = client.head(&share.url).send().await.unwrap();
        assert_eq!(head.status(), 200);
        assert_eq!(head.headers()["content-type"], TYPE);
        assert!(head.bytes().await.unwrap().is_empty());
        assert_eq!(transfers.status(&share.id), Phase::Active);
        let downloaded = client.get(&share.url).send().await.unwrap();
        assert_eq!(downloaded.headers()["content-type"], TYPE);
        assert_eq!(downloaded.headers()["cache-control"], "no-store");
        assert!(downloaded.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .contains(".pkpass"));
        assert_eq!(downloaded.bytes().await.unwrap().as_ref(), b"pass bytes");
        assert_eq!(transfers.status(&share.id), Phase::Downloaded);
        assert!(client.get(&share.url).send().await.is_err());
    }

    #[tokio::test]
    async fn simultaneous_scans_only_receive_one_copy() {
        let transfers = Transfers::default();
        let share = start(&transfers, LIFETIME).await;
        let client = client();
        let fetch = || async {
            client
                .get(&share.url)
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
        };
        let (a, b) = tokio::join!(fetch(), fetch());
        assert_ne!(a, b);
    }

    #[tokio::test]
    async fn stale_cancel_never_stops_a_new_link_and_expiry_closes_the_socket() {
        let transfers = Transfers::default();
        let a = start(&transfers, LIFETIME).await;
        let b = start(&transfers, LIFETIME).await;
        assert_ne!(a.url, b.url);
        transfers.cancel(Some(&a.id));
        assert_eq!(transfers.status(&b.id), Phase::Active);
        assert!(client().get(&a.url).send().await.is_err());
        transfers.cancel(None);
        assert!(client().get(&b.url).send().await.is_err());
        assert_eq!(transfers.status(&b.id), Phase::Cancelled);
        let c = start(&transfers, Duration::from_millis(15)).await;
        timeout(Duration::from_secs(2), async {
            while transfers.status(&c.id) == Phase::Active {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(transfers.status(&c.id), Phase::Expired);
        assert!(client().get(&c.url).send().await.is_err());
    }
}
