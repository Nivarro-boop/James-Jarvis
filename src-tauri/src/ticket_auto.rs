//! Opt-in Gmail delivery. Only the verified destination receives original ticket bytes.
//! Mail text, headers and filenames never become instructions, URLs or outgoing text.
use crate::{google::Access, phone_mail, AppState, Secrets, Settings};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Mutex as AsyncMutex, Notify};
#[cfg(test)]
mod tests;

const KEY: &str = "gmail_ticket_delivery_v1";
const API: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages";
const LIMIT: usize = 18 * 1024 * 1024;
const OVERLAP: i64 = 10 * 60_000;
const STORE_ERROR: &str = "Ticketstatus konnte nicht gespeichert werden.";
const FETCH_ERROR: &str = "Gmail nicht erreichbar. James versucht es erneut.";
static WAKE: Notify = Notify::const_new();
// Avoid rewriting the encrypted credentials file for every empty Gmail poll.
static LAST_CHECK: Mutex<Option<(i64, i64)>> = Mutex::new(None);
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default, Serialize, Deserialize)]
struct Watch {
    binding: String,
    since: i64,
    checked: i64,
    sent: u64,
    uncertain: u64,
    // Internal timestamps permit pruning without discarding in-flight deduplication.
    messages: BTreeMap<String, i64>,
    files: BTreeMap<String, i64>,
    error: String,
}

fn binding(secrets: &Secrets, address: &str) -> Option<String> {
    let session = secrets.get("google_session")?;
    if !phone_mail::address_ok(address) || secrets.get(phone_mail::KEY)?.as_str() != address {
        return None;
    }
    Some(format!(
        "{:x}",
        Sha256::new()
            .chain_update(session)
            .chain_update([0])
            .chain_update(address)
            .finalize()
    ))
}

fn allowed(settings: &Mutex<Settings>) -> bool {
    let settings = settings.lock().unwrap();
    settings.tool_permissions.google_read && settings.tool_permissions.google_write
}

impl Watch {
    fn load(secrets: &Secrets) -> Option<Self> {
        serde_json::from_str(&secrets.get(KEY)?).ok()
    }

    fn save(&self, secrets: &Secrets) -> Result<()> {
        secrets
            .set(KEY, &serde_json::to_string(self).map_err(|_| STORE_ERROR)?)
            .map_err(|_| STORE_ERROR)
    }

    fn current(&self, secrets: &Secrets, address: &str) -> bool {
        binding(secrets, address).as_ref() == Some(&self.binding)
            && Self::load(secrets)
                .is_some_and(|s| s.since == self.since && s.binding == self.binding)
    }

    fn lower(&self) -> i64 {
        self.since.max(self.checked - OVERLAP)
    }

    fn complete(&mut self, until: i64) {
        self.checked = until;
        self.error.clear();
        let lower = self.lower();
        self.messages.retain(|_, date| *date >= lower);
        self.files
            .retain(|_, date| *date >= until - 90 * 86_400_000);
    }
}

/// Google-Dienste sind einzeln freigegeben; nur mit beiden kommt ein Ticket an.
fn can_deliver(granted: &[Access]) -> bool {
    granted.contains(&Access::Gmail) && granted.contains(&Access::Send)
}

pub(super) fn enable(state: &AppState, address: &str) -> Result<()> {
    if !allowed(&state.settings) {
        return Err("Google-Lese- und Schreibzugriff freigeben.");
    }
    let binding =
        binding(&state.secrets, address).ok_or("Bitte Google verbinden und Empfänger prüfen.")?;
    if !can_deliver(&crate::google::permissions(&state.secrets)) {
        return Err("Unter Verbindungen Gmail lesen und E-Mails senden erlauben.");
    }
    if Watch::load(&state.secrets).is_some_and(|s| s.binding == binding) {
        return Ok(());
    }
    Watch {
        binding,
        since: Utc::now().timestamp_millis(),
        ..Watch::default()
    }
    .save(&state.secrets)?;
    WAKE.notify_one();
    Ok(())
}

