//! Webseiten im Hintergrund suchen und lesen, ohne den Browser zu öffnen.
//! Reine Logik ohne Netzwerk: Schutz vor Zugriffen auf das eigene Netz, Text aus HTML
//! gewinnen und Suchtreffer lesen. Die Werkzeuge in `tools/web.rs` nutzen sie.

use std::net::{IpAddr, Ipv4Addr};
use url::Url;

/// So viele Zeichen Seitentext gehen höchstens an das Modell.
pub const MAX_TEXT_CHARS: usize = 12_000;

fn blocked_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || o[0] == 0
        // 100.64.0.0/10 (Carrier-Grade NAT)
        || (o[0] == 100 && (o[1] & 0xc0) == 64)
        // 192.0.0.0/24
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        // reserviert (240.0.0.0/4)
        || o[0] >= 240
}

/// Adressen im eigenen Rechner oder Netz, die eine Webseite nie ansprechen darf.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => blocked_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return blocked_v4(mapped);
            }
            let first = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                // fc00::/7 (privat) und fe80::/10 (Link-Local)
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
        }
    }
}

/// Prüft eine Adresse vor dem Abruf: nur https, kein Port, keine Zugangsdaten, kein
/// lokaler oder privater Server. Der Name wird später zusätzlich aufgelöst und geprüft.
pub fn check_url(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw.trim()).map_err(|_| "Ungültige Adresse.".to_string())?;
    if url.scheme() != "https" {
        return Err("Im Hintergrund werden nur https-Adressen gelesen.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Adressen mit Zugangsdaten werden nicht gelesen.".into());
    }
    if url.port().is_some() {
        return Err("Adressen mit eigenem Port werden nicht gelesen.".into());
    }
    let host = url
        .host_str()
        .ok_or("Die Adresse enthält keinen Server.")?
        .to_ascii_lowercase();
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err("Adressen im eigenen Netz werden nicht gelesen.".into());
        }
    } else {
        let local = [
            "localhost",
            "local",
            "internal",
            "localdomain",
            "lan",
            "home",
            "corp",
        ];
        let last = bare.rsplit('.').next().unwrap_or("");
        if !bare.contains('.') || local.contains(&last) || bare == "localhost" {
            return Err("Adressen im eigenen Netz werden nicht gelesen.".into());
        }
    }
    Ok(url)
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        _ => {
            let digits = name.strip_prefix('#')?;
            let code = match digits
                .strip_prefix('x')
                .or_else(|| digits.strip_prefix('X'))
            {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };
            char::from_u32(code).filter(|c| !c.is_control() || *c == '\n')
        }
    }
}

/// Ersetzt die gängigen HTML-Zeichen (`&amp;`, `&#39;`, `&#x27;` …).
pub fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let decoded = tail
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| entity(&tail[1..end]).map(|c| (c, end)));
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Zeilen kürzen, Leerraum zusammenfassen und leere Zeilen auf eine begrenzen.
fn tidy(text: &str) -> String {
    let decoded = decode_entities(text);
    let mut lines: Vec<String> = Vec::new();
    let mut blank = false;
    for line in decoded.lines() {
        let trimmed = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if trimmed.is_empty() {
            if !blank && !lines.is_empty() {
                lines.push(String::new());
                blank = true;
            }
        } else {
            lines.push(trimmed);
            blank = false;
        }
    }
    lines.join("\n").trim().to_string()
}

const BLOCK: &[&str] = &[
    "p",
    "div",
    "br",
    "li",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "tr",
    "table",
    "section",
    "article",
    "header",
    "footer",
    "nav",
    "main",
    "aside",
    "blockquote",
    "pre",
    "hr",
    "form",
    "dt",
    "dd",
    "figure",
];
const SKIP: &[&str] = &["script", "style", "noscript", "template", "svg", "head"];

