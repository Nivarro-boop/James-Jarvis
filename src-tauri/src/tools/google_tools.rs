use super::{Outcome, Tool, ToolCtx};
use crate::google::{ensure_ok, Access};
use crate::network::ResponseExt;
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct SearchMail;
#[async_trait]
impl Tool for SearchMail {
    fn name(&self) -> &'static str {
        "search_gmail"
    }
    fn description(&self) -> &'static str {
        "Sucht bis zu fünf Gmail-Nachrichten und liefert Absender, Betreff und Vorschau. Google muss verbunden sein; Nachrichten werden an den gewählten Modellanbieter weitergegeben."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{"query":{"type":"string","description":"Gmail-Suchausdruck, leer für letzte Nachrichten"}}})
    }
    fn risk(&self) -> super::Risk {
        super::Risk::Confirm
    }
    fn label(&self, _: &Value) -> String {
        "Gmail durchsuchen und Ergebnisse an den KI-Anbieter übermitteln".into()
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let q = args["query"].as_str().unwrap_or("");
        if q.len() > 1000 {
            anyhow::bail!("Suchausdruck zu lang");
        }
        let token = crate::google::token(&ctx.http, &ctx.secrets, Access::Gmail).await?;
        let body: Value = ensure_ok(
            ctx.http
                .get("https://gmail.googleapis.com/gmail/v1/users/me/messages")
                .bearer_auth(&token)
                .query(&[("q", q), ("maxResults", "5")])
                .send()
                .await?,
        )
        .await?
        .bounded_json()
        .await?;
        let mut result = Vec::new();
        if let Some(messages) = body["messages"].as_array() {
            for m in messages {
                let id = m["id"].as_str().unwrap_or("");
                if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
                    continue;
                }
                let detail: Value = ensure_ok(
                    ctx.http
                        .get(format!(
                            "https://gmail.googleapis.com/gmail/v1/users/me/messages/{id}"
                        ))
                        .bearer_auth(&token)
                        .query(&[
                            ("format", "metadata"),
                            ("metadataHeaders", "From"),
                            ("metadataHeaders", "Subject"),
                            ("metadataHeaders", "Date"),
                        ])
                        .send()
                        .await?,
                )
                .await?
                .bounded_json()
                .await?;
                let mut headers = serde_json::Map::new();
                if let Some(hs) = detail.pointer("/payload/headers").and_then(Value::as_array) {
                    for h in hs {
                        if let (Some(name), Some(value)) = (h["name"].as_str(), h["value"].as_str())
                        {
                            headers.insert(name.into(), json!(value));
                        }
                    }
                }
                result.push(json!({"id":id,"headers":headers,"snippet":detail["snippet"]}));
            }
        }
        Ok(Outcome::text(if result.is_empty() {
            "Keine Nachrichten gefunden.".into()
        } else {
            serde_json::to_string(&result)?
        }))
    }
}

pub struct CalendarEvents;
#[async_trait]
impl Tool for CalendarEvents {
    fn name(&self) -> &'static str {
        "list_calendar_events"
    }
    fn description(&self) -> &'static str {
        "Zeigt die nächsten bis zu zehn Termine im primären Google-Kalender ab jetzt. Google muss verbunden sein; Ergebnisse gehen an den Modellanbieter."
    }
    fn risk(&self) -> super::Risk {
        super::Risk::Confirm
    }
    fn label(&self, _: &Value) -> String {
        "Kalendertermine abrufen und an den KI-Anbieter übermitteln".into()
    }
    async fn run(&self, _: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let token = crate::google::token(&ctx.http, &ctx.secrets, Access::Calendar).await?;
        let now = chrono::Utc::now().to_rfc3339();
        let body: Value = ensure_ok(
            ctx.http
                .get("https://www.googleapis.com/calendar/v3/calendars/primary/events")
                .bearer_auth(token)
                .query(&[
                    ("timeMin", now.as_str()),
                    ("maxResults", "10"),
                    ("singleEvents", "true"),
                    ("orderBy", "startTime"),
                ])
                .send()
                .await?,
        )
        .await?
        .bounded_json()
        .await?;
        let events: Vec<Value> = body["items"].as_array().into_iter().flatten().map(|e| json!({"title":e["summary"],"start":e["start"],"end":e["end"],"location":e["location"],"meet":e["hangoutLink"]})).collect();
        if events.is_empty() {
            return Ok(Outcome::text("Keine anstehenden Termine gefunden."));
        }
        Ok(Outcome::text(serde_json::to_string(&events)?).with_panel(
            "calendar",
            "Google Kalender",
            json!({"events":events}),
        ))
    }
}

