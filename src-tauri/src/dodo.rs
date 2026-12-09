//! Veröffentlichter Download und wiederverwendbarer Checkout für den mitgelieferten Planer.
use anyhow::{anyhow, bail, ensure, Result};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{json, Value};
use std::time::Duration;

pub const API: &str = "https://live.dodopayments.com";
pub const NAME: &str = "Umzugskisten-Planer";
pub const PRICE: i64 = 490;
const SKU: &str = "james-umzugskisten-de-v1";
const ZIP_NAME: &str = "Umzugskisten-Planer.zip";
const ZIP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/Umzugskisten-Planer.zip"));
const INSTRUCTIONS: &str = "ZIP entpacken und Umzugskisten-Planer.html im Browser öffnen. Unter Sicherung lässt sich die Liste auf ein anderes Gerät mitnehmen.";

pub struct Shop<'a> {
    pub http: &'a Client,
    pub token: &'a str,
    pub api: &'a str,
}

impl Shop<'_> {
    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.api))
            .bearer_auth(self.token)
            .timeout(Duration::from_secs(25))
    }

    async fn call(request: RequestBuilder, step: &str) -> Result<Value> {
        let response = request
            .send()
            .await
            .map_err(|_| anyhow!("{step}: Dodo ist nicht erreichbar."))?;
        ensure!(
            response.status().is_success(),
            "{step}: Dodo meldet HTTP {}.",
            response.status().as_u16()
        );
        response
            .json()
            .await
            .map_err(|_| anyhow!("{step}: Die Dodo-Antwort ist unlesbar."))
    }

    async fn find(&self, archived: bool) -> Result<Option<String>> {
        for page in 0..1000 {
            let path = format!("/products?page_size=100&page_number={page}&archived={archived}");
            let result =
                Self::call(self.request(Method::GET, &path), "Produktliste abrufen").await?;
            let items = result["items"]
                .as_array()
                .ok_or_else(|| anyhow!("Die Produktliste fehlt."))?;
            if let Some(item) = items.iter().find(|p| p["metadata"]["james_sku"] == SKU) {
                return Ok(Some(product_id(item)?.to_owned()));
            }
            if items.len() < 100 {
                return Ok(None);
            }
        }
        bail!("Produktliste zu groß für einen vollständigen Abgleich.")
    }

    async fn detail(&self, id: &str) -> Result<Value> {
        Self::call(
            self.request(Method::GET, &format!("/products/{id}")),
            "Produkt prüfen",
        )
        .await
    }

    fn storage_url(&self, raw: &Value) -> Result<url::Url> {
        let url = raw
            .as_str()
            .and_then(|s| url::Url::parse(s).ok())
            .ok_or_else(|| anyhow!("Dodo hat keine gültige Dateiadresse geliefert."))?;
        #[cfg(test)]
        if url.scheme() == "http"
            && url.host_str() == Some("127.0.0.1")
            && url.origin().ascii_serialization() == self.api
        {
            return Ok(url);
        }
        ensure!(
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.host_str().is_some_and(|h| [
                    "amazonaws.com",
                    "dodopayments.com",
                    "r2.cloudflarestorage.com"
                ]
                .iter()
                .any(|d| h == *d || h.ends_with(&format!(".{d}")))),
            "Unbekannte Speicheradresse von Dodo."
        );
        Ok(url)
    }

    async fn attach(&self, id: &str) -> Result<()> {
        let path = format!("/products/{id}");
        let slot = Self::call(
            self.request(Method::PUT, &format!("{path}/files"))
                .json(&json!({"file_name": ZIP_NAME})),
            "Upload vorbereiten",
        )
        .await?;
        let file = slot["file_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("Dodo hat keine Datei-ID geliefert."))?;
        let response = self
            .http
            .put(self.storage_url(&slot["url"])?)
            .timeout(Duration::from_secs(45))
            .body(ZIP)
            .send()
            .await
            .map_err(|_| anyhow!("Dateiübertragung fehlgeschlagen."))?;
        ensure!(
            response.status().is_success(),
            "Dateiübertragung abgelehnt (HTTP {}).",
            response.status().as_u16()
        );
        let patch =
            json!({"digital_product_delivery":{"files":[file],"instructions":INSTRUCTIONS}});
        let response = self
            .request(Method::PATCH, &path)
            .json(&patch)
            .send()
            .await
            .map_err(|_| anyhow!("Download konnte nicht zugeordnet werden."))?;
        ensure!(
            response.status().is_success(),
            "Dodo hat die Downloadzuordnung abgelehnt (HTTP {}).",
            response.status().as_u16()
        );
        Ok(())
    }

    async fn verify_delivery(&self, product: &Value) -> Result<()> {
        let files = product["digital_product_delivery"]["files"]
            .as_array()
            .filter(|v| v.len() == 1 && v[0]["filename"] == ZIP_NAME)
            .ok_or_else(|| anyhow!("Die erwartete ZIP-Datei fehlt beim Produkt."))?;
        // Den tatsächlichen Käufer-Download byteweise mit dem eingebauten Produkt vergleichen.
        let mut response = self
            .http
            .get(self.storage_url(&files[0]["download_url"])?)
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|_| anyhow!("Der Download ist nicht erreichbar."))?;
        ensure!(
            response.status().is_success(),
            "Dodo kann das Produkt noch nicht ausliefern."
        );
        let mut offset = 0usize;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| anyhow!("Download unterbrochen."))?
        {
            let end = offset.saturating_add(chunk.len());
            ensure!(
                ZIP.get(offset..end) == Some(chunk.as_ref()),
                "Der Download weicht vom eingebauten Produkt ab."
            );
            offset = end;
        }
        ensure!(offset == ZIP.len(), "Der Download ist unvollständig.");
        Ok(())
    }

    /// Nach einer verlorenen Antwort den bestehenden Artikel über seine feste Kennung wiederfinden.
    pub async fn publish(&self, previous: Option<&str>) -> Result<String> {
        let id = match self.find(false).await? {
            Some(id) => id,
            None if previous.is_some() => bail!("Das bekannte Angebot ist in diesem Konto nicht aktiv. Prüfe den Produktstatus bei Dodo."),
            None if self.find(true).await?.is_some() => bail!("Der Planer ist bei Dodo archiviert. Du kannst ihn dort wieder aktivieren."),
            None => {
                let body = json!({"name":NAME,"description":"Offline-Werkzeug für deinen Umzug. Nummeriere Kisten nach Zielraum, finde ihren Inhalt per Suche, markiere Kisten für den ersten Abend und drucke passende Etiketten. Inklusive lokaler Speicherung und Sicherung für den Gerätewechsel. ZIP mit deutscher HTML-App.",
                    "tax_category":"digital_products","price":{"type":"one_time_price","currency":"EUR","price":PRICE,"tax_inclusive":true},
                    "metadata":{"james_sku":SKU},"digital_product_delivery":{"instructions":INSTRUCTIONS}});
                let product = Self::call(self.request(Method::POST,"/products").json(&body),"Planer anlegen").await?;
                product_id(&product)?.to_owned()
            }
        };
        let mut product = self.detail(&id).await?;
        ensure!(product["metadata"]["james_sku"]==SKU && product["price"]["type"]=="one_time_price" && product["price"]["price"]==PRICE && product["price"]["currency"]=="EUR",
            "Produktkennung oder Preis bei Dodo weicht vom Planer ab. Prüfe das Angebot im Dashboard.");
        if product["digital_product_delivery"]["files"]
            .as_array()
            .is_none_or(Vec::is_empty)
        {
            ensure!(
                previous.is_none(),
                "Der Download wurde bei Dodo entfernt. Prüfe das bestehende Angebot im Dashboard."
            );
            self.attach(&id).await?;
            product = self.detail(&id).await?;
        }
        self.verify_delivery(&product).await?;
        Ok(id)
    }

    pub async fn recent_payments(&self, id: &str) -> Result<Vec<Value>> {
        let path = format!("/payments?product_id={id}&status=succeeded&page_size=10&page_number=0");
        let page = Self::call(self.request(Method::GET, &path), "Zahlungen abrufen").await?;
        let rows = page["items"]
            .as_array()
            .ok_or_else(|| anyhow!("Dodo hat keine Zahlungsliste geliefert."))?;
        Ok(rows
            .iter()
            .filter(|r| r["status"] == "succeeded")
            .filter_map(|r| {
                Some(json!({
                    "id":r["payment_id"].as_str()?, "date":r["created_at"].as_str()?,
                    "cents":r["total_amount"].as_i64()?, "currency":r["currency"].as_str()?,
                    "refund":r["refund_status"], "dispute":r["dispute_status"]
                }))
            })
            .collect())
    }
}

