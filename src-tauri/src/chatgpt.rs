use crate::network::ResponseExt;
use crate::secrets::Secrets;
use anyhow::{bail, Context};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

const ISSUER: &str = "https://auth.openai.com";
const RESOURCE: &str = "https://api.openai.com/v1";
const TOKEN_URL: &str = "https://auth.openai.com/api/accounts/oauth/token";

#[derive(Serialize, Deserialize)]
struct Session {
    client_id: String,
    subject: String,
    email: String,
    access_token: String,
    refresh_token: String,
    id_token: String,
    expires_at: i64,
    scope: String,
}
fn random() -> String {
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}
fn str_field<'a>(v: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .with_context(|| format!("OpenAI-Antwort ohne {key}"))
}

async fn verify_id(
    http: &reqwest::Client,
    jwt: &str,
    client_id: &str,
    nonce: &str,
) -> anyhow::Result<Value> {
    let parts: Vec<_> = jwt.split('.').collect();
    if parts.len() != 3 {
        bail!("Ungültiges ID-Token");
    }
    let header: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0])?)?;
    if header["alg"] != "RS256" {
        bail!("Nicht unterstützter ID-Token-Signaturalgorithmus");
    }
    let kid = str_field(&header, "kid")?;
    let keys: Value = http
        .get("https://auth.openai.com/.well-known/jwks.json")
        .send()
        .await?
        .error_for_status()?
        .bounded_json()
        .await?;
    let key = keys["keys"]
        .as_array()
        .and_then(|keys| {
            keys.iter().find(|k| {
                k["kid"] == kid && k["kty"] == "RSA" && (k["alg"].is_null() || k["alg"] == "RS256")
            })
        })
        .context("OpenAI-Signaturschlüssel nicht gefunden")?;
    let n = URL_SAFE_NO_PAD.decode(str_field(key, "n")?)?;
    let e = URL_SAFE_NO_PAD.decode(str_field(key, "e")?)?;
    let signature = URL_SAFE_NO_PAD.decode(parts[2])?;
    let signed = format!("{}.{}", parts[0], parts[1]);
    ring::signature::RsaPublicKeyComponents { n: &n, e: &e }
        .verify(
            &ring::signature::RSA_PKCS1_2048_8192_SHA256,
            signed.as_bytes(),
            &signature,
        )
        .map_err(|_| anyhow::anyhow!("Ungültige ID-Token-Signatur"))?;
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1])?)?;
    let audience = claims["aud"].as_str() == Some(client_id)
        || claims["aud"]
            .as_array()
            .map(|a| a.iter().any(|v| v.as_str() == Some(client_id)))
            .unwrap_or(false);
    let multiple_audiences = claims["aud"]
        .as_array()
        .map(|a| a.len() > 1)
        .unwrap_or(false);
    if claims["iss"] != ISSUER
        || !audience
        || (multiple_audiences && claims["azp"].as_str() != Some(client_id))
        || claims["nonce"] != nonce
        || claims["exp"].as_i64().unwrap_or(0) <= chrono::Utc::now().timestamp()
        || claims["sub"].as_str().unwrap_or("").is_empty()
    {
        bail!("ID-Token-Prüfung fehlgeschlagen");
    }
    Ok(claims)
}

