//! Prüft einen Schlüssel bei genau dem gewählten Anbieter, ohne ihn zu protokollieren.

use anyhow::{bail, Result};
use std::time::Duration;

fn endpoint(provider: &str) -> Result<&'static str> {
    match provider {
        "openai" => Ok("https://api.openai.com/v1/models"),
        "anthropic" => Ok("https://api.anthropic.com/v1/models"),
        "gemini" => Ok("https://generativelanguage.googleapis.com/v1beta/models"),
        "github" => Ok("https://api.github.com/user"),
        "dodo" => Ok("https://live.dodopayments.com/products?page_size=1"),
        "stripe" => Ok("https://api.stripe.com/v1/balance"),
        _ => bail!("Unbekannter Anbieter für die Schlüsselprüfung."),
    }
}

fn status_result(status: reqwest::StatusCode) -> Result<()> {
    match status.as_u16() {
        200..=299 => Ok(()),
        400 => bail!("Der Anbieter konnte die Anfrage nicht verarbeiten. Bitte prüfen, ob der API-Schlüssel vollständig und für diesen Anbieter erstellt wurde."),
        401 | 403 => bail!("Der Anbieter hat den Schlüssel oder seine Berechtigung abgelehnt. Bitte Schlüssel, Konto und Zugriff auf die Modellliste prüfen."),
        429 => bail!("Der Anbieter begrenzt gerade die Anfragen. Bitte etwas warten und erneut prüfen."),
        500..=599 => bail!("Der Anbieter ist gerade nicht erreichbar. Bitte später erneut prüfen."),
        _ => bail!("Die Schlüsselprüfung ist fehlgeschlagen (HTTP {}). Bitte Konto und Berechtigungen prüfen.", status.as_u16()),
    }
}

pub async fn check(http: &reqwest::Client, provider: &str, key: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() || key.len() > 4096 || key.chars().any(char::is_control) {
        bail!("Bitte einen gültigen API-Schlüssel ohne Zeilenumbrüche eingeben.");
    }
    // Gumroad erwartet den Schlüssel als Formularfeld und meldet Fehler im Text der Antwort.
    if provider == "gumroad" {
        return crate::gumroad::Gumroad { http, token: key }
            .check_token()
            .await;
    }
    if provider == "stripe" {
        if let Some(problem) = crate::stripe::key_problem(key) {
            bail!(problem);
        }
    }
    let url = endpoint(provider)?;
    let request = http.get(url).timeout(Duration::from_secs(15));
    let request = match provider {
        "openai" | "dodo" | "stripe" => request.bearer_auth(key),
        "anthropic" => request
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01"),
        "gemini" => request.header("x-goog-api-key", key),
        "github" => request
            .bearer_auth(key)
            .header("User-Agent", "James-Desktop")
            .header("Accept", "application/vnd.github+json"),
        _ => unreachable!(),
    };
    let response = request.send().await.map_err(|_| {
        anyhow::anyhow!("Der Anbieter konnte nicht erreicht werden. Bitte Internetverbindung prüfen und erneut versuchen.")
    })?;
    status_result(response.status())?;
    // Klassische GitHub-Schlüssel nennen ihre Rechte; ohne „public_repo“ kann der Autopilot nichts einreichen.
    if provider == "github" {
        if let Some(scopes) = response
            .headers()
            .get("x-oauth-scopes")
            .and_then(|v| v.to_str().ok())
        {
            if !scopes.contains("repo") {
                bail!("Der GitHub-Schlüssel braucht das Recht „public_repo“.");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_providers_have_fixed_https_endpoints() {
        for provider in ["openai", "anthropic", "gemini", "github"] {
            assert!(endpoint(provider).unwrap().starts_with("https://"));
        }
        assert!(endpoint("https://example.com").is_err());
    }

    #[test]
    fn key_check_reports_auth_rate_and_service_errors() {
        assert!(status_result(reqwest::StatusCode::OK).is_ok());
        assert!(status_result(reqwest::StatusCode::BAD_REQUEST)
            .unwrap_err()
            .to_string()
            .contains("Schlüssel vollständig"));
        assert!(status_result(reqwest::StatusCode::UNAUTHORIZED)
            .unwrap_err()
            .to_string()
            .contains("abgelehnt"));
        assert!(status_result(reqwest::StatusCode::TOO_MANY_REQUESTS)
            .unwrap_err()
            .to_string()
            .contains("warten"));
        assert!(status_result(reqwest::StatusCode::SERVICE_UNAVAILABLE)
            .unwrap_err()
            .to_string()
            .contains("später"));
    }
}
