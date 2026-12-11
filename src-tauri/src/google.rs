use crate::network::ResponseExt;
use crate::secrets::Secrets;
use anyhow::{bail, Context};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize)]
struct Session {
    client_id: String,
    client_secret: String,
    refresh_token: String,
}

struct CachedToken {
    refresh_token: String,
    access_token: String,
    expires: Instant,
}

/// Access tokens stay valid for about an hour. Reusing one avoids a token
/// request before every Gmail or calendar call. Never written to disk.
static TOKEN_CACHE: Mutex<Option<CachedToken>> = Mutex::new(None);

fn cached_token(refresh_token: &str) -> Option<String> {
    let cache = TOKEN_CACHE.lock().unwrap();
    let entry = cache.as_ref()?;
    if entry.refresh_token == refresh_token && Instant::now() < entry.expires {
        return Some(entry.access_token.clone());
    }
    None
}

fn clear_token_cache() {
    *TOKEN_CACHE.lock().unwrap() = None;
}

/// Hilfe, wenn Google „Zugriff blockiert: Die Überprüfung von James durch Google wurde nicht abgeschlossen“
/// (Fehler 403: access_denied) zeigt. Dann leitet Google nicht zu James zurück, und James wartet bis zum Zeitlimit.
const BLOCKED_HINT: &str = "Zeigte Google „Zugriff blockiert“ (Fehler 403: access_denied)? Die Google-App von James ist noch im \
    Testmodus. Der Entwickler muss dein Google-Konto in der Google Cloud Console unter Google Auth Platform → Zielgruppe → \
    Testnutzer eintragen oder die App dort veröffentlichen. Danach erneut verbinden.";

fn random() -> String {
    let mut data = [0u8; 32];
    OsRng.fill_bytes(&mut data);
    URL_SAFE_NO_PAD.encode(data)
}

pub async fn connect(
    http: &reqwest::Client,
    secrets: &Secrets,
    client_id: String,
    client_secret: String,
) -> anyhow::Result<()> {
    if client_id.trim().is_empty() || client_secret.trim().is_empty() {
        bail!("Google OAuth-Client-ID und Client-Secret für eine Desktop-App sind erforderlich.");
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let redirect = format!(
        "http://127.0.0.1:{}/oauth/google",
        listener.local_addr()?.port()
    );
    let state = random();
    let verifier = random();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut auth = reqwest::Url::parse("https://accounts.google.com/o/oauth2/v2/auth")?;
    auth.query_pairs_mut().append_pair("client_id", client_id.trim())
        .append_pair("redirect_uri", &redirect).append_pair("response_type", "code")
        .append_pair("scope", "https://www.googleapis.com/auth/gmail.readonly https://www.googleapis.com/auth/gmail.send https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/drive.readonly https://www.googleapis.com/auth/tasks https://www.googleapis.com/auth/contacts.readonly")
        .append_pair("access_type", "offline").append_pair("prompt", "consent")
        .append_pair("state", &state).append_pair("code_challenge", &challenge).append_pair("code_challenge_method", "S256");
    open::that(auth.as_str())?;
    let params = crate::oauth::wait_for_callback(listener, "/oauth/google", &state)
        .await
        .map_err(|error| anyhow::anyhow!("{error}. {BLOCKED_HINT}"))?;
    if let Some(error) = params.get("error") {
        if error == "access_denied" {
            bail!("Google hat den Zugriff verweigert. {BLOCKED_HINT}");
        }
        bail!("Google-Anmeldung abgebrochen: {error}");
    }
    let code = params
        .get("code")
        .filter(|code| !code.is_empty())
        .context("Google lieferte keinen Autorisierungscode")?;
    let response = http
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", client_id.trim()),
            ("client_secret", client_secret.trim()),
            ("code", code.as_str()),
            ("code_verifier", &verifier),
            ("redirect_uri", &redirect),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await?;
    let status = response.status();
    let body: Value = response.bounded_json().await?;
    if !status.is_success() {
        bail!(
            "Google-Anmeldung ({status}): {}",
            body["error_description"]
                .as_str()
                .or_else(|| body["error"].as_str())
                .unwrap_or("Unbekannter Fehler")
        );
    }
    let scopes = body["scope"].as_str().unwrap_or("");
    if !scopes
        .split_whitespace()
        .any(|s| s == "https://www.googleapis.com/auth/gmail.readonly")
        || !scopes
            .split_whitespace()
            .any(|s| s == "https://www.googleapis.com/auth/calendar.events")
        || !scopes
            .split_whitespace()
            .any(|s| s == "https://www.googleapis.com/auth/gmail.send")
    {
        bail!("Google hat nicht alle benötigten Berechtigungen erteilt.");
    }
    let refresh_token = body["refresh_token"]
        .as_str()
        .context("Google lieferte kein Refresh-Token; bitte Verbindung erneut zulassen.")?;
    let session = Session {
        client_id: client_id.trim().into(),
        client_secret: client_secret.trim().into(),
        refresh_token: refresh_token.into(),
    };
    secrets.set("google_session", &serde_json::to_string(&session)?)?;
    clear_token_cache();
    Ok(())
}

pub async fn token(http: &reqwest::Client, secrets: &Arc<Secrets>) -> anyhow::Result<String> {
    let raw = secrets
        .get("google_session")
        .context("Google ist nicht verbunden. Bitte in den Einstellungen verbinden.")?;
    let session: Session = serde_json::from_str(&raw)?;
    if let Some(token) = cached_token(&session.refresh_token) {
        return Ok(token);
    }
    let response = http
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", session.client_id.as_str()),
            ("client_secret", session.client_secret.as_str()),
            ("refresh_token", session.refresh_token.as_str()),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await?;
    let status = response.status();
    let data: Value = response.bounded_json().await?;
    if !status.is_success() {
        bail!(
            "Google-Verbindung ({status}): {}",
            data["error_description"]
                .as_str()
                .or_else(|| data["error"].as_str())
                .unwrap_or("Token konnte nicht erneuert werden")
        );
    }
    let access_token = data["access_token"]
        .as_str()
        .context("Google lieferte kein Zugriffstoken")?
        .to_owned();
    // Renew one minute early so that a token does not expire during a request.
    let lifetime = data["expires_in"]
        .as_u64()
        .unwrap_or(3600)
        .saturating_sub(60);
    *TOKEN_CACHE.lock().unwrap() = Some(CachedToken {
        refresh_token: session.refresh_token,
        access_token: access_token.clone(),
        expires: Instant::now() + Duration::from_secs(lifetime),
    });
    Ok(access_token)
}

pub async fn disconnect(http: &reqwest::Client, secrets: &Secrets) -> anyhow::Result<()> {
    let session = secrets
        .get("google_session")
        .and_then(|s| serde_json::from_str::<Session>(&s).ok());
    let result = if let Some(s) = session {
        http.post("https://oauth2.googleapis.com/revoke")
            .form(&[("token", s.refresh_token)])
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    } else {
        true
    };
    secrets.set("google_session", "")?;
    clear_token_cache();
    if !result {
        bail!("Lokal getrennt; die Widerrufung bei Google konnte nicht bestätigt werden.");
    }
    Ok(())
}
