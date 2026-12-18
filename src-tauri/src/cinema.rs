use crate::network::ResponseExt;
use chrono::{Local, NaiveDateTime};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, serde::Serialize)]
pub struct Screening {
    date: String,
    time: String,
    format: String,
    path: String,
}

fn parse(html: &str, now: NaiveDateTime) -> Vec<Screening> {
    static ITEMS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r#"(?s)<h3[^>]*>[^<]*?(\d{2}\.\d{2}\.\d{4})\s*</h3>|<a\s+href="(/ticket/[0-9]+/[0-9]+)"[^>]*?title="(\d\d:\d\d)(\*?)"[^>]*>\s*<div[^>]*>\s*<div[^>]*>\s*([^<\r\n]{0,100})\s*</div>"#
    ).unwrap()
    });
    let mut day = None;
    let mut shows = Vec::new();
    for item in ITEMS.captures_iter(html) {
        if let Some(date) = item.get(1) {
            day = Some(date.as_str());
            continue;
        }
        let Some(date) = day else { continue };
        let Ok(start) =
            NaiveDateTime::parse_from_str(&format!("{date} {}", &item[3]), "%d.%m.%Y %H:%M")
        else {
            continue;
        };
        if start > now {
            shows.push(Screening {
                date: date.into(),
                path: item[2].into(),
                time: item[3].into(),
                format: format!(
                    "{}{}",
                    crate::webfetch::decode_entities(item[5].trim()),
                    if &item[4] == "*" { " · nur Kauf" } else { "" }
                ),
            });
        }
    }
    shows
}

fn venue(id: &str) -> Result<&'static str, String> {
    match id {
        "gasometer" => Ok("12"),
        "scn" => Ok("13"),
        "linz" => Ok("2"),
        "stpoelten" => Ok("1"),
        "metropol" => Ok("14"),
        _ => Err("Unbekanntes Kino.".into()),
    }
}

fn film_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 150
        && slug.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) James/1.3")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(18))
        .build()
        .map_err(|e| e.to_string())
}

#[derive(serde::Serialize, Debug)]
pub struct ResultLink {
    title: String,
    target: String,
}

// Für Filme nur die Kino-ID, für sonstige Angebote nur den Ortsnamen übermitteln.
pub async fn ticket_search(
    query: String,
    cinema: Option<String>,
    city: String,
) -> Result<Vec<ResultLink>, String> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 125 || query.contains(char::is_control) {
        return Err("Bitte einen kurzen Titel angeben.".into());
    }
    let http = client()?;
    let offline = "Ticketsuche gerade nicht erreichbar.";
    if let Some(cinema) = cinema {
        let id = venue(&cinema)?;
        let data = http
            .get("https://www.megaplex.at/kinoprogramm/searchfilms")
            .query(&[("query", query), ("kinoId", id)])
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|_| offline)?
            .bounded_json()
            .await
            .map_err(|_| offline)?;
        return Ok(data
            .as_array()
            .ok_or(offline)?
            .iter()
            .filter_map(|row| {
                let slug = row["Slug"].as_str()?;
                let title = row["Title"].as_str()?;
                (row["Type"] == "Film" && film_slug(slug)).then(|| ResultLink {
                    title: title.into(),
                    target: slug.into(),
                })
            })
            .take(20)
            .collect());
    }
    if city.is_empty()
        || city.chars().count() > 90
        || !city
            .chars()
            .all(|c| c.is_alphabetic() || " -./'()".contains(c))
    {
        return Err("Bitte nur den Ortsnamen eingeben.".into());
    }
    let terms = format!("{query} {city} Tickets");
    let html = http
        .get("https://html.duckduckgo.com/html/")
        .query(&[("q", terms.as_str()), ("kl", "at-de")])
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| offline)?
        .bounded_bytes()
        .await
        .map_err(|_| offline)?;
    Ok(
        crate::webfetch::parse_search(&String::from_utf8_lossy(&html), 8)
            .into_iter()
            .filter(|hit| {
                hit.url.starts_with("https://") && crate::webfetch::check_url(&hit.url).is_ok()
            })
            .map(|hit| ResultLink {
                title: hit.title,
                target: hit.url,
            })
            .collect(),
    )
}

pub async fn cinema_schedule(cinema: String, film: String) -> Result<Vec<Screening>, String> {
    venue(&cinema)?;
    if !film_slug(&film) {
        return Err("Unbekannter Film.".into());
    }
    let mut response = client()?
        .get(format!("https://www.megaplex.at/film/{cinema}/{film}"))
        .send()
        .await
        .map_err(|_| "Kino nicht erreichbar.")?;
    if !response.status().is_success() {
        return Err("Spielplan nicht erreichbar.".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Spielplan unvollständig.")?
    {
        if bytes.len() + chunk.len() > 4_000_000 {
            return Err("Spielplan zu groß.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let html = String::from_utf8_lossy(&bytes);
    if !html.contains(&format!("href=\"/film/{cinema}/{film}\"")) {
        return Err("Kino oder Film konnte nicht bestätigt werden.".into());
    }
    Ok(parse(&html, Local::now().naive_local()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_simple_film_paths() {
        assert!(film_slug("dune-part-three"));
        for path in ["", "../", "a?b", "x/y", "x%2fy", "a#b"] {
            assert!(!film_slug(path));
        }
        assert!(venue("scn/..").is_err());
    }

    #[tokio::test]
    #[ignore = "Öffentliche Suchdienste"]
    async fn ticket_search_live() {
        let films = ticket_search("Dune".into(), Some("scn".into()), String::new())
            .await
            .unwrap();
        assert!(films.iter().any(|f| f.target == "dune-part-three"));
        let events = ticket_search("Konzerte".into(), None, "Wien".into())
            .await
            .unwrap();
        println!("{} Filme, {} Webtreffer", films.len(), events.len());
        assert!(!events.is_empty());
    }
    #[tokio::test]
    #[ignore = "Live-Spielplan, nur während der Laufzeit beider Filme"]
    async fn megaplex_live() {
        for film in ["dune-part-three", "avengers-doomsday"] {
            let shows = cinema_schedule("scn".into(), film.into()).await.unwrap();
            println!(
                "{film}: {} Vorstellungen, erste {:?}",
                shows.len(),
                shows.first()
            );
            assert!(!shows.is_empty());
        }
    }

    #[test]
    fn only_future_local_booking_links() {
        let html = r#"<h3>Dienstag, 15.12.2026</h3>
        <a href="/ticket/1/2" title="12:00"><div><div>Alt</div>
        <a href="https://example.org" title="17:00"><div><div>Fremd</div>
        <a href="/ticket/1/3" class="link" title="20:15*"><div><div> OV 2D </div>"#;
        let padded = html.replace(
            " OV 2D ",
            &format!("\n{}OV 2D\n{}", " ".repeat(80), " ".repeat(80)),
        );
        let shows = parse(&padded, "2026-12-15T13:00:00".parse().unwrap());
        assert_eq!(shows.len(), 1);
        assert_eq!(shows[0].format, "OV 2D · nur Kauf");
        assert_eq!(shows[0].path, "/ticket/1/3");
    }
}