/// RFC 2047 encoded-words must stay short and must not split UTF-8 characters.
fn encode_mail_subject(subject: &str) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut words = Vec::new();
    let mut part = String::new();
    for ch in subject.chars() {
        if part.len() + ch.len_utf8() > 42 {
            words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(part.as_bytes())));
            part.clear();
        }
        part.push(ch);
    }
    if !part.is_empty() {
        words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(part.as_bytes())));
    }
    words.join("\r\n ")
}

pub struct SendMail;
#[async_trait]
impl Tool for SendMail {
    fn name(&self) -> &'static str {
        "send_gmail"
    }
    fn description(&self) -> &'static str {
        "Sendet eine neue Klartext-E-Mail nach ausdrücklicher Bestätigung. Empfänger, Betreff und Text müssen vom Nutzer gewünscht sein."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{"to":{"type":"string","description":"Ein einzelner E-Mail-Empfänger"},"subject":{"type":"string"},"body":{"type":"string"}},"required":["to","subject","body"]})
    }
    fn risk(&self) -> super::Risk {
        super::Risk::Confirm
    }
    fn label(&self, _: &Value) -> String {
        "E-Mail senden".into()
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        use base64::{
            engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
            Engine,
        };
        let to = args["to"].as_str().unwrap_or("").trim();
        let subject = args["subject"].as_str().unwrap_or("").trim();
        let body = args["body"].as_str().unwrap_or("");
        let valid_email = to.len() <= 254
            && to.matches('@').count() == 1
            && to
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".!#$%&'*+-/=?^_`{|}~@".contains(c));
        if !valid_email || to.starts_with('@') || to.ends_with('@') {
            anyhow::bail!("Bitte genau eine gültige Empfängeradresse angeben.");
        }
        if subject.is_empty()
            || subject.len() > 500
            || (subject.contains('\r') || subject.contains('\n'))
            || body.trim().is_empty()
            || body.len() > 40_000
        {
            anyhow::bail!("Ungültiger Betreff oder Nachrichtentext.");
        }
        let subject = encode_mail_subject(subject);
        let mime=format!("To: {to}\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n", STANDARD.encode(body.as_bytes()).as_bytes().chunks(76).map(|line| String::from_utf8_lossy(line).to_string()).collect::<Vec<_>>().join("\r\n"));
        let token = crate::google::token(&ctx.http, &ctx.secrets, Access::Send).await?;
        let response = ctx
            .http
            .post("https://gmail.googleapis.com/gmail/v1/users/me/messages/send")
            .bearer_auth(token)
            .json(&json!({"raw":URL_SAFE_NO_PAD.encode(mime.as_bytes())}))
            .send()
            .await
            .map_err(|error| anyhow::anyhow!("Versandstatus unklar: {error}. Bitte in Gmail prüfen, bevor du erneut sendest."))?;
        if response.status().is_server_error() {
            anyhow::bail!("Gmail meldet einen Serverfehler ({}). Versandstatus unklar; bitte vor einem erneuten Versuch in Gmail prüfen.", response.status());
        }
        let response = ensure_ok(response).await?;
        let sent: Value = response.bounded_json().await.map_err(|error| anyhow::anyhow!("Gmail meldete Erfolg, aber die Bestätigung konnte nicht gelesen werden: {error}. Bitte vor einem erneuten Versuch in Gmail prüfen."))?;
        Ok(Outcome::text(format!(
            "E-Mail an {to} gesendet (ID {}).",
            sent["id"].as_str().unwrap_or("unbekannt")
        )))
    }
}

fn calendar_event(
    title: &str,
    description: &str,
    location: &str,
    start: &str,
    end: &str,
    meet: bool,
) -> Value {
    let mut event = json!({"summary":title,"description":description,"location":location,"start":{"dateTime":start},"end":{"dateTime":end}});
    if meet {
        event["conferenceData"] = json!({"createRequest":{"requestId":uuid::Uuid::new_v4().to_string(), "conferenceSolutionKey":{"type":"hangoutsMeet"}}});
    }
    event
}