fn product_id(product: &Value) -> Result<&str> {
    product["product_id"]
        .as_str()
        .filter(|id| {
            id.starts_with("pdt_")
                && id.len() > 4
                && id.len() < 128
                && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
        .ok_or_else(|| anyhow!("Dodo hat keine gültige Produktkennung geliefert."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[tokio::test]
    async fn publishes_once_and_checks_the_download_before_returning_a_checkout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let download = format!("{api}/bytes");
        let upload = format!("{api}/upload");
        let server = std::thread::spawn(move || {
            let mut created = false;
            let mut attached = false;
            let mut stored = Vec::new();
            let mut reads = 0;
            loop {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut length = 0;
                let mut auth = false;
                loop {
                    let mut head = String::new();
                    reader.read_line(&mut head).unwrap();
                    if head.trim().is_empty() {
                        break;
                    }
                    let lower = head.to_ascii_lowercase();
                    if let Some(n) = lower.strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    if lower.trim() == "authorization: bearer local-fixture" {
                        auth = true;
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let path = first.split_whitespace().nth(1).unwrap();
                let method = first.split_whitespace().next().unwrap();
                assert_eq!(auth, path != "/bytes" && path != "/upload");
                let result = match (method, path.split('?').next().unwrap()) {
                    ("GET", "/products") => {
                        let active = created && path.contains("archived=false");
                        json!({"items":if active{vec![json!({"product_id":"pdt_test","metadata":{"james_sku":SKU}})]}else{vec![]}}).to_string().into_bytes()
                    }
                    ("POST", "/products") => {
                        assert!(!created);
                        created = true;
                        let spec: Value = serde_json::from_slice(&body).unwrap();
                        assert_eq!(spec["price"]["price"], PRICE);
                        json!({"product_id":"pdt_test"}).to_string().into_bytes()
                    }
                    ("GET", "/products/pdt_test") => {
                        let files = if attached {
                            vec![
                                json!({"filename":ZIP_NAME,"download_url":download,"file_id":"f1"}),
                            ]
                        } else {
                            vec![]
                        };
                        json!({"metadata":{"james_sku":SKU},"price":{"price":PRICE,"type":"one_time_price","currency":"EUR"},"digital_product_delivery":{"files":files}}).to_string().into_bytes()
                    }
                    ("PUT", "/products/pdt_test/files") => json!({"url":upload,"file_id":"f1"})
                        .to_string()
                        .into_bytes(),
                    ("PUT", "/upload") => {
                        assert_eq!(body, ZIP);
                        stored = body;
                        Vec::new()
                    }
                    ("PATCH", "/products/pdt_test") => {
                        let spec: Value = serde_json::from_slice(&body).unwrap();
                        assert_eq!(spec["digital_product_delivery"]["files"][0], "f1");
                        assert!(!stored.is_empty());
                        attached = true;
                        Vec::new()
                    }
                    ("GET", "/bytes") => {
                        reads += 1;
                        if reads == 3 {
                            b"broken".to_vec()
                        } else {
                            stored.clone()
                        }
                    }
                    ("GET", "/payments") => {
                        assert!(path.contains("product_id=pdt_test"));
                        json!({"items":[{"status":"succeeded","payment_id":"pay_1","created_at":"2026-01-01","total_amount":490,"currency":"EUR","refund_status":"full"},{"status":"failed"}]}).to_string().into_bytes()
                    }
                    _ => panic!("Unerwartete Anfrage: {first}"),
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    result.len()
                )
                .unwrap();
                stream.write_all(&result).unwrap();
                if reads == 3 {
                    break;
                }
            }
        });
        let http = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let shop = Shop {
            http: &http,
            api: &api,
            token: "local-fixture",
        };
        assert_eq!(shop.publish(None).await.unwrap(), "pdt_test");
        // Weder Produkt noch Datei duplizieren, auch wenn der lokale Stand verloren ging.
        assert_eq!(shop.publish(None).await.unwrap(), "pdt_test");
        let payments = shop.recent_payments("pdt_test").await.unwrap();
        assert_eq!(payments.len(), 1);
        assert_eq!(payments[0]["refund"], "full");
        assert!(shop
            .publish(Some("pdt_test"))
            .await
            .unwrap_err()
            .to_string()
            .contains("weicht vom eingebauten Produkt ab"));
        server.join().unwrap();
    }

    #[test]
    fn product_ids_are_safe_path_segments() {
        assert!(product_id(&json!({"product_id":"pdt_bad/../../"})).is_err());
        assert!(product_id(&json!({"product_id":"pdt_valid123"})).is_ok());
    }
}
