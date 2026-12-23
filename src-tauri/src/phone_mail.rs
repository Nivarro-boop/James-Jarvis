use crate::{
    iphone::{content_type, kind},
    AppState,
};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use rand::{rngs::OsRng, Rng};
use serde_json::{json, Value};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::State;

pub(super) const KEY: &str = "iphone_verified_email";
struct Challenge {
    address: String,
    code: String,
    started: Instant,
    left: u8,
}
static PENDING: Mutex<Option<Challenge>> = Mutex::new(None);

pub(super) fn address_ok(s: &str) -> bool {
    let Some((user, domain)) = s.split_once('@') else {
        return false;
    };
    !user.is_empty()
        && s.len() <= 254
        && !s.contains("..")
        && user
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".+_-".contains(&c))
        && domain.contains('.')
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

fn message(address: &str, subject: &str, text: &str, file: Option<(&str, &[u8])>) -> String {
    let mut body=format!("To: {address}\r\nSubject: James - {subject}\r\nX-James-Ticket: 1\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"james-ticket\"\r\n\r\n--james-ticket\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n",STANDARD.encode(text));
    if let Some((ext, data)) = file {
        body.push_str(&format!("--james-ticket\r\nContent-Type: {}; name=\"Ticket.{ext}\"\r\nContent-Disposition: attachment; filename=\"Ticket.{ext}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n",content_type(ext)));
        for line in STANDARD.encode(data).as_bytes().chunks(76) {
            body.push_str(std::str::from_utf8(line).unwrap());
            body.push_str("\r\n");
        }
    }
    body.push_str("--james-ticket--\r\n");
    URL_SAFE_NO_PAD.encode(body)
}

pub(super) fn ticket_message(address: &str, ext: &str, data: &[u8]) -> String {
    message(
        address,
        "Dein Ticket",
        "Dein Ticket ist im Anhang. Wallet-Pässe in Apple Mail öffnen und Hinzufügen wählen.",
        Some((ext, data)),
    )
}

async fn send(state: &AppState, raw: String) -> Result<(), String> {
    let _guard = state.google_lock.lock().await;
    if !state.settings.lock().unwrap().tool_permissions.google_write {
        return Err("Bitte Google-Schreibzugriff unter Datenschutz freigeben.".into());
    }
    let token = crate::google::token(&state.http, &state.secrets, crate::google::Access::Send)
        .await
        .map_err(|_| {
            "Bitte Google unter Verbindungen anmelden und das Senden von E-Mails erlauben."
        })?;
    let result = state
        .http
        .post("https://gmail.googleapis.com/gmail/v1/users/me/messages/send")
        .bearer_auth(token)
        .json(&json!({"raw":raw}))
        .send()
        .await
        .map_err(|_| "Versand unklar. Prüfe zuerst Gesendet in Gmail.")?;
    if !result.status().is_success() {
        return Err(format!(
            "Gmail hat den Versand nicht bestätigt ({}).",
            result.status()
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn phone_mail_pair(
    state: State<'_, AppState>,
    action: String,
    value: String,
) -> Result<Value, String> {
    match action.as_str() {
        "start" => {
            let address = value.trim();
            if !address_ok(address) {
                return Err("Bitte eine gültige E-Mail-Adresse eingeben.".into());
            }
            let code = format!("{:06}", OsRng.gen_range(0..1_000_000));
            {
                let mut pending = PENDING.lock().unwrap();
                if pending
                    .as_ref()
                    .is_some_and(|p| p.started.elapsed().as_secs() < 30)
                {
                    return Err("Bitte 30 Sekunden bis zum nächsten Code warten.".into());
                }
                *pending = Some(Challenge {
                    address: address.into(),
                    code: code.clone(),
                    started: Instant::now(),
                    left: 5,
                });
            }
            send(&state,message(address,"iPhone verbinden",&format!("Dein Code ist {code}. Nur in James auf deinem PC eingeben. Zehn Minuten gültig."),None)).await?;
        }
        "verify" => {
            let _guard = state.google_lock.lock().await;
            let mut pending = PENDING.lock().unwrap();
            let p = pending
                .as_mut()
                .filter(|p| p.left > 0 && p.started.elapsed() < Duration::from_secs(600))
                .ok_or("Bitte einen neuen Code anfordern.")?;
            p.left -= 1;
            if p.code != value.trim() {
                return Err("Der Code stimmt nicht.".into());
            }
            crate::ticket_auto::disable(&state.secrets)?;
            state
                .secrets
                .set(KEY, &p.address)
                .map_err(|_| "Speichern fehlgeschlagen.")?;
            *pending = None;
        }
        "remove" => {
            let _guard = state.google_lock.lock().await;
            crate::ticket_auto::disable(&state.secrets)?;
            *PENDING.lock().unwrap() = None;
            state
                .secrets
                .set(KEY, "")
                .map_err(|_| "Trennen fehlgeschlagen.")?;
        }
        "auto_on" | "auto_off" => {
            let _guard = state.google_lock.lock().await;
            if action == "auto_on" {
                crate::ticket_auto::enable(&state, &value)?;
            } else {
                crate::ticket_auto::disable(&state.secrets)?;
            }
        }
        "status" => {}
        _ => return Err("Unbekannte Aktion.".into()),
    }
    let auto = crate::ticket_auto::status(&state.secrets);
    let settings = state.settings.lock().unwrap();
    let permissions = &settings.tool_permissions;
    Ok(
        json!({"address":state.secrets.get(KEY),"google":state.secrets.has("google_session"),
        "write":permissions.google_write,"read":permissions.google_read,"auto":auto}),
    )
}

#[tauri::command]
pub async fn phone_mail_send(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> Result<(), String> {
    let address = state
        .secrets
        .get(KEY)
        .filter(|s| address_ok(s))
        .ok_or("Zuerst E-Mail bestätigen.")?;
    if request
        .headers()
        .get("x-james-recipient")
        .and_then(|v| v.to_str().ok())
        != Some(address.as_str())
    {
        return Err("Empfänger hat sich geändert. Bitte erneut öffnen.".into());
    }
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("Kein Ticket.".into());
    };
    if data.len() > 18 * 1024 * 1024 {
        return Err("Per E-Mail sind maximal 18 MB möglich.".into());
    }
    let ext = kind(data).ok_or("Bitte PDF, Bild oder Wallet-Pass wählen.")?;
    let raw = ticket_message(&address, ext, data);
    send(&state, raw).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ticket_email_preserves_pass() {
        assert!(!address_ok("a@b.de\r\nBcc: other@example.org"));
        assert!(!address_ok("a@b.de,c@d.de"));
        assert!(address_ok("name+ticket@icloud.com"));
        let mail = message(
            "name@icloud.com",
            "Ticket",
            "Test",
            Some(("pkpass", &[42; 200])),
        );
        let mime = String::from_utf8(URL_SAFE_NO_PAD.decode(mail).unwrap()).unwrap();
        assert!(mime.contains("application/vnd.apple.pkpass"));
        let payload = mime
            .split("\r\n\r\n")
            .last()
            .unwrap()
            .split("--james-ticket--")
            .next()
            .unwrap()
            .replace("\r\n", "");
        assert_eq!(STANDARD.decode(payload).unwrap(), vec![42; 200]);
    }
}
