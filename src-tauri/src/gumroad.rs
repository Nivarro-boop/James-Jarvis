//! Gumroad: Produktentwürfe anlegen und Verkäufe holen. Gleiches Verhalten wie früher native/src/gumroad.cpp.
//! James legt nur unveröffentlichte Entwürfe an; veröffentlichen klickt der Mensch selbst in Gumroad.

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;

const API: &str = "https://api.gumroad.com/v2";
/// Teile eines Uploads sind je 100 MB groß; Produkte der Money Engine bestehen aus einem Teil.
const PART: usize = 100 * 1024 * 1024;

/// Formular-Kodierung; eckige Klammern in Schlüsseln wie files[][url] bleiben lesbar.
pub fn form_encode(fields: &[(String, String)]) -> String {
    fields
        .iter()
        .map(|(key, value)| {
            let name: String = key
                .chars()
                .map(|c| {
                    if c == '[' || c == ']' {
                        c.to_string()
                    } else {
                        urlencoding::encode(&c.to_string()).into_owned()
                    }
                })
                .collect();
            format!("{name}={}", urlencoding::encode(value))
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// Text in HTML-Absätze: Leerzeilen trennen Absätze, einfache Umbrüche werden zu <br>.
pub fn paragraphs_html(text: &str) -> String {
    let text = text.replace('\r', "");
    let mut out = String::new();
    for paragraph in text.split("\n\n") {
        let t = paragraph.trim();
        if t.is_empty() {
            continue;
        }
        let mut escaped = String::new();
        for c in t.chars() {
            match c {
                '<' => escaped.push_str("&lt;"),
                '>' => escaped.push_str("&gt;"),
                '&' => escaped.push_str("&amp;"),
                '"' => escaped.push_str("&quot;"),
                '\n' => escaped.push_str("<br>"),
                c => escaped.push(c),
            }
        }
        out.push_str(&format!("<p>{escaped}</p>"));
    }
    out
}

fn text_of(object: &Value, key: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Prüft eine Gumroad-Antwort; Fehler sind Meldungen für den Nutzer.
pub fn check(body: &Value, status: u16) -> Result<()> {
    if status == 401 {
        bail!("Gumroad hat den Zugangsschlüssel abgelehnt.");
    }
    if status == 429 {
        bail!("Gumroad bittet um eine Pause (zu viele Anfragen). Später erneut versuchen.");
    }
    if !body.is_object() {
        bail!("Gumroad hat keine gültige Antwort geliefert (HTTP {status}).");
    }
    if body["success"].as_bool() != Some(true) {
        let message = text_of(body, "message");
        if message.is_empty() {
            bail!("Gumroad: Anfrage fehlgeschlagen (HTTP {status}).");
        }
        bail!("Gumroad: {}", message.chars().take(300).collect::<String>());
    }
    Ok(())
}

/// Verkaufsstand je Gumroad-Produkt: sales_count, sales_usd_cents, published, short_url.
pub fn sales_of(body: &Value) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for p in body["products"].as_array().into_iter().flatten() {
        let Some(id) = p["id"].as_str() else {
            continue;
        };
        let number = |key: &str| p[key].as_i64().unwrap_or(0);
        out.insert(
            id.to_string(),
            json!({
                "sales_count": number("sales_count"),
                "sales_usd_cents": number("sales_usd_cents"),
                "published": p["published"].as_bool().unwrap_or(false),
                "short_url": text_of(p, "short_url"),
            }),
        );
    }
    out
}

pub struct Gumroad<'a> {
    pub http: &'a reqwest::Client,
    pub token: &'a str,
}

impl Gumroad<'_> {
    async fn call(&self, method: &str, path: &str, fields: Vec<(String, String)>) -> Result<Value> {
        let mut all = vec![("access_token".to_string(), self.token.to_string())];
        all.extend(fields);
        let url = format!("{API}{path}");
        let request = if method == "GET" {
            self.http.get(format!("{url}?{}", form_encode(&all)))
        } else {
            self.http
                .post(url)
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(form_encode(&all))
        };
        let response = request
            .header("User-Agent", "James-Desktop")
            .timeout(Duration::from_secs(60))
            .send()
            .await
            // Die Adresse enthält den Schlüssel; sie darf nicht in der Meldung landen.
            .map_err(|_| {
                anyhow!("Gumroad ist nicht erreichbar. Bitte Internetverbindung prüfen.")
            })?;
        let status = response.status().as_u16();
        let bytes = response.bytes().await.unwrap_or_default();
        let body = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        check(&body, status)?;
        Ok(body)
    }

    pub async fn check_token(&self) -> Result<()> {
        self.call("GET", "/user", Vec::new()).await.map(|_| ())
    }

    /// Lädt eine Datei hoch und liefert ihre Gumroad-Adresse.
    pub async fn upload(&self, filename: &str, bytes: Vec<u8>) -> Result<String> {
        let presign = self
            .call(
                "POST",
                "/files/presign",
                vec![
                    ("filename".into(), filename.into()),
                    ("file_size".into(), bytes.len().to_string()),
                ],
            )
            .await?;
        let upload_id = text_of(&presign, "upload_id");
        let key = text_of(&presign, "key");
        let parts = presign["parts"].as_array().cloned().unwrap_or_default();
        if upload_id.is_empty() || key.is_empty() || parts.is_empty() {
            bail!("Gumroad hat keinen Upload vorbereitet.");
        }
        let mut done = Vec::new();
        for part in &parts {
            let number = part["part_number"].as_i64().unwrap_or(0);
            let url = text_of(part, "presigned_url");
            if number < 1 || !url.starts_with("https://") {
                bail!("Gumroad lieferte eine ungültige Upload-Adresse.");
            }
            let offset = (number as usize - 1).saturating_mul(PART);
            if offset > bytes.len() {
                break;
            }
            let end = (offset + PART).min(bytes.len());
            let response = self
                .http
                .put(&url)
                .body(bytes[offset..end].to_vec())
                .timeout(Duration::from_secs(120))
                .send()
                .await
                .map_err(|_| anyhow!("Hochladen zu Gumroad fehlgeschlagen (keine Verbindung)."))?;
            let status = response.status();
            let etag = response
                .headers()
                .get("etag")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            if !status.is_success() || etag.is_empty() {
                bail!(
                    "Hochladen zu Gumroad fehlgeschlagen (HTTP {}).",
                    status.as_u16()
                );
            }
            done.push((number.to_string(), etag));
        }
        let mut fields = vec![("upload_id".into(), upload_id), ("key".into(), key)];
        for (number, etag) in done {
            fields.push(("parts[][part_number]".into(), number));
            fields.push(("parts[][etag]".into(), etag));
        }
        let complete = self.call("POST", "/files/complete", fields).await?;
        let file_url = text_of(&complete, "file_url");
        if !file_url.starts_with("https://") {
            bail!("Gumroad hat den Upload nicht abgeschlossen.");
        }
        Ok(file_url)
    }

    /// Legt einen unveröffentlichten Entwurf an: {id, short_url, published}.
    pub async fn create_draft(
        &self,
        name: &str,
        description: &str,
        price_cents: i64,
        tags: &[String],
        file_urls: &[String],
    ) -> Result<Value> {
        let mut fields: Vec<(String, String)> = vec![
            ("native_type".into(), "digital".into()),
            ("draft".into(), "true".into()),
            ("name".into(), name.into()),
            ("description".into(), paragraphs_html(description)),
            ("price".into(), price_cents.to_string()),
            ("price_currency_type".into(), "eur".into()),
        ];
        fields.extend(tags.iter().map(|t| ("tags[]".to_string(), t.clone())));
        fields.extend(
            file_urls
                .iter()
                .map(|u| ("files[][url]".to_string(), u.clone())),
        );
        let body = self.call("POST", "/products", fields).await?;
        let product = &body["product"];
        let Some(id) = product["id"].as_str() else {
            bail!("Gumroad hat kein Produkt angelegt.");
        };
        Ok(json!({
            "id": id,
            "short_url": text_of(product, "short_url"),
            "published": product["published"].as_bool().unwrap_or(false),
        }))
    }

    pub async fn sales(&self) -> Result<BTreeMap<String, Value>> {
        Ok(sales_of(&self.call("GET", "/products", Vec::new()).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_encoding_keeps_brackets_and_escapes_values() {
        let fields = vec![
            (
                "files[][url]".to_string(),
                "https://x/y?a=1&b=2".to_string(),
            ),
            ("name".to_string(), "Ä b".to_string()),
        ];
        assert_eq!(
            form_encode(&fields),
            "files[][url]=https%3A%2F%2Fx%2Fy%3Fa%3D1%26b%3D2&name=%C3%84%20b"
        );
    }

    #[test]
    fn paragraphs_are_escaped_and_split_on_blank_lines() {
        assert_eq!(
            paragraphs_html("Hallo <du>\nZeile 2\r\n\r\n\n\nZweiter & letzter"),
            "<p>Hallo &lt;du&gt;<br>Zeile 2</p><p>Zweiter &amp; letzter</p>"
        );
        assert_eq!(paragraphs_html("  \n\n "), "");
    }

    #[test]
    fn errors_name_the_reason() {
        assert!(check(&json!({}), 401)
            .unwrap_err()
            .to_string()
            .contains("abgelehnt"));
        assert!(check(&json!({}), 429)
            .unwrap_err()
            .to_string()
            .contains("Pause"));
        assert!(check(&Value::Null, 500)
            .unwrap_err()
            .to_string()
            .contains("HTTP 500"));
        assert_eq!(
            check(&json!({"success": false, "message": "Nope"}), 400)
                .unwrap_err()
                .to_string(),
            "Gumroad: Nope"
        );
        assert!(check(&json!({"success": true}), 200).is_ok());
    }

    #[test]
    fn sales_skip_broken_products() {
        let sales = sales_of(&json!({"products": [
            {"id": "a", "sales_count": 2, "sales_usd_cents": 1200, "published": true, "short_url": "https://g/a"},
            {"id": 5},
            {"id": "b", "sales_usd_cents": null}
        ]}));
        assert_eq!(sales.len(), 2);
        assert_eq!(sales["a"]["sales_usd_cents"], 1200);
        assert_eq!(sales["b"]["published"], false);
    }
}
