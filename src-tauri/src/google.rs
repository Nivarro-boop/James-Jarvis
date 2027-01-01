//! Google Workspace. The client file contributes credentials only. Hosts, redirects,
//! scopes and test requests are fixed here, never supplied by a file or a model.
use crate::network::ResponseExt;
use crate::secrets::Secrets;
use anyhow::{bail, Context};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PREFIX: &str = "https://www.googleapis.com/auth/";
const CONFIG_ERROR: &str =
    "Bitte die JSON-Datei eines Google-OAuth-Clients vom Typ „Desktop-App“ auswählen.";
const RECONNECT: &str = "Bitte unter Einstellungen → Verbindungen die Google-Freigaben erneuern.";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Gmail,
    Send,
    Calendar,
    Events,
    Drive,
    Files,
    Tasks,
    AddTask,
    Contacts,
    ChatSpaces,
    ChatMessages,
    Classroom,
    Coursework,
}

impl Access {
    fn scope(self) -> &'static str {
        match self {
            Self::Gmail => "gmail.readonly",
            Self::Send => "gmail.send",
            Self::Calendar => "calendar.events.readonly",
            Self::Events => "calendar.events",
            Self::Drive => "drive.readonly",
            Self::Files => "drive.file",
            Self::Tasks => "tasks.readonly",
            Self::AddTask => "tasks",
            Self::Contacts => "contacts.readonly",
            Self::ChatSpaces => "chat.spaces.readonly",
            Self::ChatMessages => "chat.messages.readonly",
            Self::Classroom => "classroom.courses.readonly",
            Self::Coursework => "classroom.coursework.me.readonly",
        }
    }

    fn includes(self, other: Self) -> bool {
        self == other
            || matches!(
                (self, other),
                (Self::Events, Self::Calendar) | (Self::AddTask, Self::Tasks)
            )
    }

    // Only read-only diagnostics. Never send test mail, create a file or read a message.
    fn probe(self) -> Option<&'static str> {
        Some(match self {
            Self::Gmail => "https://gmail.googleapis.com/gmail/v1/users/me/profile?fields=messagesTotal",
            Self::Calendar => "https://www.googleapis.com/calendar/v3/calendars/primary/events?maxResults=1&fields=kind",
            Self::Drive => "https://www.googleapis.com/drive/v3/files?pageSize=1&fields=kind",
            Self::Tasks => "https://tasks.googleapis.com/tasks/v1/users/@me/lists?maxResults=1&fields=kind",
            Self::Contacts => "https://people.googleapis.com/v1/people/me/connections?personFields=names&pageSize=1&fields=totalPeople",
            Self::ChatSpaces => "https://chat.googleapis.com/v1/spaces?pageSize=1&fields=nextPageToken",
            Self::Classroom => "https://classroom.googleapis.com/v1/courses?pageSize=1&fields=nextPageToken",
            _ => return None,
        })
    }

    /// Name der API, wie er in der Google-Cloud-Bibliothek steht.
    fn api(self) -> Option<&'static str> {
        Some(match self {
            Self::Gmail => "Gmail API",
            Self::Calendar => "Google Calendar API",
            Self::Drive => "Google Drive API",
            Self::Tasks => "Google Tasks API",
            Self::Contacts => "People API",
            Self::ChatSpaces => "Google Chat API",
            Self::Classroom => "Google Classroom API",
            _ => return None,
        })
    }

    pub fn for_tool(name: &str) -> Option<Self> {
        Some(match name {
            "search_gmail" => Self::Gmail,
            "send_gmail" => Self::Send,
            "list_calendar_events" => Self::Calendar,
            "create_calendar_event" => Self::Events,
            "drive_search" | "drive_read" => Self::Drive,
            "drive_create" => Self::Files,
            "tasks_list" => Self::Tasks,
            "tasks_add" => Self::AddTask,
            "contacts_search" => Self::Contacts,
            "chat_spaces" => Self::ChatSpaces,
            "chat_messages" => Self::ChatMessages,
            "classroom_courses" => Self::Classroom,
            "classroom_assignments" => Self::Coursework,
            _ => return None,
        })
    }
}

