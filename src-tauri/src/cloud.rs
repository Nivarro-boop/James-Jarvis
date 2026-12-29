//! Konto bei Supabase: Anmeldung mit E-Mail und Passwort und Abgleich von Gesprächen,
//! Gedächtnis, Notizen, Aufgaben, Fähigkeiten und Profil-Einstellungen.
//!
//! Projekt-Adresse und öffentlicher Schlüssel (anon oder publishable) sind keine Geheimnisse
//! und liegen in `cloud.json` oder sind in den Build eingebaut. Die Anmeldung (Tokens) liegt
//! verschlüsselt im Schlüsselspeicher; die Oberfläche bekommt nie ein Token zu sehen.
//! Der Zeilenschutz im Projekt (`supabase/schema.sql`) trennt die Konten voneinander.

use crate::config::{self, Settings};
use crate::db::sync::CloudRecord;
use crate::db::Db;
use crate::events::{Emitter, UiEvent};
use crate::secrets::Secrets;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

const SESSION_KEY: &str = "cloud_session";
const TABLE: &str = "james_records";
/// Zeilen je Abruf beim Holen.
const PAGE: usize = 50;
/// Einträge je Durchgang beim Senden; eine Anfrage bleibt unter `PUSH_BYTES`.
const PUSH_ROWS: usize = 40;
const PUSH_BYTES: usize = 4 * 1024 * 1024;
/// Größte Antwort, die James vom Projekt annimmt.
const MAX_BODY: usize = 64 * 1024 * 1024;
/// Selbstständiger Abgleich: Änderungen aus dem Konto spätestens nach dieser Zeit holen.
const AUTO_EVERY: i64 = 5 * 60;
/// So oft prüft der Hintergrund, ob lokale Änderungen ins Konto müssen.
const CHECK_EVERY: Duration = Duration::from_secs(60);
const NOT_SIGNED_IN: &str = "Nicht angemeldet.";
const EXPIRED: &str = "Die Anmeldung ist abgelaufen. Bitte neu anmelden.";
const OFFLINE: &str = "Keine Verbindung zum Konto-Server. Bitte Internetverbindung prüfen.";
const SCHEMA_MISSING: &str = "Im Supabase-Projekt fehlt die Tabelle für James. Bitte unter Einstellungen → Konto „SQL kopieren“ und im SQL Editor des Projekts ausführen.";

/// SQL für das eigene Supabase-Projekt; die Oberfläche bietet es zum Kopieren an.
pub const SCHEMA_SQL: &str = include_str!("../../supabase/schema.sql");
/// In den Build eingebaute Projektdaten aus `src-tauri/supabase.local.json`, sonst `{}`.
const BUILTIN: &str = include_str!(concat!(env!("OUT_DIR"), "/supabase.json"));

/// Eingebautes Projekt des Entwicklers (Adresse, öffentlicher Schlüssel), falls der Build eines hat.
/// Die anonyme Nutzungsstatistik geht nur dorthin, nie in ein eigenes Projekt des Nutzers.
pub fn builtin_project() -> Option<(String, String)> {
    Cloud::builtin()
}

