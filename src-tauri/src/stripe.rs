//! Liest das eigene Stripe-Konto: Guthaben, letzte Zahlungen und Auszahlungen.
//!
//! James bewegt hier kein Geld. Deshalb nimmt er nur eingeschränkte Schlüssel mit Leserechten
//! (oder Testschlüssel) an, nie den vollen Live-Geheimschlüssel.
use anyhow::{anyhow, bail, Result};
use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;

pub const API: &str = "https://api.stripe.com";

/// Lehnt Schlüssel ab, die mehr dürfen als lesen oder gar keine Geheimschlüssel sind.
pub fn key_problem(key: &str) -> Option<&'static str> {
    let key = key.trim();
    if key.starts_with("sk_live_") {
        return Some("Der volle Live-Geheimschlüssel kann Geld bewegen. Erstelle bei Stripe einen eingeschränkten Schlüssel (rk_live_…) mit Leserechten für Balance, Charges und Payouts.");
    }
    if key.starts_with("pk_") {
        return Some("Das ist der öffentliche Schlüssel. James braucht einen eingeschränkten Schlüssel (rk_live_…).");
    }
    let known = ["rk_live_", "rk_test_", "sk_test_"]
        .iter()
        .any(|p| key.starts_with(p) && key.len() > p.len());
    if !known || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return Some("Das ist kein Stripe-Schlüssel. Er beginnt mit rk_live_.");
    }
    None
}

pub struct Account<'a> {
    pub http: &'a Client,
    pub token: &'a str,
    pub api: &'a str,
}

impl Account<'_> {
    async fn get(&self, path: &str, area: &str) -> Result<Value> {
        let response = self
            .http
            .get(format!("{}{path}", self.api))
            .bearer_auth(self.token)
            .header("Stripe-Version", "2024-06-20")
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|_| anyhow!("Stripe ist nicht erreichbar. Prüfe die Internetverbindung."))?;
        match response.status().as_u16() {
            200..=299 => {}
            401 => bail!("Stripe hat den Schlüssel abgelehnt. Er wurde vielleicht gelöscht oder ist abgelaufen."),
            403 => bail!("Dem Stripe-Schlüssel fehlt das Leserecht für {area}."),
            429 => bail!("Stripe begrenzt gerade die Anfragen. Versuch es gleich noch einmal."),
            code => bail!("Stripe meldet HTTP {code} beim Abruf von {area}."),
        }
        response
            .json()
            .await
            .map_err(|_| anyhow!("Die Stripe-Antwort zu {area} ist unlesbar."))
    }

    /// Alles fürs Auszahlungsfenster in einem Abruf. `now` ist die Abrufzeit in Unix-Sekunden.
    pub async fn overview(&self, now: i64) -> Result<Value> {
        let (balance, charges, payouts) = tokio::try_join!(
            self.get("/v1/balance", "Balance"),
            self.get("/v1/charges?limit=10", "Charges"),
            self.get("/v1/payouts?limit=5", "Payouts"),
        )?;
        let amounts = |list: &Value| -> Vec<Value> {
            list.as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| {
                    Some(json!({"cents": a["amount"].as_i64()?, "currency": currency(&a["currency"])?}))
                })
                .collect()
        };
        let payments: Vec<Value> = rows(&charges)
            .filter(|c| c["status"] == "succeeded")
            .filter_map(|c| {
                let cents = c["amount"].as_i64()?;
                let refunded = c["amount_refunded"].as_i64().unwrap_or(0);
                Some(json!({
                    "id": c["id"].as_str()?,
                    "created": c["created"].as_i64()?,
                    "cents": cents,
                    "currency": currency(&c["currency"])?,
                    "refund": if refunded >= cents { json!("full") } else if refunded > 0 { json!("partial") } else { Value::Null },
                    "dispute": c["disputed"].as_bool().unwrap_or(false),
                    "description": c["description"].as_str().unwrap_or("").chars().take(80).collect::<String>(),
                }))
            })
            .collect();
        let payouts: Vec<Value> = rows(&payouts)
            .filter_map(|p| {
                Some(json!({
                    "id": p["id"].as_str()?,
                    "cents": p["amount"].as_i64()?,
                    "currency": currency(&p["currency"])?,
                    "arrival": p["arrival_date"].as_i64()?,
                    "status": p["status"].as_str()?,
                }))
            })
            .collect();
        Ok(json!({
            "live": balance["livemode"].as_bool().unwrap_or(false),
            "available": amounts(&balance["available"]),
            "pending": amounts(&balance["pending"]),
            "payments": payments,
            "payouts": payouts,
            "checked": now,
        }))
    }
}

fn rows(list: &Value) -> impl Iterator<Item = &Value> {
    list["data"].as_array().into_iter().flatten()
}

/// Stripe liefert Währungen klein geschrieben; die Oberfläche braucht ISO-Codes.
fn currency(raw: &Value) -> Option<String> {
    raw.as_str()
        .filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase)
}