fn scopes(requested: &[Access]) -> anyhow::Result<String> {
    if requested.is_empty() || requested.len() > 13 {
        bail!("Wähle mindestens einen Google-Dienst aus.");
    }
    let mut names = Vec::new();
    for &access in requested {
        if requested.iter().any(|&a| a != access && a.includes(access)) {
            continue;
        }
        let name = format!("{PREFIX}{}", access.scope());
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names.join(" "))
}

fn granted(requested: &[Access], scope: &str) -> Vec<Access> {
    // Don't unlock extra tools even if the account has previously granted broader access.
    requested
        .iter()
        .copied()
        .filter(|&access| {
            scope
                .split_ascii_whitespace()
                .filter_map(|s| s.strip_prefix(PREFIX))
                .any(|s| {
                    s == access.scope()
                        || [Access::Events, Access::AddTask]
                            .iter()
                            .any(|&a| a.includes(access) && a.scope() == s)
                })
        })
        .collect()
}

#[derive(Deserialize)]
struct DesktopClient {
    client_id: String,
    client_secret: String,
}

fn parse_client(data: &[u8], embedded: bool) -> anyhow::Result<DesktopClient> {
    if data.len() > 32 * 1024 {
        bail!(CONFIG_ERROR);
    }
    let value: Value =
        serde_json::from_slice(data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data))
            .map_err(|_| anyhow::anyhow!(CONFIG_ERROR))?;
    let installed = match value.get("installed") {
        Some(client) => client,
        None if embedded => &value, // scripts/setup-google.ps1 and release builds
        None => bail!(CONFIG_ERROR),
    };
    let client: DesktopClient =
        serde_json::from_value(installed.clone()).map_err(|_| anyhow::anyhow!(CONFIG_ERROR))?;
    let id = client
        .client_id
        .strip_suffix(".apps.googleusercontent.com")
        .context(CONFIG_ERROR)?;
    if id.is_empty()
        || id.len() > 255
        || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || client.client_secret.is_empty()
        || client.client_secret.len() > 512
        || !client.client_secret.bytes().all(|c| c.is_ascii_graphic())
    {
        bail!(CONFIG_ERROR);
    }
    Ok(client)
}

#[derive(Serialize, Deserialize)]
struct Session {
    client_id: String,
    client_secret: String,
    refresh_token: String,
    #[serde(default)]
    requested: Vec<Access>,
    #[serde(default)]
    grants: Option<Vec<Access>>,
    /// Der Nutzer hat seine eigene Client-Datei ausgewählt.
    #[serde(default)]
    own_client: bool,
}