pub async fn connect(
    http: &reqwest::Client,
    secrets: &Secrets,
    host_id: &str,
    existing_client: &str,
) -> anyhow::Result<String> {
    let existing: Option<Session> = secrets
        .get("chatgpt_session")
        .and_then(|s| serde_json::from_str(&s).ok());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let redirect = format!(
        "http://127.0.0.1:{}/auth/callback",
        listener.local_addr()?.port()
    );
    let state = random();
    let nonce = random();
    let verifier = random();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let new_registration = existing_client.is_empty();
    let client = if new_registration {
        "dynamic_agent_client"
    } else {
        existing_client
    };
    let mut url = reqwest::Url::parse("https://auth.openai.com/api/accounts/authorize")?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("client_id", client)
            .append_pair("ext_agent_host_id", host_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect)
            .append_pair(
                "scope",
                "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
            )
            .append_pair("resource", RESOURCE)
            .append_pair("state", &state)
            .append_pair("nonce", &nonce)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &challenge);
        if new_registration {
            q.append_pair("agent_name_hint", "Jarvis");
        }
        if let Some(session) = &existing {
            if session.client_id == client {
                q.append_pair("id_token_hint", &session.id_token);
            }
        }
    }
    open::that(url.as_str())?;
    let params = crate::oauth::wait_for_callback(listener, "/auth/callback", &state).await?;
    if let Some(error) = params.get("error") {
        bail!("ChatGPT-Anmeldung abgebrochen: {error}");
    }
    let issued = params
        .get("client_id")
        .map(String::as_str)
        .unwrap_or(if new_registration { "" } else { client });
    if issued.is_empty()
        || issued == "dynamic_agent_client"
        || (!new_registration && issued != client)
    {
        bail!("Ungültige Client-ID im ChatGPT-Rückruf");
    }
    let code = params
        .get("code")
        .filter(|code| !code.is_empty())
        .context("ChatGPT lieferte keinen Autorisierungscode")?;
    let response = http
        .post(TOKEN_URL)
        .form(&[
            ("grant_type", "authorization_code"),
            ("client_id", issued),
            ("code", code.as_str()),
            ("code_verifier", &verifier),
            ("redirect_uri", &redirect),
            ("resource", RESOURCE),
        ])
        .send()
        .await?;
    let status = response.status();
    let body: Value = response.bounded_json().await?;
    if !status.is_success() {
        bail!(
            "ChatGPT-Anmeldung ({status}): {}",
            body["error_description"]
                .as_str()
                .or_else(|| body["error"].as_str())
                .unwrap_or("Token-Austausch fehlgeschlagen")
        );
    }
    let id_token = str_field(&body, "id_token")?;
    let claims = verify_id(http, id_token, issued, &nonce).await?;
    let subject = str_field(&claims, "sub")?;
    if let Some(ref old) = existing {
        if old.client_id == issued && old.subject != subject {
            bail!("Das angemeldete Konto passt nicht zur gespeicherten Registrierung.");
        }
    }
    let scope = str_field(&body, "scope")?;
    if !scope
        .split_whitespace()
        .any(|s| s == "chatgpt.tokens.use.direct")
    {
        bail!("Die Nutzung des ChatGPT-Plans wurde nicht freigegeben.");
    }
    let session = Session {
        client_id: issued.into(),
        subject: subject.into(),
        email: claims["email"].as_str().unwrap_or("").into(),
        access_token: str_field(&body, "access_token")?.into(),
        refresh_token: str_field(&body, "refresh_token")?.into(),
        id_token: id_token.into(),
        expires_at: chrono::Utc::now().timestamp() + body["expires_in"].as_i64().unwrap_or(3600),
        scope: scope.into(),
    };
    secrets.set("chatgpt_session", &serde_json::to_string(&session)?)?;
    Ok(issued.into())
}

pub async fn access_token(http: &reqwest::Client, secrets: &Secrets) -> anyhow::Result<String> {
    let raw = secrets
        .get("chatgpt_session")
        .context("Bitte zuerst mit ChatGPT anmelden.")?;
    let mut session: Session = serde_json::from_str(&raw)?;
    if !session
        .scope
        .split_whitespace()
        .any(|s| s == "chatgpt.tokens.use.direct")
    {
        bail!("ChatGPT-Plannutzung ist nicht freigegeben.");
    }
    if chrono::Utc::now().timestamp() >= session.expires_at - 120 {
        let response = http
            .post(TOKEN_URL)
            .form(&[
                ("grant_type", "refresh_token"),
                ("client_id", session.client_id.as_str()),
                ("refresh_token", session.refresh_token.as_str()),
                ("resource", RESOURCE),
            ])
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.bounded_json().await?;
        if !status.is_success() {
            bail!(
                "ChatGPT-Sitzung ({status}): {}",
                body["error_description"]
                    .as_str()
                    .or_else(|| body["error"].as_str())
                    .unwrap_or("Erneuerung fehlgeschlagen")
            );
        }
        session.access_token = str_field(&body, "access_token")?.into();
        if let Some(token) = body["refresh_token"].as_str() {
            session.refresh_token = token.into();
        }
        if let Some(scope) = body["scope"].as_str() {
            session.scope = scope.into();
        }
        session.expires_at =
            chrono::Utc::now().timestamp() + body["expires_in"].as_i64().unwrap_or(3600);
        secrets.set("chatgpt_session", &serde_json::to_string(&session)?)?;
    }
    if !session
        .scope
        .split_whitespace()
        .any(|s| s == "chatgpt.tokens.use.direct")
    {
        bail!("ChatGPT-Plannutzung ist nicht mehr freigegeben.");
    }
    Ok(session.access_token)
}

pub async fn disconnect(http: &reqwest::Client, secrets: &Secrets) -> anyhow::Result<()> {
    let session = secrets
        .get("chatgpt_session")
        .and_then(|s| serde_json::from_str::<Session>(&s).ok());
    let revoked = if let Some(s) = session {
        http.post("https://auth.openai.com/api/accounts/oauth/revoke")
            .form(&[
                ("token", s.refresh_token.as_str()),
                ("token_type_hint", "refresh_token"),
                ("client_id", s.client_id.as_str()),
            ])
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    } else {
        true
    };
    secrets.set("chatgpt_session", "")?;
    if !revoked {
        bail!("Lokal abgemeldet; Widerruf bei OpenAI konnte nicht bestätigt werden.");
    }
    Ok(())
}