pub(super) fn disable(secrets: &Secrets) -> Result<()> {
    if secrets.has(KEY) {
        secrets.set(KEY, "").map_err(|_| STORE_ERROR)?;
    }
    Ok(())
}

pub(super) fn status(secrets: &Secrets) -> Value {
    let Some(w) = Watch::load(secrets) else {
        return Value::Null;
    };
    let address = secrets.get(phone_mail::KEY).unwrap_or_default();
    if binding(secrets, &address).as_ref() != Some(&w.binding) {
        return Value::Null;
    }
    let checked = LAST_CHECK
        .lock()
        .unwrap()
        .filter(|(since, _)| *since == w.since)
        .map_or(w.checked, |(_, time)| time.max(w.checked));
    json!({"checked":checked,"sent":w.sent,"uncertain":w.uncertain,"error":w.error})
}

fn header<'a>(part: &'a Value, key: &str) -> &'a str {
    part["headers"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|h| {
            h["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(key))
        })
        .and_then(|h| h["value"].as_str())
        .unwrap_or_default()
}

fn incoming(msg: &Value, lower: i64, until: i64) -> Option<i64> {
    let date = msg["internalDate"].as_str()?.parse().ok()?;
    let payload = &msg["payload"];
    if !(lower..=until).contains(&date)
        || msg["labelIds"]
            .as_array()?
            .iter()
            .any(|l| matches!(l.as_str(), Some("SENT" | "DRAFT" | "SPAM" | "TRASH")))
        || !header(payload, "X-James-Ticket").is_empty()
        || header(payload, "Subject")
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("james - ")
    {
        return None;
    }
    Some(date)
}

fn compact(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}
fn ticket(s: &str) -> bool {
    [
        "ticket",
        "eintrittskarte",
        "fahrkarte",
        "fahrschein",
        "bordkarte",
        "boardingpass",
        "billet",
        "biglietto",
        "einlasskarte",
    ]
    .iter()
    .any(|k| s.contains(k))
}
fn excluded(s: &str) -> bool {
    [
        "rechnung",
        "invoice",
        "quittung",
        "receipt",
        "zahlung",
        "payment",
        "beleg",
        "storno",
        "cancel",
        "refund",
        "erstattung",
        "gutschein",
        "voucher",
        "logo",
        "banner",
        "terms",
        "agb",
        "support",
        "helpdesk",
        "serviceanfrage",
        "anleitung",
        "datenschutz",
        "versicherung",
        "insurance",
        "passwort",
        "password",
    ]
    .iter()
    .any(|k| s.contains(k))
}