/// Sichtbarer Text einer HTML-Seite: ohne Skripte, Stile und Kommentare, mit Zeilenumbrüchen
/// an Absätzen und Listen.
pub fn html_to_text(html: &str) -> String {
    // ASCII-Kleinschreibung behält jede Byte-Position bei, die Indizes gelten für beide.
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() / 3);
    let mut i = 0;
    while i < html.len() {
        let Some(offset) = html[i..].find('<') else {
            out.push_str(&html[i..]);
            break;
        };
        out.push_str(&html[i..i + offset]);
        let start = i + offset;
        if lower[start..].starts_with("<!--") {
            i = match lower[start + 4..].find("-->") {
                Some(end) => start + 4 + end + 3,
                None => html.len(),
            };
            continue;
        }
        let Some(close) = html[start..].find('>') else {
            break;
        };
        let end = start + close;
        let inner = &lower[start + 1..end];
        let closing = inner.starts_with('/');
        let name = inner
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        i = end + 1;
        if !closing && SKIP.contains(&name) {
            let needle = format!("</{name}");
            if let Some(found) = lower[i..].find(&needle) {
                let after = i + found;
                i = match html[after..].find('>') {
                    Some(gt) => after + gt + 1,
                    None => html.len(),
                };
            } else if name != "head" {
                i = html.len();
            }
            continue;
        }
        out.push(if BLOCK.contains(&name) { '\n' } else { ' ' });
    }
    tidy(&out)
}

/// Titel der Seite aus `<title>`.
pub fn page_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = start + lower[start..].find('>')? + 1;
    let end = open_end + lower[open_end..].find("</title")?;
    let title = tidy(&html[open_end..end]);
    if title.is_empty() {
        None
    } else {
        Some(title.chars().take(200).collect())
    }
}

/// Ein Treffer der Websuche.
#[derive(Debug, PartialEq)]
pub struct SearchHit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let start = tag.find(&key)? + key.len();
    let end = start + tag[start..].find('"')?;
    Some(decode_entities(&tag[start..end]))
}

/// Die Trefferlinks der Suchseite führen über einen Umleiter; das eigentliche Ziel steckt
/// im Parameter `uddg`.
pub fn unwrap_redirect(href: &str) -> Option<String> {
    let absolute = if href.starts_with("//") {
        format!("https:{href}")
    } else {
        href.to_string()
    };
    let parsed = Url::parse(&absolute).ok()?;
    let target = if parsed.host_str() == Some("duckduckgo.com") && parsed.path() == "/l/" {
        parsed
            .query_pairs()
            .find(|(key, _)| key == "uddg")?
            .1
            .into_owned()
    } else {
        absolute
    };
    let target = Url::parse(&target).ok()?;
    matches!(target.scheme(), "http" | "https").then(|| target.to_string())
}

/// Liest die Treffer aus der HTML-Ergebnisseite von DuckDuckGo.
pub fn parse_search(html: &str, limit: usize) -> Vec<SearchHit> {
    let marker = "class=\"result__a\"";
    let positions: Vec<usize> = html.match_indices(marker).map(|(i, _)| i).collect();
    let mut hits: Vec<SearchHit> = Vec::new();
    for (n, &pos) in positions.iter().enumerate() {
        if hits.len() >= limit {
            break;
        }
        let Some(tag_start) = html[..pos].rfind('<') else {
            continue;
        };
        let Some(gt) = html[pos..].find('>') else {
            continue;
        };
        let tag_end = pos + gt;
        let Some(href) = attribute(&html[tag_start..tag_end], "href") else {
            continue;
        };
        let Some(url) = unwrap_redirect(&href) else {
            continue;
        };
        if hits.iter().any(|hit| hit.url == url) {
            continue;
        }
        let title_end = html[tag_end..]
            .find("</a>")
            .map_or(html.len(), |e| tag_end + e);
        let title = html_to_text(&html[tag_end + 1..title_end]);
        let region_end = positions.get(n + 1).copied().unwrap_or(html.len());
        let region = if title_end < region_end {
            &html[title_end..region_end]
        } else {
            ""
        };
        let snippet = region
            .find("class=\"result__snippet\"")
            .and_then(|s| {
                let open = s + region[s..].find('>')? + 1;
                let close = open + region[open..].find("</a>")?;
                Some(html_to_text(&region[open..close]))
            })
            .unwrap_or_default();
        if !title.is_empty() {
            hits.push(SearchHit {
                title,
                url,
                snippet,
            });
        }
    }
    hits
}