fn session(secrets: &Secrets) -> Option<Session> {
    secrets
        .get("google_session")
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

fn choose_client(
    secrets: &Secrets,
    embedded: &[u8],
    file: Option<&str>,
) -> anyhow::Result<DesktopClient> {
    if let Some(json) = file {
        return parse_client(json.as_bytes(), false);
    }
    // Nur ein selbst ausgewählter Client hat Vorrang. Sonst käme nach einem Update der alte Client wieder.
    let embedded = parse_client(embedded, true);
    match session(secrets) {
        Some(saved) if saved.own_client || embedded.is_err() => Ok(DesktopClient {
            client_id: saved.client_id,
            client_secret: saved.client_secret,
        }),
        _ => embedded,
    }
}

#[derive(Serialize)]
pub struct Status {
    configured: bool,
    connected: bool,
    legacy: bool,
    /// Die Anmeldung nutzt noch einen früheren Google-Zugang als den eingebauten.
    outdated: bool,
    requested: Vec<Access>,
    grants: Vec<Access>,
}

pub fn status(secrets: &Secrets, embedded: &[u8]) -> Status {
    let saved = session(secrets);
    Status {
        configured: saved.is_some() || parse_client(embedded, true).is_ok(),
        connected: saved.is_some(),
        outdated: saved.as_ref().is_some_and(|s| {
            !s.own_client && parse_client(embedded, true).is_ok_and(|c| c.client_id != s.client_id)
        }),
        legacy: saved.as_ref().is_some_and(|s| s.grants.is_none()),
        requested: saved
            .as_ref()
            .map(|s| s.requested.clone())
            .unwrap_or_default(),
        grants: saved.and_then(|s| s.grants).unwrap_or_default(),
    }
}

// Older sessions did not record individual grants. Let Google's response on
// refresh narrow the original selection, and mark these sessions in settings.
const LEGACY: &[Access] = &[
    Access::Gmail,
    Access::Send,
    Access::Calendar,
    Access::Events,
    Access::Drive,
    Access::Tasks,
    Access::AddTask,
    Access::Contacts,
];

pub fn permissions(secrets: &Secrets) -> Vec<Access> {
    session(secrets)
        .map(|s| s.grants.unwrap_or_else(|| LEGACY.to_vec()))
        .unwrap_or_default()
}

struct CachedToken {
    refresh_token: String,
    access_token: String,
    grants: Vec<Access>,
    expires: Instant,
}

// No access token is written to disk.
static TOKEN_CACHE: Mutex<Option<CachedToken>> = Mutex::new(None);

fn clear_token_cache() {
    *TOKEN_CACHE.lock().unwrap() = None;
}

/// Hilfe, wenn Google „Zugriff blockiert: Die Überprüfung von James durch Google wurde nicht abgeschlossen“
/// (Fehler 403: access_denied) zeigt. Dann leitet Google nicht zu James zurück, und James wartet bis zum Zeitlimit.
const BLOCKED_HINT: &str = "Bei Google-Fehler 403 prüfe das ausgewählte Google-Konto. \
    Wenn Google ausdrücklich eine Testphase nennt, braucht dieses Konto eine Freigabe als Testnutzer. \
    Bei Schul- oder Firmenkonten können außerdem die Regeln der Organisation den Zugriff verhindern.";

fn random() -> String {
    let mut data = [0u8; 32];
    OsRng.fill_bytes(&mut data);
    URL_SAFE_NO_PAD.encode(data)
}

fn authorization_url(
    client_id: &str,
    redirect: &str,
    scope: &str,
    state: &str,
    verifier: &str,
) -> anyhow::Result<reqwest::Url> {
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut auth = reqwest::Url::parse("https://accounts.google.com/o/oauth2/v2/auth")?;
    auth.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect)
        .append_pair("response_type", "code")
        .append_pair("scope", scope)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent select_account")
        .append_pair("state", state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(auth)
}

fn save_session(
    secrets: &Secrets,
    client: DesktopClient,
    requested: Vec<Access>,
    body: &Value,
    own_client: bool,
) -> anyhow::Result<()> {
    let grants = granted(&requested, body["scope"].as_str().unwrap_or_default());
    if grants.is_empty() {
        bail!("Google hat keinen der ausgewählten Zugriffe bestätigt. Die bisherige Verbindung bleibt erhalten.");
    }
    let refresh_token = body["refresh_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .context(
            "Google hat keine dauerhafte Anmeldung erlaubt. Bitte die Verbindung erneut zulassen.",
        )?;
    let saved = Session {
        client_id: client.client_id,
        client_secret: client.client_secret,
        refresh_token: refresh_token.into(),
        requested,
        grants: Some(grants),
        own_client,
    };
    secrets.set("google_session", &serde_json::to_string(&saved)?)?;
    clear_token_cache();
    Ok(())
}

pub async fn connect(
    http: &reqwest::Client,
    secrets: &Secrets,
    embedded: &[u8],
    file: Option<&str>,
    requested: Vec<Access>,
) -> anyhow::Result<()> {
    let client = choose_client(secrets, embedded, file)?;
    let own_client = file.is_some()
        || session(secrets).is_some_and(|s| s.own_client && s.client_id == client.client_id);
    let scope = scopes(&requested)?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let redirect = format!(
        "http://127.0.0.1:{}/oauth/google",
        listener.local_addr()?.port()
    );
    let state = random();
    let verifier = random();
    let auth = authorization_url(&client.client_id, &redirect, &scope, &state, &verifier)?;
    open::that(auth.as_str()).context("Der Standardbrowser konnte nicht geöffnet werden.")?;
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
        .context("Google lieferte keinen Autorisierungscode.")?;
    let response = http
        .post("https://oauth2.googleapis.com/token")
        .timeout(Duration::from_secs(20))
        .form(&[
            ("client_id", client.client_id.as_str()),
            ("client_secret", client.client_secret.as_str()),
            ("code", code.as_str()),
            ("code_verifier", &verifier),
            ("redirect_uri", &redirect),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await?;
    if !response.status().is_success() {
        bail!("Google konnte die Anmeldung nicht abschließen ({}). Bitte Desktop-Client und Testnutzer prüfen.", response.status());
    }
    let body = response.bounded_json().await?;
    save_session(secrets, client, requested, &body, own_client)
}

async fn access_token(
    http: &reqwest::Client,
    secrets: &Secrets,
) -> anyhow::Result<(String, Vec<Access>)> {
    let saved = session(secrets).context(
        "Google ist nicht verbunden. Bitte unter Einstellungen → Verbindungen anmelden.",
    )?;
    if let Some(cached) = TOKEN_CACHE.lock().unwrap().as_ref().filter(|entry| {
        entry.refresh_token == saved.refresh_token && Instant::now() < entry.expires
    }) {
        return Ok((cached.access_token.clone(), cached.grants.clone()));
    }
    let response = http
        .post("https://oauth2.googleapis.com/token")
        .timeout(Duration::from_secs(15))
        .form(&[
            ("client_id", saved.client_id.as_str()),
            ("client_secret", saved.client_secret.as_str()),
            ("refresh_token", saved.refresh_token.as_str()),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await?;
    if !response.status().is_success() {
        bail!(
            "Google-Anmeldung konnte nicht erneuert werden ({}). {RECONNECT}",
            response.status()
        );
    }
    let data = response.bounded_json().await?;
    let access_token = data["access_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .context("Google lieferte kein Zugriffstoken.")?
        .to_owned();
    let allowed = saved.grants.as_deref().unwrap_or(LEGACY);
    let grants = data["scope"]
        .as_str()
        .map(|s| granted(allowed, s))
        .unwrap_or_else(|| allowed.to_vec());
    let lifetime = data["expires_in"]
        .as_u64()
        .unwrap_or(3600)
        .min(86400)
        .saturating_sub(60);
    if session(secrets).is_none_or(|current| current.refresh_token != saved.refresh_token) {
        bail!("Die Google-Verbindung hat sich geändert. Bitte erneut versuchen.");
    }
    *TOKEN_CACHE.lock().unwrap() = Some(CachedToken {
        refresh_token: saved.refresh_token,
        access_token: access_token.clone(),
        grants: grants.clone(),
        expires: Instant::now() + Duration::from_secs(lifetime),
    });
    Ok((access_token, grants))
}

pub async fn token(
    http: &reqwest::Client,
    secrets: &Secrets,
    required: Access,
) -> anyhow::Result<String> {
    if !permissions(secrets).contains(&required) {
        bail!("Für diese Aktion fehlt die Google-Freigabe. {RECONNECT}");
    }
    let (token, grants) = access_token(http, secrets).await?;
    if !grants.contains(&required) {
        bail!("Google hat diesen Zugriff nicht erlaubt. {RECONNECT}");
    }
    Ok(token)
}

#[derive(Serialize)]
pub struct Check {
    access: Access,
    ok: bool,
    message: String,
}

/// Zum Erstellen von Dateien braucht jede Art ihre eigene API. Eine Datei, die es nicht gibt, zeigt ohne
/// Schreiben, ob sie aktiv ist: „nicht gefunden“ heißt ja.
const FILE_APIS: [(&str, &str); 4] = [
    (
        "Docs",
        "https://docs.googleapis.com/v1/documents/james-api-test",
    ),
    (
        "Sheets",
        "https://sheets.googleapis.com/v4/spreadsheets/james-api-test",
    ),
    (
        "Slides",
        "https://slides.googleapis.com/v1/presentations/james-api-test",
    ),
    (
        "Forms",
        "https://forms.googleapis.com/v1/forms/james-api-test",
    ),
];

async fn check_files(http: &reqwest::Client, token: &str) -> (bool, String) {
    let probes = FILE_APIS.map(|(name, url)| async move {
        let sent = http
            .get(url)
            .bearer_auth(token)
            .timeout(Duration::from_secs(10))
            .send()
            .await;
        match sent {
            Err(_) => Some((name, false)),
            Ok(r) if r.status().as_u16() == 403 => {
                is_disabled(&r.bounded_json().await.unwrap_or_default()).then_some((name, true))
            }
            Ok(r) => r.status().is_server_error().then_some((name, false)),
        }
    });
    let failed: Vec<_> = futures_util::future::join_all(probes)
        .await
        .into_iter()
        .flatten()
        .collect();
    let names = |disabled: bool| {
        let list: Vec<&str> = failed
            .iter()
            .filter(|(_, off)| *off == disabled)
            .map(|(name, _)| *name)
            .collect();
        list.join(", ")
    };
    if failed.is_empty() {
        (true, "Erreichbar".into())
    } else if failed.iter().any(|(_, disabled)| *disabled) {
        (
            false,
            format!("API im Google-Cloud-Projekt aktivieren: {}", names(true)),
        )
    } else {
        (false, format!("Keine Verbindung: {}", names(false)))
    }
}

fn is_disabled(error: &Value) -> bool {
    error
        .pointer("/error/details")
        .and_then(Value::as_array)
        .is_some_and(|details| {
            details
                .iter()
                .any(|item| item["reason"] == "SERVICE_DISABLED")
        })
        || error
            .pointer("/error/errors/0/reason")
            .and_then(Value::as_str)
            == Some("accessNotConfigured")
}

fn service_error(code: u16, error: &Value) -> &'static str {
    match code {
        401 => RECONNECT,
        403 if is_disabled(error) => "API im Google-Cloud-Projekt aktivieren.",
        403 => "Zugriff verweigert. Freigabe und Kontorichtlinien prüfen.",
        429 => "Google-Limit erreicht. Später erneut versuchen.",
        _ => "Dienst nicht verfügbar.",
    }
}

pub async fn ensure_ok(response: reqwest::Response) -> anyhow::Result<reqwest::Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let error = response.bounded_json().await.unwrap_or_default();
    bail!(
        "Google ({status}): {}",
        service_error(status.as_u16(), &error)
    )
}

pub async fn check(http: &reqwest::Client, secrets: &Secrets) -> anyhow::Result<Vec<Check>> {
    // Refresh on demand to detect expired/revoked access even while a cached token is valid.
    clear_token_cache();
    let (token, grants) = access_token(http, secrets).await?;
    let checks = permissions(secrets).into_iter().map(|access| {
        let granted = grants.contains(&access);
        let token = &token;
        async move {
            if access == Access::Files && granted {
                let (ok, message) = check_files(http, token).await;
                return Check {
                    access,
                    ok,
                    message,
                };
            }
            let Some(url) = access.probe().filter(|_| granted) else {
                return Check {
                    access,
                    ok: granted,
                    message: if granted {
                        "Freigabe erteilt"
                    } else {
                        "Freigabe fehlt"
                    }
                    .into(),
                };
            };
            let (ok, message) = match http
                .get(url)
                .bearer_auth(token)
                .timeout(Duration::from_secs(10))
                .send()
                .await
            {
                Err(_) => (false, "Keine Verbindung"),
                Ok(r) if r.status().is_success() => (true, "Erreichbar"),
                Ok(r) => {
                    let code = r.status().as_u16();
                    let error = r.bounded_json().await.unwrap_or_default();
                    let message = match access.api() {
                        Some(api) if code == 403 && is_disabled(&error) => {
                            return Check {
                                access,
                                ok: false,
                                message: format!("Im Google-Cloud-Projekt aktivieren: {api}"),
                            }
                        }
                        _ => service_error(code, &error),
                    };
                    (false, message)
                }
            };
            Check {
                access,
                ok,
                message: message.into(),
            }
        }
    });
    Ok(futures_util::future::join_all(checks).await)
}

pub async fn disconnect(http: &reqwest::Client, secrets: &Secrets) -> anyhow::Result<()> {
    let saved = session(secrets);
    secrets.set("google_session", "")?;
    clear_token_cache();
    if let Some(saved) = saved {
        let revoked = http
            .post("https://oauth2.googleapis.com/revoke")
            .timeout(Duration::from_secs(10))
            .form(&[("token", saved.refresh_token)])
            .send()
            .await
            .is_ok_and(|r| r.status().is_success());
        if !revoked {
            bail!("Lokal getrennt. Bitte den Widerruf in deinem Google-Konto prüfen.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use Access::*;

    const DESKTOP: &str = r#"{"installed":{"client_id":"123-james.apps.googleusercontent.com","client_secret":"example-test","auth_uri":"https://invalid.example/","token_uri":"https://invalid.example/"}}"#;

    fn client() -> DesktopClient {
        parse_client(DESKTOP.as_bytes(), false).unwrap()
    }

    #[test]
    fn only_desktop_credentials_are_accepted_and_urls_are_ignored() {
        let config: Value = serde_json::from_str(DESKTOP).unwrap();
        let flat = config["installed"].to_string();
        assert!(parse_client(flat.as_bytes(), true).is_ok());
        assert!(parse_client(flat.as_bytes(), false).is_err());
        assert!(parse_client(DESKTOP.replace("installed", "web").as_bytes(), false).is_err());
        assert!(parse_client(DESKTOP.replace("123-james", "123.evil").as_bytes(), false).is_err());
        assert!(parse_client(DESKTOP.replace("example-test", "").as_bytes(), false).is_err());
        assert!(parse_client(&vec![0; 32769], false).is_err());
        let client = client();
        let url = authorization_url(
            &client.client_id,
            "http://127.0.0.1:1234/oauth/google",
            &scopes(&[Gmail]).unwrap(),
            "state",
            "verifier",
        )
        .unwrap();
        assert_eq!(url.host_str(), Some("accounts.google.com"));
        assert!(!url.as_str().contains(&client.client_secret));
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(params["state"], "state");
        assert_eq!(params["code_challenge_method"], "S256");
        assert_eq!(
            params["code_challenge"],
            URL_SAFE_NO_PAD.encode(Sha256::digest("verifier"))
        );
        assert_eq!(params["scope"], format!("{PREFIX}gmail.readonly"));
        assert_eq!(params["access_type"], "offline");
    }

    #[test]
    fn no_broad_or_duplicate_scopes_and_only_requested_tools() {
        assert!(scopes(&[]).is_err());
        assert_eq!(
            scopes(&[Tasks, Tasks, Calendar]).unwrap(),
            format!("{PREFIX}tasks.readonly {PREFIX}calendar.events.readonly")
        );
        let requested = [Tasks, AddTask, Calendar, Events, Drive, Files];
        let scope = scopes(&requested).unwrap();
        assert_eq!(
            scope,
            format!(
                "{PREFIX}tasks {PREFIX}calendar.events {PREFIX}drive.readonly {PREFIX}drive.file"
            )
        );
        assert_eq!(granted(&requested, &scope), requested);
        assert_eq!(granted(&[Calendar, Tasks], &scope), [Calendar, Tasks]);
        assert_eq!(
            granted(
                &requested,
                &format!("{PREFIX}drive.file {PREFIX}tasks.readonly")
            ),
            [Tasks, Files]
        );
        assert!(granted(
            &[Gmail],
            "gmail.readonly https://other.example/auth/gmail.readonly"
        )
        .is_empty());
        assert!(serde_json::from_str::<Access>(r#""https://mail.google.com/""#).is_err());
    }

    #[tokio::test]
    async fn partial_consent_is_preserved_and_no_credentials_reach_status() {
        let secrets = Secrets::memory();
        assert!(!status(&secrets, b"{}").configured);
        let scope = scopes(&[Drive, Contacts]).unwrap();
        let tokens = json!({"refresh_token": "private-token", "scope":scope});
        save_session(&secrets, client(), vec![Drive, Tasks], &tokens, false).unwrap();
        let info = status(&secrets, b"{}");
        assert!(info.connected && info.configured && !info.legacy);
        assert_eq!(info.requested, [Drive, Tasks]);
        assert_eq!(info.grants, [Drive]);
        let public = serde_json::to_string(&info).unwrap();
        for secret in [
            "private-token",
            "example-test",
            "apps.googleusercontent.com",
        ] {
            assert!(!public.contains(secret));
        }
        let http = reqwest::Client::new();
        // Missing permissions must fail before even trying a refresh.
        assert!(token(&http, &secrets, Tasks)
            .await
            .unwrap_err()
            .to_string()
            .contains("Freigabe"));
        let prior = secrets.get("google_session");
        for bad in [
            json!({"scope": scope}),
            json!({"refresh_token":"new"}),
            json!({"refresh_token":"new","scope":"bad"}),
        ] {
            assert!(save_session(&secrets, client(), vec![Drive], &bad, false).is_err());
        }
        assert_eq!(prior, secrets.get("google_session"));
        assert_eq!(
            choose_client(&secrets, b"{}", None).unwrap().client_id,
            client().client_id
        );
        assert!(choose_client(&secrets, b"{}", Some("invalid")).is_err());
        // Ein neuer eingebauter Client ersetzt den alten, ein selbst gewählter bleibt.
        let new = DESKTOP.replace("123-james", "456-neu");
        let chosen = |secrets: &Secrets| {
            choose_client(secrets, new.as_bytes(), None)
                .unwrap()
                .client_id
        };
        assert!(chosen(&secrets).starts_with("456-neu"));
        assert!(status(&secrets, new.as_bytes()).outdated);
        assert!(!status(&secrets, DESKTOP.as_bytes()).outdated);
        assert!(!status(&secrets, b"{}").outdated);
        save_session(&secrets, client(), vec![Drive], &tokens, true).unwrap();
        assert!(chosen(&secrets).starts_with("123-james"));
        assert!(!status(&secrets, new.as_bytes()).outdated);
    }

    #[test]
    fn old_sessions_do_not_grant_new_tools() {
        let secrets = Secrets::memory();
        secrets
            .set(
                "google_session",
                r#"{"client_id":"id","client_secret":"s","refresh_token":"r"}"#,
            )
            .unwrap();
        assert!(status(&secrets, b"{}").legacy);
        assert!(permissions(&secrets).contains(&Calendar));
        assert!(!permissions(&secrets).contains(&Files));
        assert!(!permissions(&secrets).contains(&ChatSpaces));
    }

    #[test]
    fn diagnostics_are_read_only_and_redact_error_bodies() {
        for access in [Send, Events, AddTask, Files, Coursework, ChatMessages] {
            assert!(access.probe().is_none());
        }
        for access in [
            Gmail, Calendar, Drive, Tasks, Contacts, ChatSpaces, Classroom,
        ] {
            let url = reqwest::Url::parse(access.probe().unwrap()).unwrap();
            assert!(url.host_str().unwrap().ends_with(".googleapis.com"));
            assert_eq!(url.scheme(), "https");
            assert!(url.query().unwrap().contains("fields="));
        }
        let error = json!({"error":{"details":[{"reason":"SERVICE_DISABLED","message":"secret"}]}});
        assert!(service_error(403, &error).contains("aktivieren"));
        assert!(!service_error(403, &error).contains("secret"));
    }
}