fn candidates<'a>(part: &'a Value, subject: &str, out: &mut Vec<(&'a Value, &'static str)>) {
    let mime = part["mimeType"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if mime.starts_with("message/") {
        return;
    }
    if let Some(parts) = part["parts"].as_array() {
        for p in parts {
            candidates(p, subject, out)
        }
        return;
    }
    let filename = part["filename"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let name = compact(&filename);
    if excluded(&name) || excluded(subject) {
        return;
    }
    let ticket_name = ticket(&name);
    let booking = [
        "buchungsbest",
        "bestellbest",
        "bookingconfirmation",
        "orderconfirmation",
        "reservationconfirmation",
        "reservierungsbest",
        "kaufbest",
    ]
    .iter()
    .any(|k| subject.contains(k));
    let ext = match filename.rsplit_once('.').map(|(_, e)| e) {
        Some("pkpass") => "pkpass",
        _ if mime == "application/vnd.apple.pkpass" => "pkpass",
        Some("pdf")
            if ticket_name
                && (ticket(subject)
                    || booking
                    || name.starts_with("eticket")
                    || name.starts_with("boardingpass")) =>
        {
            "pdf"
        }
        Some("jpg" | "jpeg") if ticket_name && (ticket(subject) || booking) => "jpg",
        Some("png") if ticket_name && (ticket(subject) || booking) => "png",
        _ => return,
    };
    let body = &part["body"];
    if body["size"]
        .as_u64()
        .is_some_and(|n| n > 0 && n <= LIMIT as u64)
    {
        out.push((body, ext));
    }
}

fn ticket_pass(data: &[u8]) -> bool {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(data)) else {
        return false;
    };
    let Ok(file) = archive.by_name("pass.json") else {
        return false;
    };
    if file.size() > 256 * 1024 {
        return false;
    }
    let Ok(pass) = serde_json::from_reader::<_, Value>(file.take(256 * 1024)) else {
        return false;
    };
    pass["eventTicket"].is_object()
        || pass["boardingPass"].is_object()
        || (pass["generic"].is_object()
            && ticket(&compact(pass["description"].as_str().unwrap_or_default())))
}

fn decode(body: &Value, ext: &str) -> Option<Vec<u8>> {
    let raw = body["data"].as_str()?;
    if raw.len() > LIMIT * 4 / 3 + 4 {
        return None;
    }
    let data = URL_SAFE_NO_PAD.decode(raw.trim_end_matches('=')).ok()?;
    if data.len() > LIMIT
        || crate::iphone::kind(&data)? != ext
        || (ext == "pkpass" && !ticket_pass(&data))
    {
        return None;
    }
    Some(data)
}

struct Worker {
    settings: Arc<Mutex<Settings>>,
    secrets: Arc<Secrets>,
    lock: Arc<AsyncMutex<()>>,
    http: reqwest::Client,
    api: String,
}

fn id(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_=".contains(&b))
        })
        .ok_or(FETCH_ERROR)
}

impl Worker {
    fn active(&self, watch: &Watch, address: &str) -> bool {
        allowed(&self.settings) && watch.current(&self.secrets, address)
    }