/// Kürzt auf höchstens `max` Zeichen und merkt das an.
pub fn clip_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push_str("\n[… gekürzt]");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_network_addresses_are_blocked() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.0.10",
            "172.16.5.5",
            "169.254.169.254",
            "100.64.1.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fd12:3456::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
        ] {
            assert!(is_blocked_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "93.184.216.34", "2606:4700:4700::1111"] {
            assert!(!is_blocked_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn urls_need_https_and_a_public_host() {
        assert!(check_url("https://de.wikipedia.org/wiki/Wien").is_ok());
        for bad in [
            "http://example.com",
            "ftp://example.com",
            "https://user:pw@example.com",
            "https://example.com:8443/",
            "https://localhost/",
            "https://intranet/",
            "https://drucker.local/",
            "https://server.internal/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://2130706433/",
            "https://169.254.169.254/latest/meta-data",
            "kein link",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn html_becomes_readable_text() {
        let html = "<html><head><title>T</title><style>p{}</style></head><body>\
            <script>alert('x')</script><!-- Kommentar -->\
            <h1>Titel &amp; Co</h1><p>Erster   Absatz mit <b>fett</b>.</p>\
            <ul><li>Eins</li><li>Zwei&nbsp;&#8364; &#x41;</li></ul></body></html>";
        assert_eq!(
            html_to_text(html),
            "Titel & Co\n\nErster Absatz mit fett .\n\nEins\n\nZwei € A"
        );
        assert_eq!(page_title(html).as_deref(), Some("T"));
        assert_eq!(page_title("<p>ohne</p>"), None);
        assert!(!html_to_text("<script>nie zu").contains("nie"));
        assert_eq!(
            decode_entities("a &unbekannt; b & c"),
            "a &unbekannt; b & c"
        );
    }

    #[test]
    fn search_results_are_read_with_their_real_targets() {
        let html = r#"
        <div class="result"><h2 class="result__title">
          <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fhermes%2Dagent.nousresearch.com%2F&amp;rut=abc">Hermes <b>Agent</b></a></h2>
          <a class="result__snippet" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fhermes%2Dagent.nousresearch.com%2F&amp;rut=abc">Ein <b>freier</b> Agent.</a></div>
        <div class="result"><h2 class="result__title">
          <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=javascript%3Aalert(1)">Böse</a></h2></div>
        <div class="result"><h2 class="result__title">
          <a rel="nofollow" class="result__a" href="https://github.com/NousResearch/hermes-agent">GitHub</a></h2>
          <a class="result__snippet" href="x">Quelltext.</a></div>"#;
        let hits = parse_search(html, 5);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "Hermes Agent");
        assert_eq!(hits[0].url, "https://hermes-agent.nousresearch.com/");
        assert_eq!(hits[0].snippet, "Ein freier Agent.");
        assert_eq!(hits[1].url, "https://github.com/NousResearch/hermes-agent");
        assert_eq!(parse_search(html, 1).len(), 1);
        assert!(parse_search("<p>captcha</p>", 5).is_empty());
    }

    #[test]
    fn long_text_is_clipped_at_a_character_boundary() {
        assert_eq!(clip_chars("kurz", 10), "kurz");
        let clipped = clip_chars(&"ä".repeat(30), 10);
        assert!(clipped.starts_with(&"ä".repeat(10)));
        assert!(clipped.ends_with("[… gekürzt]"));
    }
}