/// Profil-Einstellungen, die mit dem Konto wandern. Geräte-Einstellungen wie Mikrofon,
/// KI-Anbieter, Rechte und Verbindungen bleiben auf dem jeweiligen PC.
pub const SYNCED_SETTINGS: &[&str] = &[
    "user_name",
    "city",
    "speak",
    "tts_engine",
    "voice_gender",
    "speech_rate",
    "openai_voice",
    "google_voice",
    "speech_pause_ms",
    "wake_name",
    "self_learning",
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CloudConfig {
    pub url: String,
    pub key: String,
    /// Nach Änderungen und alle paar Minuten selbst abgleichen.
    pub auto: bool,
}

impl Default for CloudConfig {
    fn default() -> Self {
        Self {
            url: String::new(),
            key: String::new(),
            auto: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
struct Session {
    url: String,
    access_token: String,
    refresh_token: String,
    expires_at: i64,
    user_id: String,
    email: String,
}

/// Stand für die Oberfläche; enthält nie Tokens.
#[derive(Serialize, Clone, Debug, Default)]
pub struct CloudStatus {
    /// Projekt-Adresse und Schlüssel sind bekannt.
    pub configured: bool,
    /// Projekt ist in den Build eingebaut.
    pub builtin: bool,
    pub url: String,
    pub signed_in: bool,
    pub email: String,
    pub auto: bool,
    pub syncing: bool,
    /// Letzter erfolgreicher Abgleich (Unix-Sekunden), 0 = nie.
    pub last_sync: i64,
    pub error: String,
    pub summary: String,
    /// Lokale Änderungen, die noch ins Konto müssen.
    pub pending: i64,
    /// Gespeicherte Einträge je Art.
    pub stored: Value,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SignUp {
    pub signed_in: bool,
    /// Das Projekt verlangt eine Bestätigung per E-Mail.
    pub confirm: bool,
}

#[derive(Default, Clone)]
struct SyncState {
    syncing: bool,
    last_sync: i64,
    error: String,
    summary: String,
}

/// Wo der letzte Abgleich aufgehört hat: Serverzeit, Art und Kennung der letzten Zeile.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cursor {
    pub at: String,
    pub kind: String,
    pub id: String,
}

impl Cursor {
    /// PostgREST-Filter für alle Zeilen nach dieser (Seiten ohne Lücken und Doppelte).
    pub fn filter(&self) -> String {
        let quote = |value: &str| format!("\"{}\"", value.replace(['"', '\\'], ""));
        let (at, kind, id) = (quote(&self.at), quote(&self.kind), quote(&self.id));
        format!(
            "(updated_at.gt.{at},and(updated_at.eq.{at},kind.gt.{kind}),and(updated_at.eq.{at},kind.eq.{kind},id.gt.{id}))"
        )
    }

    /// Position nach dieser Zeile; auch ungültige Zeilen zählen, damit das Holen weiterkommt.
    fn from_row(row: &Value) -> Option<Self> {
        let field = |key: &str| {
            row[key]
                .as_str()
                .filter(|v| !v.is_empty() && v.len() <= 100 && !v.chars().any(char::is_control))
                .map(String::from)
        };
        Some(Self {
            at: field("updated_at")?,
            kind: field("kind")?,
            id: field("id")?,
        })
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

static WAKE: LazyLock<tokio::sync::Notify> = LazyLock::new(tokio::sync::Notify::new);

/// Weckt den Abgleich nach einer Änderung (nach kurzer Wartezeit, damit mehrere zusammenkommen).
pub fn nudge() {
    WAKE.notify_one();
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Projekt-Adresse ohne Pfad, nur https.
pub fn clean_url(url: &str) -> Result<String, String> {
    let wrong =
        || "Bitte die Projekt-Adresse wie https://abcdefgh.supabase.co eingeben.".to_string();
    let parsed = url::Url::parse(url.trim()).map_err(|_| wrong())?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none_or(str::is_empty)
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !matches!(parsed.path(), "" | "/")
    {
        return Err(wrong());
    }
    Ok(parsed.origin().ascii_serialization())
}

/// Rolle aus einem alten JWT-Schlüssel (anon oder service_role).
fn jwt_role(key: &str) -> Option<String> {
    let mut parts = key.split('.');
    let (Some(_), Some(payload), Some(_), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let claims: Value = serde_json::from_slice(&bytes).ok()?;
    claims["role"].as_str().map(String::from)
}

/// Nur öffentliche Schlüssel; geheime Schlüssel gehören nie in eine App.
pub fn check_key(key: &str) -> Result<(), String> {
    let secret = "Das ist ein geheimer Schlüssel. Er gehört nie in eine App. Bitte den öffentlichen Schlüssel (anon oder publishable) nehmen.";
    if key.is_empty()
        || key.len() > 2000
        || key.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("Bitte den öffentlichen Schlüssel (anon oder publishable) einfügen.".into());
    }
    if key.starts_with("sb_secret_") {
        return Err(secret.into());
    }
    if let Some(role) = jwt_role(key) {
        if role != "anon" {
            return Err(secret.into());
        }
    } else if !key.starts_with("sb_publishable_") {
        return Err(
            "Das sieht nicht wie ein Supabase-Schlüssel aus. Bitte den anon- oder publishable-Schlüssel aus den Projekt-Einstellungen (API Keys) kopieren."
                .into(),
        );
    }
    Ok(())
}

fn clean_email(email: &str) -> Result<String, String> {
    let email = email.trim().to_lowercase();
    let valid = email.len() <= 254
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
        && email.split_once('@').is_some_and(|(name, domain)| {
            !name.is_empty()
                && !domain.contains('@')
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        });
    if valid {
        Ok(email)
    } else {
        Err("Bitte eine gültige E-Mail-Adresse eingeben.".into())
    }
}

fn check_password(password: &str, new: bool) -> Result<(), String> {
    let length = password.chars().count();
    if length == 0 {
        return Err("Bitte das Passwort eingeben.".into());
    }
    if length > 256 || password.chars().any(char::is_control) {
        return Err("Das Passwort ist zu lang oder enthält ungültige Zeichen.".into());
    }
    if new && length < 8 {
        return Err("Bitte ein Passwort mit mindestens 8 Zeichen wählen.".into());
    }
    Ok(())
}

/// Fehler der Anmeldung (GoTrue) in verständlichen Worten.
pub fn auth_error(status: u16, body: &Value) -> String {
    let code = body["error_code"]
        .as_str()
        .or_else(|| body["code"].as_str())
        .or_else(|| body["error"].as_str())
        .unwrap_or("");
    let text = body["msg"]
        .as_str()
        .or_else(|| body["error_description"].as_str())
        .or_else(|| body["message"].as_str())
        .unwrap_or("")
        .to_lowercase();
    let has = |part: &str| text.contains(part);
    match code {
        "invalid_credentials" => "E-Mail oder Passwort stimmt nicht.".into(),
        "email_not_confirmed" => {
            "Bitte bestätige zuerst deine E-Mail-Adresse über den Link in der Mail.".into()
        }
        "user_already_exists" | "email_exists" => {
            "Für diese E-Mail gibt es schon ein Konto. Bitte anmelden.".into()
        }
        "weak_password" => "Das Passwort ist zu schwach. Bitte ein längeres wählen.".into(),
        "signup_disabled" | "email_provider_disabled" => {
            "Neue Konten sind in diesem Supabase-Projekt abgeschaltet.".into()
        }
        "over_email_send_rate_limit" | "over_request_rate_limit" | "over_sms_send_rate_limit" => {
            "Zu viele Versuche. Bitte ein paar Minuten warten.".into()
        }
        "email_address_invalid" | "email_address_not_authorized" => {
            "Diese E-Mail-Adresse wird nicht angenommen.".into()
        }
        "refresh_token_not_found"
        | "refresh_token_already_used"
        | "session_not_found"
        | "session_expired"
        | "bad_jwt"
        | "user_not_found" => EXPIRED.into(),
        _ if has("invalid login credentials") => "E-Mail oder Passwort stimmt nicht.".into(),
        _ if has("email not confirmed") => {
            "Bitte bestätige zuerst deine E-Mail-Adresse über den Link in der Mail.".into()
        }
        _ if has("already registered") => {
            "Für diese E-Mail gibt es schon ein Konto. Bitte anmelden.".into()
        }
        _ if has("password should") || has("weak password") => {
            "Das Passwort ist zu schwach. Bitte ein längeres wählen.".into()
        }
        _ if has("signups not allowed") => {
            "Neue Konten sind in diesem Supabase-Projekt abgeschaltet.".into()
        }
        _ if has("invalid refresh token") || has("refresh token") => EXPIRED.into(),
        _ if has("api key") || has("apikey") => {
            "Der Projektschlüssel passt nicht zu diesem Supabase-Projekt.".into()
        }
        _ if status == 429 => "Zu viele Versuche. Bitte ein paar Minuten warten.".into(),
        _ => format!("Supabase meldet HTTP {status}."),
    }
}

/// Fehler der Datenschnittstelle (PostgREST) in verständlichen Worten.
pub fn rest_error(status: u16, body: &Value) -> String {
    let code = body["code"].as_str().unwrap_or("");
    let message = body["message"].as_str().unwrap_or("").to_lowercase();
    match code {
        "PGRST205" | "PGRST202" | "42P01" | "42883" => SCHEMA_MISSING.into(),
        "42501" => "Das Projekt verweigert den Zugriff (Zeilenschutz). Bitte das SQL aus „Einrichtung“ erneut ausführen.".into(),
        "PGRST301" | "PGRST302" | "PGRST303" => EXPIRED.into(),
        _ if message.contains("could not find") || message.contains("does not exist") => {
            SCHEMA_MISSING.into()
        }
        _ if status == 401 => EXPIRED.into(),
        _ if status == 413 => "Ein Eintrag ist zu groß für das Projekt.".into(),
        _ => format!("Supabase meldet HTTP {status}."),
    }
}

fn session_from(url: &str, body: &Value, previous_email: &str) -> Option<Session> {
    let access_token = body["access_token"].as_str().filter(|t| !t.is_empty())?;
    let refresh_token = body["refresh_token"].as_str().filter(|t| !t.is_empty())?;
    let user = &body["user"];
    let user_id = user["id"].as_str().filter(|id| !id.is_empty())?;
    let expires_at = body["expires_at"]
        .as_i64()
        .or_else(|| body["expires_in"].as_i64().map(|seconds| now() + seconds))
        .unwrap_or(now() + 3600);
    Some(Session {
        url: url.to_string(),
        access_token: access_token.to_string(),
        refresh_token: refresh_token.to_string(),
        expires_at,
        user_id: user_id.to_string(),
        email: user["email"]
            .as_str()
            .unwrap_or(previous_email)
            .chars()
            .take(254)
            .collect(),
    })
}

/// Teilt Einträge in Anfragen unter `PUSH_BYTES`.
fn chunks(records: &[CloudRecord]) -> Vec<&[CloudRecord]> {
    let mut chunks = Vec::new();
    let (mut start, mut size) = (0, 0);
    for (index, record) in records.iter().enumerate() {
        let bytes = record.to_remote().to_string().len();
        if index > start && size + bytes > PUSH_BYTES {
            chunks.push(&records[start..index]);
            (start, size) = (index, 0);
        }
        size += bytes;
    }
    if start < records.len() {
        chunks.push(&records[start..]);
    }
    chunks
}

/// Online-Stimmen, die pro vorgelesener Antwort über einen API-Schlüssel abrechnen können.
fn paid_voice_engine(engine: &Value) -> bool {
    matches!(engine.as_str(), Some("openai" | "google"))
}

fn settings_snapshot(settings: &Settings) -> Value {
    let all = serde_json::to_value(settings).unwrap_or_default();
    let mut picked = serde_json::Map::new();
    for key in SYNCED_SETTINGS {
        if let Some(value) = all.get(*key) {
            picked.insert(key.to_string(), value.clone());
        }
    }
    Value::Object(picked)
}

async fn read_json(response: reqwest::Response) -> Value {
    let mut response = response;
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        if body.len() + chunk.len() > MAX_BODY {
            return Value::Null;
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).unwrap_or(Value::Null)
}

fn db_error(error: anyhow::Error) -> String {
    format!("Lokale Daten: {error}")
}

pub struct Cloud {
    path: PathBuf,
    secrets: Arc<Secrets>,
    db: Arc<Db>,
    http: reqwest::Client,
    settings: Arc<Mutex<Settings>>,
    settings_path: PathBuf,
    /// Das gerade offene Gespräch bleibt beim Abgleich unangetastet.
    open_conversation: Arc<Mutex<Option<i64>>>,
    emit: Emitter,
    run: tokio::sync::Mutex<()>,
    auth: tokio::sync::Mutex<()>,
    state: Mutex<SyncState>,
}

impl Cloud {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        path: PathBuf,
        secrets: Arc<Secrets>,
        db: Arc<Db>,
        http: reqwest::Client,
        settings: Arc<Mutex<Settings>>,
        settings_path: PathBuf,
        open_conversation: Arc<Mutex<Option<i64>>>,
        emit: Emitter,
    ) -> Self {
        let last_sync = db
            .cloud_state("last_sync")
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        Self {
            path,
            secrets,
            db,
            http,
            settings,
            settings_path,
            open_conversation,
            emit,
            run: tokio::sync::Mutex::new(()),
            auth: tokio::sync::Mutex::new(()),
            state: Mutex::new(SyncState {
                last_sync,
                ..SyncState::default()
            }),
        }
    }

    fn builtin() -> Option<(String, String)> {
        let value: Value = serde_json::from_str(BUILTIN).ok()?;
        let url = clean_url(value["url"].as_str()?).ok()?;
        let key = value["key"]
            .as_str()
            .or_else(|| value["anon_key"].as_str())?
            .trim()
            .to_string();
        check_key(&key).ok()?;
        Some((url, key))
    }

    fn stored_config(&self) -> CloudConfig {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Eigene Projektdaten haben Vorrang vor eingebauten.
    pub fn config(&self) -> CloudConfig {
        let mut config = self.stored_config();
        if config.url.is_empty() || config.key.is_empty() {
            if let Some((url, key)) = Self::builtin() {
                config.url = url;
                config.key = key;
            }
        }
        config
    }

    fn save_config(&self, config: &CloudConfig) -> Result<(), String> {
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(config).unwrap_or_default())
            .and_then(|_| std::fs::rename(&tmp, &self.path))
            .map_err(|e| format!("Kontoeinstellungen nicht gespeichert: {e}"))
    }

    fn ready_config(&self) -> Result<CloudConfig, String> {
        let config = self.config();
        if config.url.is_empty() || config.key.is_empty() {
            return Err("Noch kein Supabase-Projekt eingerichtet.".into());
        }
        Ok(config)
    }

    fn stored_session(&self) -> Option<Session> {
        self.secrets
            .get(SESSION_KEY)
            .and_then(|text| serde_json::from_str(&text).ok())
    }

    fn store_session(&self, session: &Session) -> Result<(), String> {
        let text = serde_json::to_string(session).map_err(|e| e.to_string())?;
        self.secrets
            .set(SESSION_KEY, &text)
            .map_err(|e| format!("Anmeldung nicht gespeichert: {e}"))
    }

    fn forget_session(&self) {
        let _ = self.secrets.set(SESSION_KEY, "");
    }

    pub fn status(&self) -> CloudStatus {
        let config = self.config();
        let session = self.stored_session().filter(|s| s.url == config.url);
        let (stored, pending) = self.db.cloud_counts().unwrap_or((json!({}), 0));
        let state = self.state.lock().unwrap().clone();
        let own = self.stored_config();
        CloudStatus {
            configured: !config.url.is_empty() && !config.key.is_empty(),
            builtin: (own.url.is_empty() || own.key.is_empty()) && Self::builtin().is_some(),
            url: config.url,
            signed_in: session.is_some(),
            email: session.map(|s| s.email).unwrap_or_default(),
            auto: config.auto,
            syncing: state.syncing,
            last_sync: state.last_sync,
            error: state.error,
            summary: state.summary,
            pending,
            stored,
        }
    }

    fn announce(&self) {
        let status = serde_json::to_value(self.status()).unwrap_or_default();
        (self.emit)(UiEvent::Cloud { status });
    }

    /// Prüft Adresse und Schlüssel beim Projekt und speichert sie.
    pub async fn configure(&self, url: &str, key: &str) -> Result<CloudStatus, String> {
        let url = clean_url(url)?;
        let key = key.trim().to_string();
        check_key(&key)?;
        let response = self
            .http
            .get(format!("{url}/auth/v1/settings"))
            .header("apikey", &key)
            .send()
            .await
            .map_err(|_| OFFLINE.to_string())?;
        let status = response.status().as_u16();
        let body = read_json(response).await;
        if !(200..300).contains(&status) || !body.is_object() {
            return Err(match status {
                401 | 403 => "Der Schlüssel passt nicht zu diesem Supabase-Projekt.".into(),
                404 => "Unter dieser Adresse antwortet kein Supabase-Projekt.".into(),
                _ => auth_error(status, &body),
            });
        }
        let previous = self.config();
        if previous.url != url {
            self.sign_out().await;
        }
        let mut config = self.stored_config();
        config.url = url;
        config.key = key;
        self.save_config(&config)?;
        self.announce();
        Ok(self.status())
    }

    /// Entfernt die eigenen Projektdaten; ein eingebautes Projekt gilt dann wieder.
    pub async fn reset_config(&self) -> Result<CloudStatus, String> {
        self.sign_out().await;
        let mut config = self.stored_config();
        config.url.clear();
        config.key.clear();
        self.save_config(&config)?;
        self.announce();
        Ok(self.status())
    }

    pub fn set_auto(&self, auto: bool) -> Result<CloudStatus, String> {
        let mut config = self.stored_config();
        config.auto = auto;
        self.save_config(&config)?;
        if auto {
            nudge();
        }
        self.announce();
        Ok(self.status())
    }

    async fn auth_post(
        &self,
        config: &CloudConfig,
        path: &str,
        body: Value,
    ) -> Result<Value, String> {
        let response = self
            .http
            .post(format!("{}/auth/v1/{path}", config.url))
            .header("apikey", &config.key)
            .json(&body)
            .send()
            .await
            .map_err(|_| OFFLINE.to_string())?;
        let status = response.status().as_u16();
        let body = read_json(response).await;
        if !(200..300).contains(&status) {
            return Err(auth_error(status, &body));
        }
        Ok(body)
    }

    /// Nach der Anmeldung: Ist es ein anderes Konto als zuletzt, wird alles neu abgeglichen.
    fn link(&self, config: &CloudConfig, session: &Session) -> Result<(), String> {
        let account = format!("{}|{}", config.url, session.user_id);
        if self.db.cloud_link_account(&account).map_err(db_error)? {
            if self
                .db
                .cloud_state("settings_changed")
                .map_err(db_error)?
                .is_none()
            {
                self.db
                    .set_cloud_state("settings_changed", "1")
                    .map_err(db_error)?;
            }
            self.db
                .set_cloud_state("settings_dirty", "1")
                .map_err(db_error)?;
        }
        Ok(())
    }

    pub async fn sign_up(&self, email: &str, password: &str) -> Result<SignUp, String> {
        let config = self.ready_config()?;
        let email = clean_email(email)?;
        check_password(password, true)?;
        let body = self
            .auth_post(
                &config,
                "signup",
                json!({ "email": email, "password": password }),
            )
            .await?;
        match session_from(&config.url, &body, &email) {
            Some(session) => {
                self.store_session(&session)?;
                self.link(&config, &session)?;
                nudge();
                self.announce();
                Ok(SignUp {
                    signed_in: true,
                    confirm: false,
                })
            }
            None => Ok(SignUp {
                signed_in: false,
                confirm: true,
            }),
        }
    }

    pub async fn sign_in(&self, email: &str, password: &str) -> Result<CloudStatus, String> {
        let config = self.ready_config()?;
        let email = clean_email(email)?;
        check_password(password, false)?;
        let body = self
            .auth_post(
                &config,
                "token?grant_type=password",
                json!({ "email": email, "password": password }),
            )
            .await?;
        let session = session_from(&config.url, &body, &email)
            .ok_or("Supabase lieferte keine gültige Anmeldung.")?;
        self.store_session(&session)?;
        self.link(&config, &session)?;
        self.state.lock().unwrap().error.clear();
        nudge();
        self.announce();
        Ok(self.status())
    }

    /// Anmelden mit Google über Supabase (PKCE). Öffnet den Browser; Supabase leitet danach
    /// auf einen kurzlebigen Port auf diesem PC zurück. Im Supabase-Projekt muss Google als
    /// Anbieter aktiv sein und `http://127.0.0.1:*/**` als Redirect-URL erlaubt sein.
    pub async fn sign_in_google(&self) -> Result<CloudStatus, String> {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
        use rand::distributions::{Alphanumeric, DistString};
        use sha2::{Digest, Sha256};
        let config = self.ready_config()?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("Kein freier Port für die Anmeldung: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let (path, verifier) = {
            let mut rng = rand::thread_rng();
            (
                format!("/auth/{}", Alphanumeric.sample_string(&mut rng, 32)),
                Alphanumeric.sample_string(&mut rng, 64),
            )
        };
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = reqwest::Url::parse(&format!("{}/auth/v1/authorize", config.url))
            .map_err(|e| e.to_string())?;
        url.query_pairs_mut()
            .append_pair("provider", "google")
            .append_pair("redirect_to", &format!("http://127.0.0.1:{port}{path}"))
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "s256");
        open::that(url.as_str()).map_err(|e| format!("Browser ließ sich nicht öffnen: {e}"))?;
        let params = crate::oauth::wait_for_callback(listener, &path, "")
            .await
            .map_err(|_| {
                "Die Google-Anmeldung kam nicht zurück. Bitte erneut versuchen oder mit E-Mail anmelden."
                    .to_string()
            })?;
        if let Some(error) = params
            .get("error_description")
            .or_else(|| params.get("error"))
        {
            return Err(format!("Google-Anmeldung abgebrochen: {error}"));
        }
        let code = params
            .get("code")
            .filter(|c| !c.is_empty())
            .ok_or("Google lieferte keinen Anmeldecode.")?;
        let body = self
            .auth_post(
                &config,
                "token?grant_type=pkce",
                json!({ "auth_code": code, "code_verifier": verifier }),
            )
            .await?;
        let session = session_from(&config.url, &body, "")
            .ok_or("Supabase lieferte keine gültige Anmeldung.")?;
        self.store_session(&session)?;
        self.link(&config, &session)?;
        self.state.lock().unwrap().error.clear();
        nudge();
        self.announce();
        Ok(self.status())
    }

    /// Meldet ab; die Daten auf diesem PC bleiben.
    pub async fn sign_out(&self) {
        if let Some(session) = self.stored_session() {
            let config = self.config();
            if session.url == config.url && !config.key.is_empty() {
                let _ = self
                    .http
                    .post(format!("{}/auth/v1/logout?scope=local", config.url))
                    .header("apikey", &config.key)
                    .bearer_auth(&session.access_token)
                    .timeout(Duration::from_secs(8))
                    .send()
                    .await;
            }
        }
        self.forget_session();
        {
            let mut state = self.state.lock().unwrap();
            state.error.clear();
            state.summary.clear();
        }
        self.announce();
    }

    /// Gültige Anmeldung; erneuert sie kurz vor Ablauf.
    async fn session(&self, config: &CloudConfig) -> Result<Session, String> {
        let _auth = self.auth.lock().await;
        let session = self
            .stored_session()
            .filter(|s| s.url == config.url)
            .ok_or(NOT_SIGNED_IN)?;
        if session.expires_at - 120 > now() {
            return Ok(session);
        }
        self.refresh(config, &session).await
    }

    async fn refresh(&self, config: &CloudConfig, session: &Session) -> Result<Session, String> {
        let response = self
            .http
            .post(format!(
                "{}/auth/v1/token?grant_type=refresh_token",
                config.url
            ))
            .header("apikey", &config.key)
            .json(&json!({ "refresh_token": session.refresh_token }))
            .send()
            .await
            .map_err(|_| OFFLINE.to_string())?;
        let status = response.status().as_u16();
        let body = read_json(response).await;
        if (400..500).contains(&status) && status != 429 {
            // Abgelaufen oder widerrufen: neu anmelden.
            self.forget_session();
            return Err(EXPIRED.into());
        }
        if !(200..300).contains(&status) {
            return Err(auth_error(status, &body));
        }
        let fresh = session_from(&config.url, &body, &session.email)
            .ok_or("Supabase lieferte keine gültige Anmeldung.")?;
        self.store_session(&fresh)?;
        Ok(fresh)
    }

    /// Anfrage an die Datenschnittstelle; erneuert bei 401 einmal die Anmeldung.
    async fn rest(
        &self,
        config: &CloudConfig,
        session: &mut Session,
        build: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder,
    ) -> Result<(u16, Value), String> {
        for attempt in 0..2 {
            let response = build(&self.http)
                .header("apikey", &config.key)
                .bearer_auth(&session.access_token)
                .send()
                .await
                .map_err(|_| OFFLINE.to_string())?;
            let status = response.status().as_u16();
            if status == 401 && attempt == 0 {
                let _auth = self.auth.lock().await;
                // Hat ein anderer Abruf die Anmeldung schon erneuert, gilt seine.
                *session = match self.stored_session().filter(|s| s.url == config.url) {
                    Some(stored) if stored.access_token != session.access_token => stored,
                    _ => self.refresh(config, session).await?,
                };
                continue;
            }
            let body = read_json(response).await;
            if !(200..300).contains(&status) {
                return Err(rest_error(status, &body));
            }
            return Ok((status, body));
        }
        Err(EXPIRED.into())
    }

    async fn pull_page(
        &self,
        config: &CloudConfig,
        session: &mut Session,
        cursor: Option<&Cursor>,
    ) -> Result<Vec<Value>, String> {
        let mut query: Vec<(&str, String)> = vec![
            ("select", "kind,id,changed,deleted,data,updated_at".into()),
            ("order", "updated_at.asc,kind.asc,id.asc".into()),
            ("limit", PAGE.to_string()),
        ];
        if let Some(cursor) = cursor {
            query.push(("or", cursor.filter()));
        }
        let url = format!("{}/rest/v1/{TABLE}", config.url);
        let (_, body) = self
            .rest(config, session, |http| http.get(&url).query(&query))
            .await?;
        body.as_array()
            .cloned()
            .ok_or_else(|| "Supabase lieferte keine gültige Liste.".to_string())
    }

    async fn push(
        &self,
        config: &CloudConfig,
        session: &mut Session,
        records: &[CloudRecord],
    ) -> Result<(), String> {
        let url = format!("{}/rest/v1/{TABLE}?on_conflict=user_id,kind,id", config.url);
        let user = session.user_id.clone();
        let rows: Vec<Value> = records
            .iter()
            .map(|record| {
                let mut row = record.to_remote();
                row["user_id"] = json!(user);
                row
            })
            .collect();
        self.rest(config, session, |http| {
            http.post(&url)
                .header("Prefer", "resolution=merge-duplicates,return=minimal")
                .json(&rows)
        })
        .await
        .map(|_| ())
    }

    fn settings_changed(&self) -> i64 {
        self.db
            .cloud_state("settings_changed")
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    /// Nach dem Speichern der Einstellungen: Änderungen am Profil gehen ins Konto.
    pub fn note_settings(&self, before: &Settings, after: &Settings) {
        if settings_snapshot(before) == settings_snapshot(after) {
            return;
        }
        let _ = self
            .db
            .set_cloud_state("settings_changed", &now_ms().to_string());
        let _ = self.db.set_cloud_state("settings_dirty", "1");
        nudge();
    }

    fn pending_settings(&self) -> Option<CloudRecord> {
        if self
            .db
            .cloud_state("settings_dirty")
            .ok()
            .flatten()
            .as_deref()
            != Some("1")
        {
            return None;
        }
        let data = settings_snapshot(&self.settings.lock().unwrap());
        Some(CloudRecord {
            kind: "settings".into(),
            id: "main".into(),
            changed: self.settings_changed().max(1),
            deleted: false,
            data,
        })
    }

    /// Übernimmt das Profil aus dem Konto, wenn es neuer ist oder hier nie geändert wurde.
    fn apply_settings(&self, record: &CloudRecord) -> Result<bool, String> {
        let local = self.settings_changed();
        if record.id != "main" || record.deleted || (record.changed <= local && local > 1) {
            return Ok(false);
        }
        // None = ungültige Werte im Konto: Das eigene Profil gilt und geht wieder hoch.
        let outcome = {
            let mut current = self.settings.lock().unwrap();
            let mut value = serde_json::to_value(&*current).map_err(|e| e.to_string())?;
            let mut changed = false;
            for key in SYNCED_SETTINGS {
                if let Some(remote) = record.data.get(*key) {
                    // Eine kostenpflichtige Online-Stimme wählt man auf jedem PC selbst.
                    if *key == "tts_engine" && paid_voice_engine(remote) {
                        continue;
                    }
                    if value[*key] != *remote {
                        value[*key] = remote.clone();
                        changed = true;
                    }
                }
            }
            match serde_json::from_value::<Settings>(value)
                .ok()
                .filter(|next| next.validate().is_ok())
            {
                Some(next) if changed => {
                    config::save(&self.settings_path, &next).map_err(|e| e.to_string())?;
                    *current = next;
                    Some(true)
                }
                Some(_) => Some(false),
                None => None,
            }
        };
        let (stamp, dirty) = match outcome {
            Some(_) => (record.changed, "0"),
            None => (record.changed + 1, "1"),
        };
        self.db
            .set_cloud_state("settings_changed", &stamp.to_string())
            .map_err(db_error)?;
        self.db
            .set_cloud_state("settings_dirty", dirty)
            .map_err(db_error)?;
        let changed = outcome == Some(true);
        if changed {
            (self.emit)(UiEvent::SettingsChanged);
        }
        Ok(changed)
    }

    fn settings_pushed(&self, records: &[CloudRecord]) {
        if let Some(record) = records.iter().find(|r| r.kind == "settings") {
            if record.changed == self.settings_changed().max(1) {
                let _ = self.db.set_cloud_state("settings_dirty", "0");
            }
        }
    }

    /// Gleicht jetzt ab: erst holen, dann senden. Wartet auf einen laufenden Abgleich.
    pub async fn sync(&self) -> Result<CloudStatus, String> {
        let _run = self.run.lock().await;
        self.sync_locked().await
    }

    async fn sync_locked(&self) -> Result<CloudStatus, String> {
        self.state.lock().unwrap().syncing = true;
        self.announce();
        let result = self.sync_inner().await;
        {
            let mut state = self.state.lock().unwrap();
            state.syncing = false;
            match &result {
                Ok(summary) => {
                    state.last_sync = now();
                    state.error.clear();
                    state.summary = summary.clone();
                    let _ = self
                        .db
                        .set_cloud_state("last_sync", &state.last_sync.to_string());
                }
                Err(error) => state.error = error.clone(),
            }
        }
        self.announce();
        result.map(|_| self.status())
    }

    async fn sync_inner(&self) -> Result<String, String> {
        let config = self.ready_config()?;
        let mut session = self.session(&config).await?;
        self.link(&config, &session)?;
        self.db.cloud_assign_ids().map_err(db_error)?;
        let open = || *self.open_conversation.lock().unwrap();

        // Holen: alles, was sich seit dem letzten Abgleich im Konto geändert hat.
        let mut cursor: Option<Cursor> = self
            .db
            .cloud_state("cursor")
            .map_err(db_error)?
            .and_then(|text| serde_json::from_str(&text).ok());
        let mut applied = 0usize;
        loop {
            let start = cursor.clone();
            let rows = self
                .pull_page(&config, &mut session, cursor.as_ref())
                .await?;
            for row in &rows {
                if let Some(record) = CloudRecord::from_remote(row) {
                    let changed = if record.kind == "settings" {
                        self.apply_settings(&record)?
                    } else {
                        self.db.cloud_apply(&record, open()).map_err(db_error)?
                    };
                    applied += usize::from(changed);
                }
                if let Some(next) = Cursor::from_row(row) {
                    cursor = Some(next);
                }
            }
            if let Some(cursor) = &cursor {
                let text = serde_json::to_string(cursor).map_err(|e| e.to_string())?;
                self.db.set_cloud_state("cursor", &text).map_err(db_error)?;
            }
            // Volle Seite ohne Fortschritt: abbrechen statt endlos dieselbe Seite holen.
            if rows.len() < PAGE || cursor == start {
                break;
            }
        }

        // Senden: lokale Änderungen und Löschmarken.
        let mut pushed = 0usize;
        let mut settings = self.pending_settings();
        for _ in 0..1000 {
            let mut records = self.db.cloud_pending(PUSH_ROWS).map_err(db_error)?;
            let full = records.len() >= PUSH_ROWS;
            records.extend(settings.take());
            if records.is_empty() {
                break;
            }
            for chunk in chunks(&records) {
                self.push(&config, &mut session, chunk).await?;
                self.db.cloud_mark_pushed(chunk).map_err(db_error)?;
                self.settings_pushed(chunk);
            }
            pushed += records.len();
            if !full {
                break;
            }
        }
        self.db
            .cloud_prune_conversations(open())
            .map_err(db_error)?;
        Ok(match (applied, pushed) {
            (0, 0) => "Alles auf dem neuesten Stand.".into(),
            (0, sent) => format!("{sent} Änderungen gesichert."),
            (got, 0) => format!("{got} Änderungen übernommen."),
            (got, sent) => format!("{sent} Änderungen gesichert, {got} übernommen."),
        })
    }

    /// Löscht das Konto samt allen Daten im Projekt; die Daten auf diesem PC bleiben.
    pub async fn delete_account(&self) -> Result<CloudStatus, String> {
        let config = self.ready_config()?;
        let _run = self.run.lock().await;
        let mut session = self.session(&config).await?;
        let url = format!("{}/rest/v1/rpc/james_delete_account", config.url);
        self.rest(&config, &mut session, |http| {
            http.post(&url).json(&json!({}))
        })
        .await?;
        self.forget_session();
        let _ = self.db.set_cloud_state("account", "");
        self.announce();
        Ok(self.status())
    }

    /// Hintergrund: gleicht kurz nach lokalen Änderungen und alle fünf Minuten ab, wenn angemeldet.
    pub async fn run(self: Arc<Self>) {
        tokio::time::sleep(Duration::from_secs(10)).await;
        loop {
            let config = self.config();
            let ready = config.auto
                && !config.url.is_empty()
                && self
                    .stored_session()
                    .is_some_and(|session| session.url == config.url);
            let due = {
                let state = self.state.lock().unwrap();
                now() - state.last_sync >= AUTO_EVERY
            };
            let waiting = self
                .db
                .cloud_counts()
                .map(|(_, pending)| pending > 0)
                .unwrap_or(false)
                || self.pending_settings().is_some();
            if ready && (due || waiting) {
                if let Ok(_run) = self.run.try_lock() {
                    let _ = self.sync_locked().await;
                }
            }
            tokio::select! {
                _ = WAKE.notified() => tokio::time::sleep(Duration::from_secs(8)).await,
                _ = tokio::time::sleep(CHECK_EVERY) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_migration_matches_schema() {
        // `supabase db push` nutzt die Migration, der Knopf „SQL kopieren“ schema.sql: beide gleich halten.
        let migration = include_str!("../../supabase/migrations/20261207000000_james_records.sql");
        assert_eq!(
            migration.replace("\r\n", "\n"),
            SCHEMA_SQL.replace("\r\n", "\n")
        );
    }

    #[test]
    fn accepts_only_https_project_addresses() {
        assert_eq!(
            clean_url(" https://abcd.supabase.co/ ").unwrap(),
            "https://abcd.supabase.co"
        );
        assert_eq!(
            clean_url("https://db.example.org:8443").unwrap(),
            "https://db.example.org:8443"
        );
        for bad in [
            "http://abcd.supabase.co",
            "https://abcd.supabase.co/rest/v1",
            "https://user:pw@abcd.supabase.co",
            "https://abcd.supabase.co?x=1",
            "abcd.supabase.co",
            "",
        ] {
            assert!(clean_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn refuses_secret_keys() {
        let jwt = |role: &str| {
            let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(format!("{{\"role\":\"{role}\",\"iss\":\"supabase\"}}"));
            format!("eyJhbGciOiJIUzI1NiJ9.{payload}.c2ln")
        };
        assert!(check_key(&jwt("anon")).is_ok());
        assert!(check_key("sb_publishable_abc123").is_ok());
        assert!(check_key(&jwt("service_role"))
            .unwrap_err()
            .contains("geheimer"));
        assert!(check_key("sb_secret_abc123")
            .unwrap_err()
            .contains("geheimer"));
        assert!(check_key("irgendwas").is_err());
        assert!(check_key("sb_publishable_ab c").is_err());
        assert!(check_key("").is_err());
    }

    #[test]
    fn checks_email_and_password() {
        assert_eq!(
            clean_email(" Vater@Example.AT ").unwrap(),
            "vater@example.at"
        );
        for bad in [
            "vater",
            "vater@",
            "@example.at",
            "a@b",
            "a b@c.de",
            "a@.de",
            "a@b@c.de",
        ] {
            assert!(clean_email(bad).is_err(), "{bad}");
        }
        assert!(check_password("kurz", true).is_err());
        assert!(check_password("kurz", false).is_ok());
        assert!(check_password("lang genug!", true).is_ok());
        assert!(check_password("", false).is_err());
        assert!(check_password("a\u{0}b", false).is_err());
    }

    #[test]
    fn explains_auth_and_data_errors() {
        assert_eq!(
            auth_error(
                400,
                &json!({"code": 400, "error_code": "invalid_credentials", "msg": "Invalid login credentials"})
            ),
            "E-Mail oder Passwort stimmt nicht."
        );
        assert_eq!(
            auth_error(
                400,
                &json!({"error": "invalid_grant", "error_description": "Invalid login credentials"})
            ),
            "E-Mail oder Passwort stimmt nicht."
        );
        assert!(
            auth_error(400, &json!({"error_code": "email_not_confirmed"})).contains("bestätige")
        );
        assert!(
            auth_error(422, &json!({"msg": "User already registered"})).contains("schon ein Konto")
        );
        assert!(auth_error(429, &json!({})).contains("Zu viele"));
        assert_eq!(auth_error(500, &Value::Null), "Supabase meldet HTTP 500.");
        assert_eq!(
            rest_error(404, &json!({"code": "PGRST205"})),
            SCHEMA_MISSING
        );
        assert_eq!(rest_error(401, &json!({})), EXPIRED);
        assert!(rest_error(403, &json!({"code": "42501"})).contains("Zeilenschutz"));
    }

    #[test]
    fn reads_sessions_without_leaking_tokens() {
        let body = json!({"access_token": "a", "refresh_token": "r", "expires_in": 3600,
                          "user": {"id": "u1", "email": "vater@example.at"}});
        let session = session_from("https://x.supabase.co", &body, "").unwrap();
        assert_eq!(session.user_id, "u1");
        assert!(session.expires_at > now());
        assert!(
            session_from("https://x.supabase.co", &json!({"user": {"id": "u1"}}), "").is_none()
        );
        let status = CloudStatus {
            signed_in: true,
            email: session.email.clone(),
            ..CloudStatus::default()
        };
        let shown = serde_json::to_string(&status).unwrap();
        assert!(!shown.contains("refresh") && !shown.contains("access"));
    }

    #[test]
    fn cursor_pages_without_gaps() {
        let row = json!({"kind": "memory", "id": "abc", "changed": 5, "updated_at": "2026-12-07T10:15:30.123456+00:00"});
        let cursor = Cursor::from_row(&row).unwrap();
        let at = "\"2026-12-07T10:15:30.123456+00:00\"";
        assert_eq!(
            cursor.filter(),
            format!("(updated_at.gt.{at},and(updated_at.eq.{at},kind.gt.\"memory\"),and(updated_at.eq.{at},kind.eq.\"memory\",id.gt.\"abc\"))")
        );
        let odd =
            Cursor::from_row(&json!({"kind": "memory", "id": "a\"b", "updated_at": "x"})).unwrap();
        assert!(odd.filter().contains("id.gt.\"ab\""));
        assert!(Cursor::from_row(&json!({"kind": "memory", "id": "abc"})).is_none());
    }

    #[test]
    fn splits_large_uploads() {
        let record = |size: usize| CloudRecord {
            kind: "note".into(),
            id: "a".into(),
            changed: 1,
            deleted: false,
            data: json!({"text": "x".repeat(size)}),
        };
        let records = vec![
            record(PUSH_BYTES - 100),
            record(10),
            record(10),
            record(PUSH_BYTES),
        ];
        let parts = chunks(&records);
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            vec![1, 2, 1]
        );
        assert!(chunks(&[]).is_empty());
    }

    #[test]
    fn profile_settings_only() {
        let mut settings = Settings {
            user_name: "Franz".into(),
            ..Settings::default()
        };
        let snapshot = settings_snapshot(&settings);
        assert_eq!(snapshot["user_name"], "Franz");
        assert!(snapshot.get("connectors").is_none());
        assert!(snapshot.get("tool_permissions").is_none());
        assert!(snapshot.get("provider").is_none());
        settings.provider = "ollama".into();
        assert_eq!(settings_snapshot(&settings), snapshot);
    }

    #[test]
    fn paid_voices_stay_on_their_pc() {
        assert!(paid_voice_engine(&json!("openai")));
        assert!(paid_voice_engine(&json!("google")));
        for free in ["james", "martin", "qwen", "system", ""] {
            assert!(!paid_voice_engine(&json!(free)));
        }
        assert!(!paid_voice_engine(&Value::Null));
    }

    /// Nachgebautes Supabase: Anmeldung, Holen mit Seitenmarke und Hochladen mit Zeilenschutz.
    async fn fake_supabase() -> (String, Arc<Mutex<Vec<Value>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let rows: Arc<Mutex<Vec<Value>>> = Arc::default();
        let shared = rows.clone();
        tokio::spawn(async move {
            let mut clock = 0u64;
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut data = Vec::new();
                let mut buffer = [0u8; 65536];
                let (head, body) = loop {
                    let read = socket.read(&mut buffer).await.unwrap();
                    data.extend_from_slice(&buffer[..read]);
                    let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&data[..end]).to_string();
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if data.len() >= end + 4 + length {
                        break (head, data[end + 4..end + 4 + length].to_vec());
                    }
                };
                let (status, reply) = answer(&head, &body, &shared, &mut clock);
                let text = reply.to_string();
                let response = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });
        (url, rows)
    }

    fn answer(head: &str, body: &[u8], rows: &Mutex<Vec<Value>>, clock: &mut u64) -> (u16, Value) {
        let lower = head.to_lowercase();
        assert!(
            lower.contains("apikey: sb_publishable_test"),
            "Schlüssel fehlt"
        );
        let target = head.split(' ').nth(1).unwrap();
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let params: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes())
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let user = lower
            .lines()
            .find_map(|l| l.strip_prefix("authorization: bearer token-"))
            .map(|email| format!("user-{email}"));
        let order = |row: &Value| {
            (
                row["updated_at"].as_str().unwrap().to_string(),
                row["kind"].as_str().unwrap().to_string(),
                row["id"].as_str().unwrap().to_string(),
            )
        };
        match (head.split(' ').next().unwrap(), path) {
            ("POST", "/auth/v1/token") => {
                let request: Value = serde_json::from_slice(body).unwrap();
                if request["password"] != "geheim123" {
                    return (
                        400,
                        json!({"error_code": "invalid_credentials", "msg": "Invalid login credentials"}),
                    );
                }
                let email = request["email"].as_str().unwrap();
                (
                    200,
                    json!({"access_token": format!("token-{email}"), "refresh_token": "r", "expires_in": 3600,
                             "user": {"id": format!("user-{email}"), "email": email}}),
                )
            }
            ("GET", "/rest/v1/james_records") => {
                let user = user.expect("Anmeldung fehlt");
                let after = params.iter().find(|(k, _)| k == "or").map(|(_, filter)| {
                    let quoted: Vec<&str> = filter.split('"').skip(1).step_by(2).collect();
                    (
                        quoted[0].to_string(),
                        quoted[2].to_string(),
                        quoted[5].to_string(),
                    )
                });
                let mut list: Vec<Value> = rows
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|row| row["user_id"] == user.as_str())
                    .filter(|row| after.as_ref().is_none_or(|after| order(row) > *after))
                    .cloned()
                    .collect();
                list.sort_by_key(order);
                list.truncate(PAGE);
                (200, Value::Array(list))
            }
            ("POST", "/rest/v1/james_records") => {
                let user = user.expect("Anmeldung fehlt");
                assert!(lower.contains("prefer: resolution=merge-duplicates"));
                let mut stored = rows.lock().unwrap();
                for row in serde_json::from_slice::<Vec<Value>>(body).unwrap() {
                    if row["user_id"] != user.as_str() {
                        return (403, json!({"code": "42501"}));
                    }
                    let same = |r: &Value| {
                        r["user_id"] == row["user_id"]
                            && r["kind"] == row["kind"]
                            && r["id"] == row["id"]
                    };
                    if stored
                        .iter()
                        .any(|r| same(r) && r["changed"].as_i64() > row["changed"].as_i64())
                    {
                        continue;
                    }
                    stored.retain(|r| !same(r));
                    *clock += 1;
                    let mut row = row;
                    row["updated_at"] = json!(format!("2026-12-07T10:00:00.{clock:06}+00:00"));
                    stored.push(row);
                }
                (201, Value::Null)
            }
            other => panic!("Unerwartete Anfrage: {other:?}"),
        }
    }

    fn device(url: &str, name: &str) -> (Arc<Cloud>, Arc<Db>) {
        let dir = std::env::temp_dir().join(format!("james-cloud-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let config = json!({"url": url, "key": "sb_publishable_test", "auto": false});
        std::fs::write(dir.join("cloud.json"), config.to_string()).unwrap();
        let db = Arc::new(Db::memory().unwrap());
        let cloud = Cloud::new(
            dir.join("cloud.json"),
            Arc::new(Secrets::memory()),
            db.clone(),
            reqwest::Client::builder().no_proxy().build().unwrap(),
            Arc::new(Mutex::new(Settings::default())),
            dir.join("settings.json"),
            Arc::new(Mutex::new(None)),
            Arc::new(|_| {}),
        );
        (Arc::new(cloud), db)
    }

    #[tokio::test]
    async fn two_devices_share_data_through_the_account() {
        use crate::db::Table;
        let (url, rows) = fake_supabase().await;
        let (a, db_a) = device(&url, "a");
        db_a.add_text(Table::Memory, "Mag Marillenknödel").unwrap();
        db_a.save_exchange(None, "Wie heißt du?", "James.").unwrap();
        assert_eq!(a.sync().await.unwrap_err(), NOT_SIGNED_IN);
        assert_eq!(
            a.sign_in("vater@example.at", "falsch").await.unwrap_err(),
            "E-Mail oder Passwort stimmt nicht."
        );
        let status = a.sign_in("Vater@Example.at", "geheim123").await.unwrap();
        assert!(status.signed_in);
        assert_eq!(status.email, "vater@example.at");
        let status = a.sync().await.unwrap();
        assert_eq!(status.error, "");
        assert_eq!(status.pending, 0);
        assert!(status.last_sync > 0);
        assert_eq!(
            rows.lock().unwrap().len(),
            3,
            "Gedächtnis, Gespräch und Profil"
        );

        let (b, db_b) = device(&url, "b");
        db_b.add_text(Table::Notes, "Vom zweiten PC").unwrap();
        b.sign_in("vater@example.at", "geheim123").await.unwrap();
        b.sync().await.unwrap();
        assert_eq!(db_b.list_memory().unwrap()[0].1, "Mag Marillenknödel");
        let chat = db_b.list_conversations().unwrap()[0]["id"]
            .as_i64()
            .unwrap();
        assert_eq!(db_b.conversation_messages(chat).unwrap().len(), 2);

        // Löschen auf einem Gerät löscht auch auf dem anderen; Neues kommt dazu.
        let fact = db_b.list_memory().unwrap()[0].0;
        db_b.delete(Table::Memory, fact).unwrap();
        b.sync().await.unwrap();
        a.sync().await.unwrap();
        assert!(db_a.list_memory().unwrap().is_empty());
        assert_eq!(db_a.list_notes().unwrap()[0]["text"], "Vom zweiten PC");
        assert_eq!(a.status().pending, 0);

        // Abmelden vergisst die Anmeldung, die Daten bleiben.
        a.sign_out().await;
        assert!(!a.status().signed_in);
        assert_eq!(db_a.list_notes().unwrap().len(), 1);
    }
}