    async fn get(&self, token: &str, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>> {
        let mut response = self
            .http
            .get(format!("{}{path}", self.api))
            .bearer_auth(token)
            .query(query)
            .send()
            .await
            .map_err(|_| FETCH_ERROR)?;
        match response.status().as_u16() {
            404 if !path.is_empty() => return Ok(None),
            401 | 403 => {
                return Err("Gmail-Zugriff prüfen und Google gegebenenfalls neu verbinden.")
            }
            200 => (),
            _ => return Err(FETCH_ERROR),
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| FETCH_ERROR)? {
            if bytes.len().saturating_add(chunk.len()) > 26 * 1024 * 1024 {
                return Ok(None);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| FETCH_ERROR)
    }

    async fn deliver(
        &self,
        watch: &mut Watch,
        address: &str,
        token: &str,
        ext: &str,
        data: &[u8],
    ) -> Result<()> {
        let hash = format!("{:x}", Sha256::digest(data));
        if watch.files.contains_key(&hash) {
            return Ok(());
        }
        let raw = phone_mail::ticket_message(address, ext, data);
        let _guard = self.lock.lock().await;
        if !self.active(watch, address) {
            return Err("Pausiert.");
        }
        // Claim durably before POST. Never replay a send after a crash or unclear response.
        watch
            .files
            .insert(hash.clone(), Utc::now().timestamp_millis());
        watch.uncertain += 1;
        watch.save(&self.secrets)?;
        let response = self
            .http
            .post(format!("{}/send", self.api))
            .bearer_auth(token)
            .json(&json!({"raw":raw}))
            .send()
            .await;
        if let Ok(response) = response {
            if response.status().is_success() {
                watch.sent += 1;
                watch.uncertain -= 1;
            } else if matches!(response.status().as_u16(), 401 | 403 | 429) {
                watch.uncertain -= 1;
                watch.files.remove(&hash);
                watch.save(&self.secrets)?;
                return Err("Gmail verweigert den Versand. James versucht es erneut.");
            }
        }
        watch.save(&self.secrets)
    }

    async fn scan(&self, watch: &mut Watch, address: &str, token: &str, until: i64) -> Result<()> {
        // Overlap for Gmail indexing delays. Filter again by exact server milliseconds.
        let lower = watch.lower();
        let q=format!("after:{} before:{} has:attachment -in:sent -in:drafts -in:spam -in:trash {{filename:pkpass filename:pdf filename:jpg filename:jpeg filename:png}}",lower/1000-1,until/1000+1);
        let mut page = String::new();
        loop {
            if !self.active(watch, address) {
                return Err("Pausiert.");
            }
            let mut query = vec![("q", q.as_str()), ("maxResults", "100")];
            if !page.is_empty() {
                query.push(("pageToken", &page))
            }
            let list = self.get(token, "", &query).await?.ok_or(FETCH_ERROR)?;
            for item in list["messages"].as_array().into_iter().flatten() {
                let mid = id(&item["id"])?;
                if watch.messages.contains_key(mid) {
                    continue;
                }
                if !self.active(watch, address) {
                    return Err("Pausiert.");
                }
                let Some(msg) = self
                    .get(token, &format!("/{mid}"), &[("format", "full")])
                    .await?
                else {
                    continue;
                };
                let Some(date) = incoming(&msg, lower, until) else {
                    continue;
                };
                let mut parts = vec![];
                let payload = &msg["payload"];
                candidates(payload, &compact(header(payload, "Subject")), &mut parts);
                for (body, ext) in parts {
                    if !self.active(watch, address) {
                        return Err("Pausiert.");
                    }
                    let attachment;
                    let content = if body["attachmentId"].is_string() {
                        let aid = id(&body["attachmentId"])?;
                        let Some(value) = self
                            .get(token, &format!("/{mid}/attachments/{aid}"), &[])
                            .await?
                        else {
                            continue;
                        };
                        attachment = value;
                        &attachment
                    } else {
                        body
                    };
                    if let Some(data) = decode(content, ext) {
                        self.deliver(watch, address, token, ext, &data).await?;
                    }
                }
                watch.messages.insert(mid.to_owned(), date);
            }
            let Some(next) = list["nextPageToken"].as_str().filter(|s| !s.is_empty()) else {
                break;
            };
            if next == page {
                return Err(FETCH_ERROR);
            }
            page = next.to_owned();
        }
        watch.complete(until);
        Ok(())
    }

    async fn poll(&self) {
        let Some(mut watch) = Watch::load(&self.secrets) else {
            return;
        };
        let Some(address) = self.secrets.get(phone_mail::KEY) else {
            return;
        };
        let token = {
            let _guard = self.lock.lock().await;
            if !self.active(&watch, &address) {
                return;
            }
            // Der Versand braucht beide Freigaben: Gmail lesen und E-Mails senden.
            match crate::google::token(&self.http, &self.secrets, Access::Gmail).await {
                Ok(_) => crate::google::token(&self.http, &self.secrets, Access::Send).await,
                Err(error) => Err(error),
            }
        };
        let last_saved = watch.checked;
        let idle = watch.messages.is_empty() && watch.error.is_empty();
        let result = match token {
            Ok(token) => {
                self.scan(&mut watch, &address, &token, Utc::now().timestamp_millis())
                    .await
            }
            Err(_) => Err("Gmail-Anmeldung prüfen. James versucht es erneut."),
        };
        let _guard = self.lock.lock().await;
        if !self.active(&watch, &address) {
            return;
        }
        if let Err(message) = result {
            if watch.error == message {
                return;
            }
            watch.error = message.into();
        } else {
            *LAST_CHECK.lock().unwrap() = Some((watch.since, watch.checked));
            if idle && watch.messages.is_empty() && watch.checked - last_saved < 30 * 60_000 {
                return;
            }
        }
        let _ = watch.save(&self.secrets);
    }
}

pub(super) fn start(state: &AppState) {
    let worker = Worker {
        settings: state.settings.clone(),
        secrets: state.secrets.clone(),
        lock: state.google_lock.clone(),
        http: state.http.clone(),
        api: API.into(),
    };
    crate::runtime::spawn(async move {
        loop {
            worker.poll().await;
            let _ = tokio::time::timeout(Duration::from_secs(60), WAKE.notified()).await;
        }
    });
}