/// Kurzfassung für das Sprachmodell, damit James auf „Wie viel liegt bei Stripe?“ antworten kann.
pub fn summary(overview: &Value) -> String {
    let list = |key: &str| -> String {
        let parts: Vec<String> = overview[key]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| format!("{} {}", a["cents"], a["currency"].as_str().unwrap_or("")))
            .collect();
        if parts.is_empty() {
            "0".into()
        } else {
            parts.join(", ")
        }
    };
    let mode = if overview["live"] == true {
        "Live"
    } else {
        "Testmodus"
    };
    let next = overview["payouts"]
        .as_array()
        .and_then(|p| {
            p.iter()
                .find(|p| p["status"] == "pending" || p["status"] == "in_transit")
        })
        .map(|p| {
            format!(
                " Nächste Auszahlung: {} {} am Unix-Tag {}.",
                p["cents"],
                p["currency"].as_str().unwrap_or(""),
                p["arrival"]
            )
        })
        .unwrap_or_default();
    format!(
        "Stripe ({mode}), Beträge in kleinster Währungseinheit: verfügbar {}, ausstehend {}. {} erfolgreiche Zahlungen unter den letzten zehn.{next}",
        list("available"),
        list("pending"),
        overview["payments"].as_array().map_or(0, Vec::len)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    #[test]
    fn only_read_only_or_test_keys_are_accepted() {
        assert!(key_problem("sk_live_abc").unwrap().contains("Geld bewegen"));
        assert!(key_problem("pk_live_abc").is_some());
        assert!(key_problem("rk_live_").is_some());
        assert!(key_problem("rk_live_abc\nx").is_some());
        assert!(key_problem("hello").is_some());
        assert!(key_problem("rk_live_51Abc").is_none());
        assert!(key_problem("rk_test_51Abc").is_none());
        assert!(key_problem("sk_test_51Abc").is_none());
    }

    fn serve(answers: Vec<(&'static str, u16, Value)>) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for _ in 0..answers.len() {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut auth = false;
                loop {
                    let mut head = String::new();
                    reader.read_line(&mut head).unwrap();
                    if head.trim().is_empty() {
                        break;
                    }
                    if head.to_ascii_lowercase().trim() == "authorization: bearer rk_test_fixture" {
                        auth = true;
                    }
                }
                assert!(auth, "Schlüssel fehlt: {first}");
                let path = first.split_whitespace().nth(1).unwrap().to_string();
                let (_, status, body) = answers
                    .iter()
                    .find(|(p, _, _)| path.starts_with(p))
                    .unwrap_or_else(|| panic!("Unerwartete Anfrage: {first}"));
                let body = body.to_string();
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        (api, server)
    }

    fn client() -> Client {
        Client::builder().no_proxy().build().unwrap()
    }

    #[tokio::test]
    async fn overview_reads_balance_payments_and_payouts() {
        let (api, server) = serve(vec![
            (
                "/v1/balance",
                200,
                json!({"livemode": true,
                "available": [{"amount": 1234, "currency": "eur"}],
                "pending": [{"amount": 490, "currency": "eur"}, {"amount": 5, "currency": "e/r"}]}),
            ),
            (
                "/v1/charges",
                200,
                json!({"data": [
                {"id": "ch_1", "status": "succeeded", "amount": 490, "amount_refunded": 0, "currency": "eur", "created": 1, "description": "Planer"},
                {"id": "ch_2", "status": "succeeded", "amount": 490, "amount_refunded": 490, "currency": "eur", "created": 2, "disputed": true},
                {"id": "ch_3", "status": "failed", "amount": 490, "currency": "eur", "created": 3}]}),
            ),
            (
                "/v1/payouts",
                200,
                json!({"data": [
                {"id": "po_1", "amount": 1000, "currency": "eur", "arrival_date": 99, "status": "in_transit"}]}),
            ),
        ]);
        let http = client();
        let account = Account {
            http: &http,
            token: "rk_test_fixture",
            api: &api,
        };
        let view = account.overview(7).await.unwrap();
        server.join().unwrap();
        assert_eq!(view["live"], true);
        assert_eq!(
            view["available"],
            json!([{"cents": 1234, "currency": "EUR"}])
        );
        assert_eq!(view["pending"].as_array().unwrap().len(), 1);
        let payments = view["payments"].as_array().unwrap();
        assert_eq!(payments.len(), 2);
        assert_eq!(payments[0]["refund"], Value::Null);
        assert_eq!(payments[1]["refund"], "full");
        assert_eq!(payments[1]["dispute"], true);
        assert_eq!(view["payouts"][0]["status"], "in_transit");
        assert_eq!(view["checked"], 7);
        let text = summary(&view);
        assert!(text.contains("verfügbar 1234 EUR"));
        assert!(text.contains("Nächste Auszahlung: 1000 EUR"));
    }

    #[tokio::test]
    async fn missing_permission_names_the_area() {
        let (api, server) = serve(vec![
            ("/v1/balance", 200, json!({"available": [], "pending": []})),
            ("/v1/charges", 200, json!({"data": []})),
            (
                "/v1/payouts",
                403,
                json!({"error": {"type": "invalid_request_error"}}),
            ),
        ]);
        let http = client();
        let account = Account {
            http: &http,
            token: "rk_test_fixture",
            api: &api,
        };
        let error = account.overview(0).await.unwrap_err().to_string();
        // Nach dem ersten Fehler bricht der Abruf ab; der Testserver wartet dann nicht weiter.
        drop(server);
        assert!(error.contains("Leserecht für Payouts"), "{error}");
    }
}