pub struct CreateEvent;
#[async_trait]
impl Tool for CreateEvent {
    fn name(&self) -> &'static str {
        "create_calendar_event"
    }
    fn description(&self) -> &'static str {
        "Erstellt nach ausdrücklicher Bestätigung einen Termin im primären Google-Kalender. Start und Ende als RFC3339 mit Zeitzonenoffset angeben. Optional mit Google Meet. Keine Teilnehmer einladen."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{"title":{"type":"string"},"start":{"type":"string","description":"RFC3339 mit Zeitzonenoffset"},"end":{"type":"string","description":"RFC3339 mit Zeitzonenoffset"},"description":{"type":"string"},"location":{"type":"string"},"meet":{"type":"boolean","description":"Nur auf Wunsch eine Google-Meet-Videokonferenz hinzufügen"}},"required":["title","start","end"]})
    }
    fn risk(&self) -> super::Risk {
        super::Risk::Confirm
    }
    fn label(&self, args: &Value) -> String {
        if args["meet"] == true {
            "Kalendertermin mit Google Meet erstellen".into()
        } else {
            "Kalendertermin erstellen".into()
        }
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let title = args["title"].as_str().unwrap_or("").trim();
        let start = args["start"].as_str().unwrap_or("");
        let end = args["end"].as_str().unwrap_or("");
        let description = args["description"].as_str().unwrap_or("");
        let location = args["location"].as_str().unwrap_or("");
        if title.is_empty()
            || title.len() > 500
            || description.len() > 4000
            || location.len() > 1000
        {
            anyhow::bail!("Ungültige Terminangaben.");
        }
        let from = chrono::DateTime::parse_from_rfc3339(start)?;
        let to = chrono::DateTime::parse_from_rfc3339(end)?;
        if to <= from {
            anyhow::bail!("Das Terminende muss nach dem Beginn liegen.");
        }
        let token = crate::google::token(&ctx.http, &ctx.secrets, Access::Events).await?;
        let meet = args["meet"].as_bool().unwrap_or(false);
        let response = ctx.http.post("https://www.googleapis.com/calendar/v3/calendars/primary/events")
            .bearer_auth(token)
            .query(&[("conferenceDataVersion", if meet { "1" } else { "0" }), ("sendUpdates","none")])
            .json(&calendar_event(title, description, location, start, end, meet))
            .send().await.map_err(|error| anyhow::anyhow!("Terminstatus unklar: {error}. Bitte vor einem erneuten Versuch im Kalender prüfen."))?;
        if response.status().is_server_error() {
            anyhow::bail!("Google Kalender meldet einen Serverfehler ({}). Terminstatus unklar; bitte vor einem erneuten Versuch im Kalender prüfen.", response.status());
        }
        let event: Value = ensure_ok(response).await?.bounded_json().await.map_err(|error| anyhow::anyhow!("Google Kalender meldete Erfolg, aber die Bestätigung konnte nicht gelesen werden: {error}. Bitte vor einem erneuten Versuch im Kalender prüfen."))?;
        let mut summary = format!(
            "Termin {title} erstellt: {}",
            event["htmlLink"].as_str().unwrap_or("")
        );
        if meet {
            match event["hangoutLink"].as_str() {
                Some(link) => summary.push_str(&format!("\nGoogle Meet: {link}")),
                None if event
                    .pointer("/conferenceData/createRequest/status/statusCode")
                    .and_then(Value::as_str)
                    == Some("failure") =>
                {
                    summary.push_str(
                        "\nGoogle konnte keinen Meet-Link erstellen. Der Termin besteht bereits.",
                    )
                }
                None => summary.push_str(
                    "\nMeet-Link noch nicht bestätigt. Bitte im bestehenden Termin nachsehen.",
                ),
            }
        }
        Ok(Outcome::text(summary))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};

    #[test]
    fn only_adds_meet_on_request_without_inviting_anyone() {
        let plain = calendar_event("Training", "", "", "start", "end", false);
        assert!(plain.get("conferenceData").is_none());
        let meeting = || calendar_event("Training", "", "", "start", "end", true);
        let data = meeting();
        let request = &data["conferenceData"]["createRequest"];
        assert_eq!(request["conferenceSolutionKey"]["type"], "hangoutsMeet");
        assert_ne!(
            request["requestId"],
            meeting()["conferenceData"]["createRequest"]["requestId"]
        );
        assert!(data.get("attendees").is_none());
    }

    #[test]
    fn subject_encoding_preserves_unicode_and_folds_long_headers() {
        let original = "Angebot für 🦊 und Grüße — ".repeat(12);
        let encoded = encode_mail_subject(&original);
        let mut decoded = String::new();
        for word in encoded.split("\r\n ") {
            assert!(word.len() <= 75);
            let payload = word
                .strip_prefix("=?UTF-8?B?")
                .unwrap()
                .strip_suffix("?=")
                .unwrap();
            decoded.push_str(&String::from_utf8(STANDARD.decode(payload).unwrap()).unwrap());
        }
        assert_eq!(decoded, original);
    }
}
