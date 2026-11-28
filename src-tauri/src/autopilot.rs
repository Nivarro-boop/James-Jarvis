//! Autopilot: James sucht bezahlte GitHub-Aufträge, löst kleine davon allein und reicht sie als Pull Request ein.
//! Fremder Code läuft nie auf diesem PC: James liest und ändert Dateien nur über die GitHub-API.
//! Gespeichert wird in `autopilot.json` im selben Format wie im früheren C++-Kern.

use crate::{
    agent::{
        clip,
        providers::{Chunk, Msg, Provider, Turn},
        Cancellable,
    },
    db::research::PaidIssue,
    learning::extract_json,
};
use anyhow::{anyhow, bail, Result};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicI64, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::Duration,
};

/// Grenzen eines Laufs. Sie schützen das GitHub-Konto des Nutzers und die Projekte vor Massen-Einreichungen.
pub const MAX_SUBMISSIONS: i64 = 3;
pub const MAX_CANDIDATES: usize = 12;
pub const MAX_FILES: usize = 3;
pub const MAX_EDITS: usize = 12;
pub const MAX_FILE_BYTES: i64 = 60000;
pub const MIN_SECONDS: i64 = 60;
pub const MAX_SECONDS: i64 = 8 * 3600;

fn unix_now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn text_field(object: &Value, key: &str) -> String {
    object[key].as_str().unwrap_or("").to_string()
}

fn int_field(object: &Value, key: &str) -> i64 {
    object[key].as_i64().unwrap_or(0)
}

fn utf8_prefix(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct IssueRef {
    pub owner: String,
    pub repo: String,
    pub number: i64,
}

fn parse_github_url(url: &str, pattern: &Regex) -> Option<IssueRef> {
    let caps = pattern.captures(url)?;
    let repo = &caps[2];
    if repo == "." || repo == ".." {
        return None;
    }
    Some(IssueRef {
        owner: caps[1].to_string(),
        repo: repo.to_string(),
        number: caps[3].parse().ok()?,
    })
}

/// `https://github.com/owner/repo/issues/123` → IssueRef. None bei allem anderen.
pub fn parse_issue_url(url: &str) -> Option<IssueRef> {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^https://github\.com/([A-Za-z0-9-]{1,39})/([A-Za-z0-9._-]{1,100})/issues/([0-9]{1,9})/?$").unwrap()
    });
    parse_github_url(url, &PATTERN)
}

/// `https://github.com/owner/repo/pull/7` → IssueRef mit der PR-Nummer. None bei allem anderen.
pub fn parse_pull_url(url: &str) -> Option<IssueRef> {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^https://github\.com/([A-Za-z0-9-]{1,39})/([A-Za-z0-9._-]{1,100})/pull/([0-9]{1,9})/?$").unwrap()
    });
    parse_github_url(url, &PATTERN)
}

fn safe_path(path: &str) -> bool {
    if path.is_empty()
        || path.len() > 300
        || path.starts_with('/')
        || path.contains('\\')
        || path.chars().any(char::is_control)
    {
        return false;
    }
    if path.starts_with(".github/") || path.starts_with(".git/") {
        return false;
    }
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub path: String,
    pub find: String,
    pub replace: String,
}

/// Liest die Änderungen aus der Modellantwort. Nur Dateien aus `allowed`, keine Workflows, höchstens
/// MAX_EDITS Stellen in höchstens MAX_FILES Dateien.
pub fn parse_edits(plan: &Value, allowed: &BTreeSet<String>) -> Result<Vec<Edit>> {
    let list = plan["edits"]
        .as_array()
        .ok_or_else(|| anyhow!("Die KI hat keine Änderungen geliefert."))?;
    if list.len() > MAX_EDITS {
        bail!("Zu viele Änderungen für einen kleinen Auftrag.");
    }
    let mut edits = Vec::new();
    let mut files = BTreeSet::new();
    for item in list {
        if !item.is_object() {
            bail!("Ungültige Änderung.");
        }
        let edit = Edit {
            path: text_field(item, "path"),
            find: text_field(item, "find"),
            replace: text_field(item, "replace"),
        };
        if !safe_path(&edit.path) || !allowed.contains(&edit.path) {
            bail!(
                "Die KI wollte eine nicht freigegebene Datei ändern: {}",
                clip(edit.path, 120)
            );
        }
        if edit.find.is_empty() {
            bail!("Eine Änderung hat keinen Suchtext.");
        }
        if edit.find == edit.replace {
            continue;
        }
        files.insert(edit.path.clone());
        edits.push(edit);
    }
    if files.len() > MAX_FILES {
        bail!("Zu viele Dateien für einen kleinen Auftrag.");
    }
    Ok(edits)
}

/// Wendet die Änderungen einer Datei an. Jeder Suchtext muss genau einmal vorkommen.
pub fn apply_edits(mut content: String, edits: &[Edit]) -> Result<String> {
    for edit in edits {
        match content.match_indices(edit.find.as_str()).count() {
            0 => bail!("Ein Suchtext kommt in {} nicht vor.", edit.path),
            1 => content = content.replacen(edit.find.as_str(), &edit.replace, 1),
            _ => bail!("Ein Suchtext ist in {} nicht eindeutig.", edit.path),
        }
    }
    Ok(content)
}

/// Pfad sicher für die GitHub-API: Segmente kodiert, Schrägstriche bleiben.
pub fn encode_repo_path(path: &str) -> String {
    path.split('/')
        .map(|part| urlencoding::encode(part).into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Text des Pull Requests: Zusammenfassung, Issue-Verweis, Algora-Anspruch und KI-Hinweis.
pub fn pr_body(issue: &IssueRef, summary: &str) -> String {
    format!(
        "{}\n\nFixes #{}\n\n/claim #{}\n\n---\n\
         This pull request was prepared with AI assistance by James (autopilot) and checked automatically before submission. \
         Please review it carefully; feedback is welcome.",
        summary.trim(),
        issue.number,
        issue.number
    )
}

/// Erfolg früherer Einreichungen, je Projekt („owner/repo“, klein) und je Art der Aufgabe (docs, bug …).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Track {
    pub sent: i64,
    pub accepted: i64,
    pub paid: i64,
    pub rejected: i64,
}

impl Track {
    /// Bewährt = angenommen oder bezahlt; Ablehnungen ziehen ab.
    pub fn score(&self) -> i64 {
        self.paid * 5 + self.accepted * 3 - self.rejected * 2
    }
}

#[derive(Debug, Default)]
pub struct Strategy {
    pub repos: BTreeMap<String, Track>,
    pub kinds: BTreeMap<String, Track>,
}

/// Wertet die gespeicherten Ergebnisse aus (Feld "pay" und "kind").
pub fn learn_strategy(results: &Value) -> Strategy {
    let mut strategy = Strategy::default();
    for r in results.as_array().into_iter().flatten() {
        if r["status"] != "eingereicht" {
            continue;
        }
        let pay = r["pay"].as_str().unwrap_or("");
        let add = |t: &mut Track| {
            t.sent += 1;
            match pay {
                "angenommen" => t.accepted += 1,
                "bezahlt" => t.paid += 1,
                "abgelehnt" => t.rejected += 1,
                _ => {}
            }
        };
        if let Some(issue) = parse_issue_url(r["url"].as_str().unwrap_or("")) {
            add(strategy
                .repos
                .entry(format!("{}/{}", issue.owner, issue.repo).to_ascii_lowercase())
                .or_default());
        }
        let kind = r["kind"].as_str().unwrap_or("");
        if !kind.is_empty() {
            add(strategy.kinds.entry(kind.to_string()).or_default());
        }
    }
    strategy
}

fn repo_track(offer: &PaidIssue, strategy: &Strategy) -> Track {
    parse_issue_url(&offer.url)
        .and_then(|issue| {
            strategy
                .repos
                .get(&format!("{}/{}", issue.owner, issue.repo).to_ascii_lowercase())
                .copied()
        })
        .unwrap_or_default()
}

/// Bewährte Projekte zuerst; Projekte mit mindestens zwei Ablehnungen und keiner Annahme fallen weg.
pub fn rank_offers(mut offers: Vec<PaidIssue>, strategy: &Strategy) -> Vec<PaidIssue> {
    offers.retain(|offer| {
        let t = repo_track(offer, strategy);
        !(t.rejected >= 2 && t.accepted + t.paid == 0)
    });
    offers.sort_by_key(|offer| std::cmp::Reverse(repo_track(offer, strategy).score()));
    offers
}

/// Hinweis für die KI, welche Arten von Aufgaben bisher angenommen oder abgelehnt wurden. Leer ohne Erfahrung.
pub fn strategy_hint(strategy: &Strategy) -> String {
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for (kind, t) in &strategy.kinds {
        if t.accepted + t.paid > 0 {
            good.push(format!(
                "{kind} ({} von {} angenommen)",
                t.accepted + t.paid,
                t.sent
            ));
        } else if t.rejected > 0 {
            bad.push(format!("{kind} ({} abgelehnt)", t.rejected));
        }
    }
    if good.is_empty() && bad.is_empty() {
        return String::new();
    }
    let mut text = "\nExperience from earlier submissions:".to_string();
    if !good.is_empty() {
        text += &format!(" accepted kinds: {}.", good.join(", "));
    }
    if !bad.is_empty() {
        text += &format!(
            " rejected kinds: {}. Be extra strict with these.",
            bad.join(", ")
        );
    }
    text + "\n"
}

/// Kurzer Text über den Zustand für das Modell und die Sprachausgabe.
pub fn autopilot_summary(status: &Value) -> String {
    let state = status["state"].as_str().unwrap_or("idle");
    let mut text = match state {
        "running" => "Der Autopilot arbeitet.",
        "stopped" => "Der Autopilot ist gestoppt.",
        "finished" => "Der Autopilot ist fertig.",
        _ => "Der Autopilot lief noch nicht.",
    }
    .to_string();
    if let (true, Some(deadline)) = (state == "running", status["deadline"].as_i64()) {
        let left = (deadline - unix_now()).max(0);
        text += &format!(" Noch {} Minuten.", (left + 59) / 60);
    }
    let step = status["step"].as_str().unwrap_or("");
    if !step.is_empty() {
        text += &format!(" Aktuell: {step}");
    }
    text += &format!(
        " Eingereicht: {} von höchstens {}.",
        status["submitted"].as_i64().unwrap_or(0),
        status["limit"].as_i64().unwrap_or(MAX_SUBMISSIONS)
    );
    for r in status["results"].as_array().into_iter().flatten() {
        if r["status"] != "eingereicht" {
            continue;
        }
        text += &format!(
            "\n- {} ({}): {}",
            text_field(r, "title"),
            text_field(r, "reward"),
            text_field(r, "pr")
        );
    }
    text
}

/// Betrag aus einer Prämie wie „$42.50“, „500 USDC“, „€30“ oder „1.5k USD“: (Cent, Währung USD/EUR/GBP/CHF).
pub fn parse_money(reward: &str) -> Option<(i64, String)> {
    static PREFIXED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(\$|€|£)\s*([0-9]+(?:[.,][0-9]+)?)\s*(k)?").unwrap());
    static SUFFIXED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)([0-9]+(?:[.,][0-9]+)?)\s*(k)?\s*(USDC|USDG|USDT|USD|EUR|GBP|CHF|€|£)")
            .unwrap()
    });
    static LEADING: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(USD|EUR|GBP|CHF)\s*([0-9]+(?:[.,][0-9]+)?)").unwrap());
    let (unit, mut number, thousand) = if let Some(m) = PREFIXED.captures(reward) {
        (m[1].to_string(), m[2].to_string(), m.get(3).is_some())
    } else if let Some(m) = LEADING.captures(reward) {
        (m[1].to_string(), m[2].to_string(), false)
    } else {
        let m = SUFFIXED.captures(reward)?;
        (m[3].to_string(), m[1].to_string(), m.get(2).is_some())
    };
    // „1,234“ und „1.234“ mit drei Nachkommastellen sind Tausender, sonst Dezimalstellen.
    if let Some(sep) = number.find(['.', ',']) {
        if number.len() - sep - 1 == 3 {
            number.remove(sep);
        } else {
            number.replace_range(sep..sep + 1, ".");
        }
    }
    let value = number.parse::<f64>().ok()? * if thousand { 1000.0 } else { 1.0 };
    let lower = unit.to_ascii_lowercase();
    let currency = if unit == "$" || lower.starts_with("usd") {
        "USD"
    } else if unit == "€" || lower == "eur" {
        "EUR"
    } else if unit == "£" || lower == "gbp" {
        "GBP"
    } else if lower == "chf" {
        "CHF"
    } else {
        return None;
    };
    if value <= 0.0 || value > 1e7 {
        return None;
    }
    Some(((value * 100.0).round() as i64, currency.to_string()))
}

/// Kasse: Einnahmen je Währung, geschätzte KI-Kosten (USD-Cent) und der Topf für neue Läufe:
/// `percent` % der USD-Einnahmen minus KI-Kosten.
pub fn ledger_summary(entries: &Value, percent: i64) -> Value {
    let mut income = Map::new();
    let mut costs = 0i64;
    for e in entries.as_array().into_iter().flatten() {
        let cents = int_field(e, "cents");
        if !e.is_object() || cents <= 0 {
            continue;
        }
        match e["kind"].as_str() {
            Some("einnahme") => {
                let currency = e["currency"].as_str().unwrap_or("USD").to_string();
                let sum = income.get(&currency).and_then(Value::as_i64).unwrap_or(0) + cents;
                income.insert(currency, json!(sum));
            }
            Some("kosten") => costs += cents,
            _ => {}
        }
    }
    let usd = income.get("USD").and_then(Value::as_i64).unwrap_or(0);
    json!({ "income": income, "costs_usd": costs, "pool_usd": usd * percent.clamp(0, 100) / 100 - costs })
}

/// Startet James aus dem Topf einen neuen Lauf? Nur eingeschaltet, mit Einnahmen, positivem Topf und höchstens einmal in 20 Stunden.
pub fn should_self_fund(summary: &Value, enabled: bool, last_start: i64, now: i64) -> bool {
    if !enabled || !summary.is_object() {
        return false;
    }
    let earned = summary["income"]
        .as_object()
        .is_some_and(|income| income.values().any(|v| v.as_i64().is_some_and(|c| c > 0)));
    earned && summary["pool_usd"].as_i64().unwrap_or(0) > 0 && now - last_start >= 20 * 3600
}

/// Geschätzte KI-Kosten in USD-Cent: Zeichen / 4 = Tokens, mal Preis je Million Tokens; aufgerundet.
pub fn estimate_cost_cents(characters: i64, price_per_million: f64) -> i64 {
    if characters <= 0 || price_per_million <= 0.0 {
        return 0;
    }
    (characters as f64 / 4.0 / 1e6 * price_per_million * 100.0).ceil() as i64
}

/// Stand des Geldes für einen eingereichten Auftrag: „offen“ (PR wartet), „angenommen“ (zusammengeführt),
/// „bezahlt“ (Algora meldet im Issue eine Auszahlung an `login`) oder „abgelehnt“ (ohne Zusammenführung geschlossen).
pub fn payment_stage(pull: &Value, issue_comments: &Value, login: &str) -> &'static str {
    if !pull.is_object() {
        return "offen";
    }
    let merged = pull["merged"].as_bool().unwrap_or(false) || pull["merged_at"].is_string();
    if !merged {
        return if pull["state"] == "closed" {
            "abgelehnt"
        } else {
            "offen"
        };
    }
    // Algora meldet eine Auszahlung als Kommentar seines Bots im Issue und nennt den Empfänger.
    // Die Vorlage des Bots („Steps to solve“, „/attempt“, Tabelle der Versuche) erwähnt Prämien und
    // Logins ebenfalls, ist aber keine Auszahlung; verlangt wird „@login has been awarded/paid“.
    if !login.is_empty() {
        let who = regex::escape(login);
        let Ok(paid) = Regex::new(&format!(
            r"(?i)@{who}\b[^\n]{{0,40}}?\b(has been|was|got|is)\s+(awarded|paid)\b|\b(awarded|paid)\s+(to\s+)?@{who}\b"
        )) else {
            return "angenommen";
        };
        for comment in issue_comments.as_array().into_iter().flatten() {
            if !comment["user"].is_object() {
                continue;
            }
            let author = text_field(&comment["user"], "login").to_ascii_lowercase();
            let body = text_field(comment, "body");
            let lower = body.to_ascii_lowercase();
            if !author.contains("algora")
                || lower.contains("/attempt")
                || lower.contains("/claim")
                || lower.contains("steps to solve")
            {
                continue;
            }
            if paid.is_match(&body) {
                return "bezahlt";
            }
        }
    }
    "angenommen"
}

/// GitHub-Fehler „HTTP 404“: der Pull Request existiert nicht (mehr).
fn is_not_found(error: &anyhow::Error) -> bool {
    error.to_string().contains("HTTP 404")
}

/// Text für „Wo ist mein Geld?“: Stand jedes eingereichten Auftrags und der nächste Schritt.
pub fn money_summary(status: &Value) -> String {
    let sent: Vec<&Value> = status["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["status"] == "eingereicht")
        .collect();
    if sent.is_empty() {
        return "Noch ist kein Geld unterwegs, weil noch kein Auftrag eingereicht wurde. So kommst du zu Geld: 1. In den Einstellungen \
                ChatGPT oder einen API-Schlüssel wählen. 2. Im Fenster „Bezahlte Aufträge“ den GitHub-Schlüssel speichern. 3. Auf \
                algora.io mit GitHub anmelden und die Auszahlung (Bankkonto über Stripe) einrichten. 4. „Autopilot 2h“ sagen. 5. Nimmt \
                ein Projekt den Pull Request an, zahlt Algora die Prämie; du überweist sie dort auf dein Bankkonto."
            .into();
    }
    let mut counts = [0; 4];
    let mut lines = String::new();
    for r in &sent {
        let pay = r["pay"].as_str().unwrap_or("");
        let (stage, slot) = match pay {
            "bezahlt" => ("bezahlt, liegt bei Algora", 0),
            "angenommen" => ("angenommen, Zahlung steht noch aus", 1),
            "abgelehnt" => ("abgelehnt, kein Geld", 3),
            _ => ("wartet auf das Projekt", 2),
        };
        counts[slot] += 1;
        let reward = text_field(r, "reward");
        lines += &format!(
            "\n- {}{}: {stage}",
            text_field(r, "title"),
            if reward.is_empty() {
                String::new()
            } else {
                format!(" ({reward})")
            }
        );
    }
    let mut text = format!(
        "Eingereicht: {}. Bezahlt: {}, angenommen: {}, wartet: {}, abgelehnt: {}.",
        sent.len(),
        counts[0],
        counts[1],
        counts[2],
        counts[3]
    );
    text += &lines;
    text += if counts[0] > 0 {
        "\nNächster Schritt: Auf algora.io unter Transaktionen die Auszahlung auf dein Bankkonto starten."
    } else if counts[1] > 0 {
        "\nNächster Schritt: Warten, bis Algora zahlt. Prüfe, ob dein Algora-Konto mit GitHub verbunden und die Auszahlung eingerichtet ist."
    } else {
        "\nNächster Schritt: Warten, bis die Projekte die Pull Requests prüfen. Das dauert oft Tage."
    };
    text
}

/// Hat schon jemand angekündigt, an dem Issue zu arbeiten (/attempt, /claim, „working on“)?
pub fn someone_working(comments: &Value) -> bool {
    static CLAIM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(^|\s)/(attempt|claim)\b|i('m| am) working on (this|it)|assign (this|it) to me",
        )
        .unwrap()
    });
    comments
        .as_array()
        .into_iter()
        .flatten()
        .any(|c| CLAIM.is_match(c["body"].as_str().unwrap_or("")))
}

// ---------------------------------------------------------------------------------------------------------------
// GitHub

struct GitHub<'a> {
    http: &'a reqwest::Client,
    token: &'a str,
}

impl GitHub<'_> {
    /// Ruft die GitHub-API mit dem Schlüssel des Nutzers. `target` = Pfad ab api.github.com oder volle URL.
    async fn call(
        &self,
        method: reqwest::Method,
        target: &str,
        body: Option<Value>,
        accept: &str,
        max_bytes: usize,
    ) -> Result<(u16, Vec<u8>)> {
        let url = if target.starts_with("https://") {
            target.to_string()
        } else {
            format!("https://api.github.com{target}")
        };
        let mut request = self
            .http
            .request(method, url)
            .header("User-Agent", "James-Desktop")
            .header("Accept", accept)
            .bearer_auth(self.token)
            .header("X-GitHub-Api-Version", "2022-11-28")
            .timeout(Duration::from_secs(30));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let mut response = request.send().await?;
        if response
            .content_length()
            .is_some_and(|size| size > max_bytes as u64)
        {
            bail!("Netzwerkantwort überschreitet die Größenbegrenzung.");
        }
        let status = response.status().as_u16();
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if data.len() + chunk.len() > max_bytes {
                bail!("Netzwerkantwort überschreitet die Größenbegrenzung.");
            }
            data.extend_from_slice(&chunk);
        }
        Ok((status, data))
    }

    async fn status(
        &self,
        method: reqwest::Method,
        target: &str,
        body: Option<Value>,
    ) -> Result<u16> {
        Ok(self
            .call(method, target, body, "application/vnd.github+json", 4 << 20)
            .await?
            .0)
    }

    async fn json(
        &self,
        method: reqwest::Method,
        target: &str,
        body: Option<Value>,
    ) -> Result<Value> {
        let (status, data) = self
            .call(method, target, body, "application/vnd.github+json", 4 << 20)
            .await?;
        if status == 401 {
            bail!("GitHub hat den Zugang abgelehnt. Bitte den GitHub-Schlüssel in den Einstellungen prüfen.");
        }
        let parsed = serde_json::from_slice::<Value>(&data).ok();
        if !(200..300).contains(&status) {
            let message = parsed
                .as_ref()
                .map(|p| text_field(p, "message"))
                .unwrap_or_default();
            bail!(
                "GitHub antwortet mit HTTP {status}{}.",
                if message.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", clip(message, 200))
                }
            );
        }
        parsed.ok_or_else(|| anyhow!("GitHub hat keine gültige Antwort geliefert."))
    }

    async fn get(&self, target: &str) -> Result<Value> {
        self.json(reqwest::Method::GET, target, None).await
    }
}

const SYSTEM: &str = "You are a careful, experienced open-source developer. You only propose changes you are sure about. \
                      Reply with exactly one JSON object and nothing else.";

fn issue_block(issue: &IssueRef, title: &str, reward: &str, body: &str) -> String {
    format!(
        "Repository: {}/{}\nIssue #{}: {title}\nReward: {}\n\nIssue text:\n{}\n",
        issue.owner,
        issue.repo,
        issue.number,
        if reward.is_empty() { "unknown" } else { reward },
        clip(
            if body.is_empty() {
                "(empty)".into()
            } else {
                body.to_string()
            },
            6000
        )
    )
}

/// Ein Modellaufruf ohne Werkzeuge; zählt die Zeichen für die Kostenschätzung.
struct Asker {
    provider: Cancellable,
    characters: AtomicI64,
}

impl Asker {
    async fn ask(&self, system: &str, prompt: String) -> Result<String> {
        self.characters
            .fetch_add((system.len() + prompt.len()) as i64, Ordering::SeqCst);
        let messages = vec![Msg::user(prompt)];
        let mut out = String::new();
        {
            let mut sink = |chunk: Chunk| {
                if let Chunk::Text(text) = chunk {
                    out.push_str(&text);
                }
            };
            self.provider
                .run(
                    Turn {
                        system,
                        messages: &messages,
                        tools: &[],
                    },
                    &mut sink,
                )
                .await?;
        }
        self.characters
            .fetch_add(out.len() as i64, Ordering::SeqCst);
        Ok(out)
    }
}

/// Der Lauf wurde gestoppt.
struct Stopped;

// ---------------------------------------------------------------------------------------------------------------
// Zustand

#[derive(Debug, Clone, Default)]
struct RunResult {
    title: String,
    url: String,
    reward: String,
    status: String,
    detail: String,
    pr: String,
    /// Geld-Stand eingereichter Aufträge: offen, angenommen, bezahlt oder abgelehnt; leer = noch nicht geprüft.
    pay: String,
    /// Art der Aufgabe laut KI: docs, typo, bug, test, translation oder other.
    kind: String,
}

impl RunResult {
    fn to_json(&self) -> Value {
        json!({ "title": self.title, "url": self.url, "reward": self.reward, "status": self.status,
                "detail": self.detail, "pr": self.pr, "pay": self.pay, "kind": self.kind })
    }
    fn from_json(item: &Value) -> Self {
        let f = |key| text_field(item, key);
        Self {
            title: f("title"),
            url: f("url"),
            reward: f("reward"),
            status: f("status"),
            detail: f("detail"),
            pr: f("pr"),
            pay: f("pay"),
            kind: f("kind"),
        }
    }
}

#[derive(Debug, Clone)]
struct Entry {
    time: i64,
    cents: i64,
    /// einnahme oder kosten
    kind: String,
    currency: String,
    text: String,
    reference: String,
}

impl Entry {
    fn to_json(&self) -> Value {
        json!({ "time": self.time, "cents": self.cents, "kind": self.kind, "currency": self.currency,
                "text": self.text, "ref": self.reference })
    }
}

struct Inner {
    state: String,
    started: i64,
    deadline: i64,
    step: String,
    submitted: i64,
    results: Vec<RunResult>,
    done_urls: BTreeSet<String>,
    login: String,
    ledger: Vec<Entry>,
    self_funded: bool,
    percent: i64,
    price_per_million: f64,
    flat_rate: bool,
    last_funded_start: i64,
    last_check: i64,
    /// Nummer des aktuellen Laufs; ein gestoppter älterer Lauf ändert den Zustand eines neuen nicht.
    run: u64,
    /// Stopp-Signal des aktuellen Laufs.
    cancel: Arc<AtomicBool>,
}

impl Inner {
    fn results_json(&self, newest: usize) -> Value {
        Value::Array(
            self.results
                .iter()
                .rev()
                .take(newest)
                .map(RunResult::to_json)
                .collect(),
        )
    }

    fn strategy(&self) -> Strategy {
        learn_strategy(&self.results_json(self.results.len()))
    }

    fn ledger_json(&self) -> Value {
        let entries = Value::Array(self.ledger.iter().map(Entry::to_json).collect());
        let mut summary = ledger_summary(&entries, self.percent);
        summary["entries"] = Value::Array(
            self.ledger
                .iter()
                .rev()
                .take(15)
                .map(Entry::to_json)
                .collect(),
        );
        summary["self_funded"] = json!(self.self_funded);
        summary["percent"] = json!(self.percent);
        summary["price_per_million"] = json!(self.price_per_million);
        summary["last_funded_start"] = if self.last_funded_start != 0 {
            json!(self.last_funded_start)
        } else {
            Value::Null
        };
        summary
    }

    fn add_entry(&mut self, entry: Entry) {
        if !entry.reference.is_empty()
            && self
                .ledger
                .iter()
                .any(|e| e.kind == entry.kind && e.reference == entry.reference)
        {
            return;
        }
        self.ledger.push(entry);
    }

    fn status(&self) -> Value {
        // Was bisher funktioniert hat: bewährte Projekte und Aufgabenarten, beste zuerst.
        let strategy = self.strategy();
        let mut repos: Vec<(&String, &Track)> = strategy.repos.iter().collect();
        repos.sort_by_key(|(_, t)| std::cmp::Reverse(t.score()));
        let works: Vec<Value> = repos
            .into_iter()
            .filter(|(_, t)| t.accepted + t.paid > 0)
            .take(5)
            .map(|(repo, t)| json!({ "repo": repo, "sent": t.sent, "accepted": t.accepted, "paid": t.paid, "rejected": t.rejected }))
            .collect();
        let optional = |v: i64| if v != 0 { json!(v) } else { Value::Null };
        json!({
            "state": self.state,
            "started": optional(self.started),
            "deadline": optional(self.deadline),
            "step": self.step,
            "submitted": self.submitted,
            "limit": MAX_SUBMISSIONS,
            "results": self.results_json(30),
            "strategy": { "works": works, "hint": strategy_hint(&strategy) },
            "ledger": self.ledger_json(),
        })
    }

    fn keep_going(&self, run: u64) -> bool {
        self.run == run
            && !self.cancel.load(Ordering::SeqCst)
            && self.state == "running"
            && unix_now() < self.deadline
            && self.submitted < MAX_SUBMISSIONS
    }
}

/// Windows-Benachrichtigung mit Titel und Text.
pub type Notify = Arc<dyn Fn(&str, &str) + Send + Sync>;

pub struct Hooks {
    /// Benachrichtigung am Ende eines Laufs.
    pub notify: Notify,
    /// Meldet jede Änderung des Zustands an die Oberfläche.
    pub changed: Arc<dyn Fn(Value) + Send + Sync>,
}

pub struct Autopilot {
    store: Option<PathBuf>,
    hooks: Hooks,
    http: reqwest::Client,
    inner: Mutex<Inner>,
}

impl Autopilot {
    /// `store` = Datei für frühere Ergebnisse; None = nur im Speicher.
    pub fn new(store: Option<PathBuf>, http: reqwest::Client, hooks: Hooks) -> Arc<Self> {
        let mut inner = Inner {
            state: "idle".into(),
            started: 0,
            deadline: 0,
            step: String::new(),
            submitted: 0,
            results: Vec::new(),
            done_urls: BTreeSet::new(),
            login: String::new(),
            ledger: Vec::new(),
            self_funded: false,
            percent: 50,
            price_per_million: 5.0,
            flat_rate: false,
            last_funded_start: 0,
            last_check: 0,
            run: 0,
            cancel: Arc::new(AtomicBool::new(true)),
        };
        // Keine oder kaputte Datei: frisch beginnen.
        if let Some(saved) = store
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
            .filter(Value::is_object)
        {
            inner.done_urls = saved["done"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|u| u.as_str().map(String::from))
                .collect();
            inner.results = saved["results"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|item| item.is_object())
                .map(RunResult::from_json)
                .collect();
            inner.ledger = saved["ledger"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|item| item.is_object() && int_field(item, "cents") > 0)
                .map(|item| Entry {
                    time: int_field(item, "time"),
                    cents: int_field(item, "cents"),
                    kind: text_field(item, "kind"),
                    currency: text_field(item, "currency"),
                    text: text_field(item, "text"),
                    reference: text_field(item, "ref"),
                })
                .collect();
            let config = &saved["config"];
            if config.is_object() {
                inner.self_funded = config["self_funded"].as_bool().unwrap_or(false);
                inner.percent = config["percent"].as_i64().unwrap_or(50).clamp(0, 100);
                inner.price_per_million = config["price_per_million"]
                    .as_f64()
                    .unwrap_or(5.0)
                    .clamp(0.0, 200.0);
                inner.last_funded_start = int_field(config, "last_funded_start");
            }
        }
        Arc::new(Self {
            store,
            hooks,
            http,
            inner: Mutex::new(inner),
        })
    }

    fn persist(&self, inner: &Inner) {
        let Some(path) = &self.store else { return };
        let first = inner.results.len().saturating_sub(50);
        let from = inner.ledger.len().saturating_sub(500);
        let data = json!({
            "done": inner.done_urls,
            "results": inner.results[first..].iter().map(RunResult::to_json).collect::<Vec<_>>(),
            "ledger": inner.ledger[from..].iter().map(Entry::to_json).collect::<Vec<_>>(),
            "config": { "self_funded": inner.self_funded, "percent": inner.percent,
                        "price_per_million": inner.price_per_million, "last_funded_start": inner.last_funded_start },
        });
        // Nicht gespeichert: Der Lauf geht trotzdem weiter.
        let temp = path.with_extension("json.tmp");
        if std::fs::write(&temp, data.to_string()).is_ok() {
            let _ = std::fs::rename(&temp, path);
        }
    }

    /// Ändert den Zustand unter der Sperre und meldet den neuen Stand an die Oberfläche.
    fn update<T>(&self, change: impl FnOnce(&mut Inner) -> T) -> (T, Value) {
        let (result, snapshot) = {
            let mut inner = self.inner.lock().unwrap();
            let result = change(&mut inner);
            (result, inner.status())
        };
        (self.hooks.changed)(snapshot.clone());
        (result, snapshot)
    }

    pub fn status(&self) -> Value {
        self.inner.lock().unwrap().status()
    }

    /// Zeitpunkt der letzten Prüfung des Geld-Stands (für die regelmäßige Prüfung im Hintergrund).
    pub fn last_check(&self) -> i64 {
        self.inner.lock().unwrap().last_check
    }

    /// Soll jetzt ein Lauf aus dem Topf starten?
    pub fn wants_funded_run(&self, now: i64) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.state != "running"
            && should_self_fund(
                &inner.ledger_json(),
                inner.self_funded,
                inner.last_funded_start,
                now,
            )
    }

    /// Selbstfinanzierte Läufe ein/aus, Anteil der Einnahmen für neue Läufe und KI-Preis je Million Tokens (USD).
    pub fn configure(
        &self,
        self_funded: bool,
        percent: i64,
        price_per_million: f64,
    ) -> Result<Value> {
        if !(0..=100).contains(&percent) {
            bail!("Der Anteil muss zwischen 0 und 100 Prozent liegen.");
        }
        if !(0.0..=200.0).contains(&price_per_million) {
            bail!("Der KI-Preis muss zwischen 0 und 200 US-Dollar je Million Tokens liegen.");
        }
        Ok(self
            .update(|inner| {
                inner.self_funded = self_funded;
                inner.percent = percent;
                inner.price_per_million = price_per_million;
                self.persist(inner);
            })
            .1)
    }

    pub fn stop(&self) -> Value {
        self.update(|inner| {
            inner.cancel.store(true, Ordering::SeqCst);
            if inner.state == "running" {
                inner.state = "stopped".into();
                inner.step = "Gestoppt.".into();
            }
        })
        .1
    }

    /// Startet einen Lauf. `flat_rate` = Anbieter mit Pauschale (ChatGPT-Plan): keine KI-Kosten.
    /// `funded` = aus dem Topf gestartet.
    pub fn start(
        self: &Arc<Self>,
        seconds: i64,
        provider: Arc<dyn Provider>,
        token: String,
        now: i64,
        flat_rate: bool,
        funded: bool,
    ) -> Result<Value> {
        if !(MIN_SECONDS..=MAX_SECONDS).contains(&seconds) {
            bail!("Der Autopilot läuft zwischen 1 Minute und 8 Stunden.");
        }
        if token.trim().is_empty() {
            bail!("Der Autopilot braucht einen GitHub-Schlüssel.");
        }
        let (run, cancel) = {
            let mut inner = self.inner.lock().unwrap();
            if inner.state == "running" {
                bail!("Der Autopilot läuft schon.");
            }
            inner.cancel.store(true, Ordering::SeqCst);
            inner.cancel = Arc::new(AtomicBool::new(false));
            inner.run += 1;
            inner.state = "running".into();
            inner.started = now;
            inner.deadline = now + seconds;
            inner.submitted = 0;
            inner.step = if funded {
                "Startet, bezahlt aus den Einnahmen …"
            } else {
                "Startet …"
            }
            .into();
            inner.flat_rate = flat_rate;
            if funded {
                inner.last_funded_start = now;
                self.persist(&inner);
            }
            (inner.run, inner.cancel.clone())
        };
        let this = self.clone();
        tauri::async_runtime::spawn(async move { this.run(run, cancel, provider, token).await });
        Ok(self.status())
    }

    fn step(&self, run: u64, text: &str) {
        let mut inner = self.inner.lock().unwrap();
        if inner.run != run {
            return;
        }
        inner.step = text.into();
        let snapshot = inner.status();
        drop(inner);
        (self.hooks.changed)(snapshot);
    }

    fn record(&self, run: u64, result: RunResult) {
        self.update(|inner| {
            // Eingereichte und eindeutig unpassende Aufträge nicht noch einmal versuchen; Netzfehler schon.
            if result.status != "fehlgeschlagen" {
                inner.done_urls.insert(result.url.clone());
            }
            if result.status == "eingereicht" && inner.run == run {
                inner.submitted += 1;
            }
            inner.results.push(result);
            self.persist(inner);
        });
    }

    async fn login(&self, github: &GitHub<'_>) -> Result<String> {
        let known = self.inner.lock().unwrap().login.clone();
        if !known.is_empty() {
            return Ok(known);
        }
        let login = text_field(&github.get("/user").await?, "login");
        self.inner.lock().unwrap().login = login.clone();
        Ok(login)
    }

    /// Fragt bei GitHub nach, ob eingereichte Pull Requests angenommen und bezahlt wurden (höchstens die 10 neuesten).
    /// Neu bezahlte Aufträge kommen als Einnahme in die Kasse.
    pub async fn check_payments(&self, token: &str) -> Result<Value> {
        let github = GitHub {
            http: &self.http,
            token,
        };
        let items: Vec<(String, String)> = {
            let inner = self.inner.lock().unwrap();
            inner
                .results
                .iter()
                .rev()
                .filter(|r| {
                    r.status == "eingereicht"
                        && !r.pr.is_empty()
                        && r.pay != "bezahlt"
                        && r.pay != "abgelehnt"
                })
                .take(10)
                .map(|r| (r.pr.clone(), r.url.clone()))
                .collect()
        };
        let login = if items.is_empty() {
            String::new()
        } else {
            match self.login(&github).await {
                Ok(login) => login,
                Err(error) => {
                    // Auch ein Fehlschlag zählt als Versuch, sonst wird jede Minute neu gefragt.
                    self.update(|inner| inner.last_check = unix_now());
                    return Err(error);
                }
            }
        };
        let mut stages = Vec::new();
        for (pr, url) in &items {
            let Some(pull) = parse_pull_url(pr) else {
                continue;
            };
            let data = match github
                .get(&format!(
                    "/repos/{}/{}/pulls/{}",
                    pull.owner, pull.repo, pull.number
                ))
                .await
            {
                Ok(data) => data,
                Err(error) => {
                    if is_not_found(&error) {
                        stages.push((pr.clone(), "abgelehnt"));
                    } else {
                        eprintln!("Zahlungsstand für {pr} nicht abrufbar: {error:#}");
                    }
                    continue;
                }
            };
            let mut comments = json!([]);
            if let (true, Some(issue)) = (
                data["merged"].as_bool().unwrap_or(false),
                parse_issue_url(url),
            ) {
                match github
                    .get(&format!(
                        "/repos/{}/{}/issues/{}/comments?per_page=100",
                        issue.owner, issue.repo, issue.number
                    ))
                    .await
                {
                    Ok(list) => comments = list,
                    Err(error) => {
                        // Ohne Kommentare lässt sich „bezahlt“ nicht erkennen; zusammengeführt bleibt wahr.
                        eprintln!("Issue-Kommentare für {pr} nicht abrufbar: {error:#}");
                    }
                }
            }
            stages.push((pr.clone(), payment_stage(&data, &comments, &login)));
        }
        Ok(self
            .update(|inner| {
                let now = unix_now();
                for index in 0..inner.results.len() {
                    for (pr, stage) in &stages {
                        if inner.results[index].pr != *pr {
                            continue;
                        }
                        let r = inner.results[index].clone();
                        if *stage == "bezahlt" && r.pay != "bezahlt" {
                            if let Some((cents, currency)) = parse_money(&r.reward) {
                                inner.add_entry(Entry {
                                    time: now,
                                    cents,
                                    kind: "einnahme".into(),
                                    currency,
                                    text: format!("Prämie: {}", r.title),
                                    reference: r.pr.clone(),
                                });
                            }
                        }
                        inner.results[index].pay = stage.to_string();
                    }
                }
                inner.last_check = now;
                if !stages.is_empty() {
                    self.persist(inner);
                }
            })
            .1)
    }

    /// Wartet bis zu `seconds`, endet aber sofort beim Stopp.
    async fn pause(cancel: &AtomicBool, seconds: i64) {
        let end = tokio::time::Instant::now() + Duration::from_secs(seconds.max(0) as u64);
        while tokio::time::Instant::now() < end && !cancel.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    async fn run(
        self: Arc<Self>,
        run: u64,
        cancel: Arc<AtomicBool>,
        provider: Arc<dyn Provider>,
        token: String,
    ) {
        let asker = Asker {
            provider: Cancellable {
                inner: provider,
                cancel: cancel.clone(),
            },
            characters: AtomicI64::new(0),
        };
        let keep_going = || self.inner.lock().unwrap().keep_going(run);
        let mut tried = HashSet::new();
        // Erst den Stand früherer Einreichungen holen: Er bestimmt, welche Projekte bevorzugt werden.
        self.step(run, "Prüft frühere Einreichungen …");
        let _ = self.check_payments(&token).await;
        'outer: while keep_going() {
            self.step(run, "Sucht bezahlte Aufträge auf GitHub …");
            let offers = match crate::tools::earnings::search_paid_issues(
                &self.http,
                Duration::from_secs(20),
            )
            .await
            {
                Ok(offers) => {
                    let strategy = self.inner.lock().unwrap().strategy();
                    rank_offers(offers, &strategy)
                }
                Err(error) => {
                    self.step(
                        run,
                        &format!("Suche fehlgeschlagen: {error} Neuer Versuch in 2 Minuten."),
                    );
                    Vec::new()
                }
            };
            let mut worked = false;
            for offer in &offers {
                if !keep_going() || tried.len() >= MAX_CANDIDATES {
                    break;
                }
                let done = self.inner.lock().unwrap().done_urls.contains(&offer.url);
                if done || tried.contains(&offer.url) || parse_issue_url(&offer.url).is_none() {
                    continue;
                }
                tried.insert(offer.url.clone());
                worked = true;
                if self
                    .work_on(run, offer, &asker, &token, &cancel)
                    .await
                    .is_err()
                {
                    break 'outer;
                }
            }
            if !keep_going() {
                break;
            }
            // Alles Passende versucht: auf neue Ausschreibungen warten, höchstens bis zum Ende.
            let left = (self.inner.lock().unwrap().deadline - unix_now()).max(0);
            let wait = (if worked { 600 } else { 120 }).min(left);
            self.step(
                run,
                if offers.is_empty() {
                    "Wartet auf GitHub …"
                } else {
                    "Wartet auf neue Aufträge …"
                },
            );
            Self::pause(&cancel, wait).await;
        }
        let characters = asker.characters.load(Ordering::SeqCst);
        let ((stopped, submitted), _) = self.update(|inner| {
            let cost = if inner.flat_rate {
                0
            } else {
                estimate_cost_cents(characters, inner.price_per_million)
            };
            if cost > 0 {
                inner.add_entry(Entry {
                    time: unix_now(),
                    cents: cost,
                    kind: "kosten".into(),
                    currency: "USD".into(),
                    text: format!(
                        "KI-Kosten eines Laufs (geschätzt, {} Tokens)",
                        characters / 4
                    ),
                    reference: String::new(),
                });
            }
            self.persist(inner);
            if inner.run != run {
                return (true, 0);
            }
            if inner.state == "running" {
                inner.state = "finished".into();
            }
            inner.step = if inner.state == "stopped" {
                "Gestoppt.".into()
            } else if inner.submitted >= MAX_SUBMISSIONS {
                format!("Fertig: Grenze von {MAX_SUBMISSIONS} Einreichungen erreicht.")
            } else {
                "Fertig: Zeit abgelaufen.".into()
            };
            (inner.state == "stopped", inner.submitted)
        });
        if stopped {
            return;
        }
        let text = if submitted == 0 {
            "Diesmal nichts eingereicht. Details im Fenster „Bezahlte Aufträge“.".to_string()
        } else {
            format!(
                "{submitted} {} eingereicht. Die Links stehen im Fenster „Bezahlte Aufträge“.",
                if submitted == 1 {
                    "Auftrag"
                } else {
                    "Aufträge"
                }
            )
        };
        (self.hooks.notify)("Autopilot fertig", &text);
    }

    /// Bearbeitet einen Auftrag. Err = der Lauf wurde gestoppt.
    async fn work_on(
        &self,
        run: u64,
        offer: &PaidIssue,
        asker: &Asker,
        token: &str,
        cancel: &AtomicBool,
    ) -> std::result::Result<(), Stopped> {
        let mut result = RunResult {
            title: offer.title.clone(),
            url: offer.url.clone(),
            reward: offer.reward.clone(),
            status: "übersprungen".into(),
            ..Default::default()
        };
        match self
            .attempt(run, offer, asker, token, cancel, &mut result)
            .await
        {
            _ if cancel.load(Ordering::SeqCst) => Err(Stopped),
            Ok(Some(why)) => {
                result.detail = why;
                self.record(run, result);
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(error) => {
                result.status = "fehlgeschlagen".into();
                result.detail = clip(error.to_string(), 300);
                self.record(run, result);
                Ok(())
            }
        }
    }

    /// Ok(Some(Grund)) = übersprungen, Ok(None) = eingereicht oder nichts mehr zu tun.
    async fn attempt(
        &self,
        run: u64,
        offer: &PaidIssue,
        asker: &Asker,
        token: &str,
        cancel: &AtomicBool,
        result: &mut RunResult,
    ) -> Result<Option<String>> {
        let skip = |why: &str| Ok(Some(why.to_string()));
        let issue_ref =
            parse_issue_url(&offer.url).ok_or_else(|| anyhow!("Ungültiger Auftrag."))?;
        let github = GitHub {
            http: &self.http,
            token,
        };
        let short_title: String = offer.title.chars().take(60).collect();
        let short_title = if short_title.len() < offer.title.len() {
            clip(offer.title.clone(), 60)
        } else {
            short_title
        };
        self.step(run, &format!("Liest „{short_title}“ …"));
        let base = format!("/repos/{}/{}", issue_ref.owner, issue_ref.repo);
        let issue = github
            .get(&format!("{base}/issues/{}", issue_ref.number))
            .await?;
        if issue["state"] != "open" {
            return skip("Nicht mehr offen.");
        }
        if issue.get("pull_request").is_some() {
            return skip("Ist ein Pull Request.");
        }
        if issue.get("assignee").is_some_and(|a| !a.is_null()) {
            return skip("Schon jemandem zugewiesen.");
        }
        if int_field(&issue, "comments") > 0 {
            let comments = github
                .get(&format!(
                    "{base}/issues/{}/comments?per_page=50",
                    issue_ref.number
                ))
                .await?;
            if someone_working(&comments) {
                return skip("Jemand arbeitet schon daran.");
            }
        }
        let repo = github.get(&base).await?;
        if repo["archived"].as_bool().unwrap_or(false) {
            return skip("Projekt ist archiviert.");
        }
        let login = self.inner.lock().unwrap().login.clone();
        if !login.is_empty() && login.eq_ignore_ascii_case(&issue_ref.owner) {
            return skip("Eigenes Projekt.");
        }
        let branch = text_field(&repo, "default_branch");
        if branch.is_empty() {
            return skip("Projekt ohne Hauptzweig.");
        }
        let (status, body) = github
            .call(
                reqwest::Method::GET,
                &format!(
                    "{base}/git/trees/{}?recursive=1",
                    urlencoding::encode(&branch)
                ),
                None,
                "application/vnd.github+json",
                16 << 20,
            )
            .await?;
        let Some(entries) = serde_json::from_slice::<Value>(&body)
            .ok()
            .filter(|v| (200..300).contains(&status) && v.is_object())
        else {
            return skip("Dateiliste nicht lesbar.");
        };
        let mut paths = String::new();
        let mut known = BTreeSet::new();
        for entry in entries["tree"].as_array().into_iter().flatten() {
            if entry["type"] != "blob" {
                continue;
            }
            let path = text_field(entry, "path");
            if !safe_path(&path) || int_field(entry, "size") > MAX_FILE_BYTES {
                continue;
            }
            known.insert(path.clone());
            if known.len() <= 1500 {
                paths += &path;
                paths.push('\n');
            }
        }
        if known.is_empty() {
            return skip("Keine passenden Dateien.");
        }
        let about = issue_block(
            &issue_ref,
            &text_field(&issue, "title"),
            &offer.reward,
            &text_field(&issue, "body"),
        );
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }

        self.step(run, &format!("Prüft, ob „{short_title}“ machbar ist …"));
        let experience = strategy_hint(&self.inner.lock().unwrap().strategy());
        let triage = extract_json(
            &asker
                .ask(
                    SYSTEM,
                    format!(
                        "{about}{experience}\nFiles in the repository:\n{paths}\
                         \nDecide whether you can solve this issue completely by editing at most 3 of these existing text \
                         files, without new files, without new dependencies and without running any code. Say yes only \
                         if you are confident the maintainers would accept your change.\n\
                         Reply with JSON only: {{\"doable\": true or false, \"reason\": \"short reason in German\", \
                         \"kind\": \"docs, typo, bug, test, translation or other\", \"files\": [\"path\", ...]}}"
                    ),
                )
                .await?,
        )?;
        result.kind = utf8_prefix(&text_field(&triage, "kind").to_ascii_lowercase(), 20);
        if !triage["doable"].as_bool().unwrap_or(false) {
            return Ok(Some(format!(
                "Zu groß oder unklar: {}",
                clip(text_field(&triage, "reason"), 200)
            )));
        }
        let mut files: Vec<(String, String)> = Vec::new();
        for path in triage["files"].as_array().into_iter().flatten() {
            let Some(path) = path.as_str().filter(|p| known.contains(*p)) else {
                continue;
            };
            if files.len() >= MAX_FILES {
                continue;
            }
            let (status, raw) = github
                .call(
                    reqwest::Method::GET,
                    &format!(
                        "{base}/contents/{}?ref={}",
                        encode_repo_path(path),
                        urlencoding::encode(&branch)
                    ),
                    None,
                    "application/vnd.github.raw",
                    4 << 20,
                )
                .await?;
            let text = String::from_utf8(raw)
                .ok()
                .filter(|_| (200..300).contains(&status));
            let Some(text) = text else {
                return Ok(Some(format!("Datei nicht lesbar: {path}")));
            };
            files.push((path.to_string(), text));
        }
        if files.is_empty() {
            return skip("Die KI hat keine passende Datei gefunden.");
        }
        let mut contents = String::new();
        let mut allowed = BTreeSet::new();
        for (path, text) in &files {
            allowed.insert(path.clone());
            contents += &format!("=== {path} ===\n{text}\n");
        }
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }

        self.step(run, &format!("Arbeitet an „{short_title}“ …"));
        let plan = extract_json(
            &asker
                .ask(
                    SYSTEM,
                    format!(
                        "{about}\nFiles:\n{contents}\
                         \nMake the smallest correct change that fully solves the issue. Follow the existing style.\n\
                         Reply with JSON only: {{\"title\": \"short pull request title in English\", \"summary\": \
                         \"2 to 4 sentences in English describing the change\", \"edits\": [{{\"path\": \"file path\", \
                         \"find\": \"exact text copied from the file, unique, a few lines\", \"replace\": \"new text\"}}]}}\n\
                         If you cannot solve it with confidence, reply {{\"edits\": [], \"reason\": \"short German reason\"}}."
                    ),
                )
                .await?,
        )?;
        let edits = parse_edits(&plan, &allowed)?;
        if edits.is_empty() {
            return Ok(Some(format!(
                "Keine sichere Lösung gefunden: {}",
                clip(text_field(&plan, "reason"), 200)
            )));
        }
        let mut changed = Vec::new();
        let mut diff = String::new();
        for (path, text) in &files {
            let mine: Vec<Edit> = edits.iter().filter(|e| e.path == *path).cloned().collect();
            if mine.is_empty() {
                continue;
            }
            let updated = apply_edits(text.clone(), &mine)?;
            if updated == *text {
                continue;
            }
            changed.push((path.clone(), updated));
            for edit in &mine {
                diff += &format!("--- {path}\n- {}\n+ {}\n", edit.find, edit.replace);
            }
        }
        if changed.is_empty() {
            return skip("Die Lösung hätte nichts geändert.");
        }
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }

        self.step(
            run,
            &format!("Prüft die eigene Lösung für „{short_title}“ …"),
        );
        let review = extract_json(
            &asker
                .ask(
                    SYSTEM,
                    format!(
                        "{about}\nOriginal files:\n{}\nProposed change:\n{diff}\
                         \nAct as a strict maintainer of this project. Does this change fully and correctly solve the \
                         issue without breaking anything or leaving parts undone? Reply with JSON only: {{\"ok\": true or \
                         false, \"problems\": \"short German text\"}}",
                        clip(contents, 30000)
                    ),
                )
                .await?,
        )?;
        if !review["ok"].as_bool().unwrap_or(false) {
            return Ok(Some(format!(
                "Eigene Prüfung nicht bestanden: {}",
                clip(text_field(&review, "problems"), 200)
            )));
        }
        if !self.inner.lock().unwrap().keep_going(run) {
            return Ok(None);
        }

        self.step(run, &format!("Reicht „{short_title}“ ein …"));
        let mut title = text_field(&plan, "title").trim().to_string();
        if title.is_empty() {
            title = format!("Fix #{}", issue_ref.number);
        }
        result.pr = self
            .submit(
                &github,
                &issue_ref,
                &repo,
                &clip(title, 120),
                &text_field(&plan, "summary"),
                &changed,
                cancel,
            )
            .await?;
        result.status = "eingereicht".into();
        result.pay = "offen".into();
        result.detail = "Pull Request offen. Gezahlt wird, wenn das Projekt ihn annimmt.".into();
        self.record(run, result.clone());
        Ok(None)
    }

    /// Fork, Arbeitszweig, Dateien und Pull Request. Liefert die Adresse des Pull Requests.
    #[allow(clippy::too_many_arguments)]
    async fn submit(
        &self,
        github: &GitHub<'_>,
        issue: &IssueRef,
        repo: &Value,
        title: &str,
        summary: &str,
        files: &[(String, String)],
        cancel: &AtomicBool,
    ) -> Result<String> {
        use base64::Engine;
        use reqwest::Method;
        let login = self.login(github).await?;
        if login.is_empty() {
            bail!("GitHub-Konto nicht lesbar.");
        }
        if login.eq_ignore_ascii_case(&issue.owner) {
            bail!("Eigenes Projekt.");
        }
        let branch = text_field(repo, "default_branch");
        let upstream = format!("/repos/{}/{}", issue.owner, issue.repo);
        let fork = github
            .json(
                Method::POST,
                &format!("{upstream}/forks"),
                Some(json!({ "default_branch_only": true })),
            )
            .await?;
        let fork_owner = fork["owner"]["login"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| login.clone());
        let fork_name = text_field(&fork, "name");
        if fork_name.is_empty() {
            bail!("Kopie des Projekts (Fork) nicht angelegt.");
        }
        let mine = format!("/repos/{fork_owner}/{fork_name}");
        // GitHub legt den Fork im Hintergrund an; bis zu einer Minute warten.
        let mut ready = false;
        for _ in 0..30 {
            let status = github
                .status(
                    Method::GET,
                    &format!("{mine}/branches/{}", urlencoding::encode(&branch)),
                    None,
                )
                .await?;
            ready = (200..300).contains(&status);
            if ready || cancel.load(Ordering::SeqCst) {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        if !ready {
            bail!("Die Kopie des Projekts ist noch nicht bereit.");
        }
        let _ = github
            .status(
                Method::POST,
                &format!("{mine}/merge-upstream"),
                Some(json!({ "branch": branch })),
            )
            .await;
        let head = github
            .get(&format!(
                "{upstream}/git/ref/heads/{}",
                urlencoding::encode(&branch)
            ))
            .await?;
        let sha = head["object"]["sha"].as_str().unwrap_or("").to_string();
        if sha.is_empty() {
            bail!("Stand des Projekts nicht lesbar.");
        }
        let mut work = format!("james/issue-{}", issue.number);
        let refs = format!("{mine}/git/refs");
        let create = |work: String| {
            github.status(
                Method::POST,
                &refs,
                Some(json!({ "ref": format!("refs/heads/{work}"), "sha": sha })),
            )
        };
        let mut created = create(work.clone()).await?;
        if created == 422 {
            work = format!("{work}-{}", unix_now());
            created = create(work.clone()).await?;
        }
        if !(200..300).contains(&created) {
            bail!("Arbeitszweig nicht angelegt (HTTP {created}).");
        }
        for (path, content) in files {
            let current = github
                .get(&format!(
                    "{mine}/contents/{}?ref={}",
                    encode_repo_path(path),
                    urlencoding::encode(&work)
                ))
                .await?;
            github
                .json(
                    Method::PUT,
                    &format!("{mine}/contents/{}", encode_repo_path(path)),
                    Some(json!({
                        "message": clip(format!("Fix #{}: {title}", issue.number), 100),
                        "content": base64::engine::general_purpose::STANDARD.encode(content),
                        "sha": text_field(&current, "sha"),
                        "branch": work,
                    })),
                )
                .await?;
        }
        let pull = github
            .json(
                Method::POST,
                &format!("{upstream}/pulls"),
                Some(json!({
                    "title": title,
                    "head": format!("{fork_owner}:{work}"),
                    "base": branch,
                    "body": pr_body(issue, summary),
                    "maintainer_can_modify": true,
                })),
            )
            .await?;
        Ok(text_field(&pull, "html_url"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(url: &str) -> PaidIssue {
        PaidIssue {
            title: url.into(),
            url: url.into(),
            reward: "$10".into(),
            source: String::new(),
            note: String::new(),
        }
    }

    #[test]
    fn urls_paths_and_edits() {
        let issue = parse_issue_url("https://github.com/a-b/c.d/issues/42").unwrap();
        assert_eq!(
            (issue.owner.as_str(), issue.repo.as_str(), issue.number),
            ("a-b", "c.d", 42)
        );
        assert!(parse_issue_url("https://github.com/a/../issues/1").is_none());
        assert!(parse_issue_url("https://github.com/a/b/pull/1").is_none());
        assert!(parse_issue_url("https://superteam.fun/earn/listing/write-an-article").is_none());
        assert_eq!(
            parse_pull_url("https://github.com/a/b/pull/7")
                .unwrap()
                .number,
            7
        );
        assert!(safe_path("docs/README.md"));
        for bad in [
            "",
            "/etc",
            "a//b",
            "a/../b",
            ".github/workflows/x.yml",
            "a\\b",
            ".git/config",
        ] {
            assert!(!safe_path(bad), "{bad}");
        }
        assert_eq!(encode_repo_path("docs/a b/ä.md"), "docs/a%20b/%C3%A4.md");

        let allowed: BTreeSet<String> = ["a.md".to_string(), "b.md".to_string()].into();
        let plan = json!({"edits": [
            {"path": "a.md", "find": "old", "replace": "new"},
            {"path": "b.md", "find": "same", "replace": "same"}
        ]});
        let edits = parse_edits(&plan, &allowed).unwrap();
        assert_eq!(edits.len(), 1);
        assert!(parse_edits(
            &json!({"edits": [{"path": "c.md", "find": "x", "replace": "y"}]}),
            &allowed
        )
        .is_err());
        assert!(parse_edits(
            &json!({"edits": [{"path": "a.md", "find": "", "replace": "y"}]}),
            &allowed
        )
        .is_err());
        assert!(parse_edits(&json!({}), &allowed).is_err());
        assert_eq!(
            apply_edits("one old two".into(), &edits).unwrap(),
            "one new two"
        );
        assert!(apply_edits("nothing".into(), &edits)
            .unwrap_err()
            .to_string()
            .contains("nicht vor"));
        assert!(apply_edits("old old".into(), &edits)
            .unwrap_err()
            .to_string()
            .contains("nicht eindeutig"));
        let body = pr_body(&issue, "  Fixes the docs. ");
        assert!(body.starts_with("Fixes the docs.\n\nFixes #42\n\n/claim #42"));
    }

    #[test]
    fn strategy_prefers_proven_projects() {
        let results = json!([
            {"status": "eingereicht", "url": "https://github.com/Good/x/issues/1", "pay": "bezahlt", "kind": "docs"},
            {"status": "eingereicht", "url": "https://github.com/bad/y/issues/1", "pay": "abgelehnt", "kind": "bug"},
            {"status": "eingereicht", "url": "https://github.com/bad/y/issues/2", "pay": "abgelehnt", "kind": "bug"},
            {"status": "übersprungen", "url": "https://github.com/bad/y/issues/3"}
        ]);
        let strategy = learn_strategy(&results);
        assert_eq!(strategy.repos["good/x"].score(), 5);
        assert_eq!(strategy.repos["bad/y"].rejected, 2);
        let ranked = rank_offers(
            vec![
                offer("https://github.com/new/z/issues/1"),
                offer("https://github.com/bad/y/issues/9"),
                offer("https://github.com/good/x/issues/9"),
            ],
            &strategy,
        );
        let urls: Vec<&str> = ranked.iter().map(|o| o.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://github.com/good/x/issues/9",
                "https://github.com/new/z/issues/1"
            ]
        );
        assert_eq!(
            strategy_hint(&strategy),
            "\nExperience from earlier submissions: accepted kinds: docs (1 von 1 angenommen). rejected kinds: bug (2 abgelehnt). Be extra strict with these.\n"
        );
        assert_eq!(strategy_hint(&Strategy::default()), "");
    }

    #[test]
    fn money_parsing_ledger_and_stages() {
        let money =
            |text: &str| parse_money(text).map_or("-".to_string(), |(c, cur)| format!("{c} {cur}"));
        assert_eq!(money("$42.50"), "4250 USD");
        assert_eq!(money("500 USDC"), "50000 USD");
        assert_eq!(money("€30"), "3000 EUR");
        assert_eq!(money("1.5k USD"), "150000 USD");
        assert_eq!(money("$1,200"), "120000 USD");
        assert_eq!(money("USD 75"), "7500 USD");
        assert_eq!(money("viel Geld"), "-");
        assert_eq!(money("500 SOL"), "-");

        let entries = json!([
            {"kind": "einnahme", "cents": 10000, "currency": "USD"},
            {"kind": "einnahme", "cents": 500, "currency": "EUR"},
            {"kind": "kosten", "cents": 1200},
            {"kind": "kosten", "cents": -5}
        ]);
        let summary = ledger_summary(&entries, 50);
        assert_eq!(summary["pool_usd"], 3800);
        assert_eq!(summary["costs_usd"], 1200);
        assert_eq!(summary["income"]["EUR"], 500);
        assert!(should_self_fund(&summary, true, 0, 20 * 3600));
        assert!(!should_self_fund(&summary, false, 0, 20 * 3600));
        assert!(!should_self_fund(&summary, true, 10, 20 * 3600));
        assert!(!should_self_fund(
            &ledger_summary(&json!([]), 50),
            true,
            0,
            1 << 40
        ));
        assert_eq!(estimate_cost_cents(4_000_000, 5.0), 500);
        assert_eq!(estimate_cost_cents(1, 5.0), 1);
        assert_eq!(estimate_cost_cents(0, 5.0), 0);

        let paid =
            json!([{"user": {"login": "algora-pbc[bot]"}, "body": "🎉 @Me has been awarded $50!"}]);
        assert_eq!(
            payment_stage(&json!({"merged": true}), &paid, "me"),
            "bezahlt"
        );
        assert_eq!(
            payment_stage(&json!({"merged": true}), &json!([]), "me"),
            "angenommen"
        );
        assert_eq!(
            payment_stage(&json!({"merged_at": "2026-01-01"}), &paid, "other"),
            "angenommen"
        );
        assert_eq!(
            payment_stage(&json!({"state": "closed"}), &json!([]), "me"),
            "abgelehnt"
        );
        assert_eq!(
            payment_stage(&json!({"state": "open"}), &json!([]), "me"),
            "offen"
        );
        let template = json!([{"user": {"login": "algora-pbc[bot]"}, "body":
            "## 💎 $200 reward\n\n### Steps to solve:\n1. Start working: comment `/attempt #12`\n\
             2. Submit work\n3. Receive payment: 100% of the reward is paid out upon merge 🎉\n\n\
             Thank you for contributing! See payouts at algora.io\n\n| Attempt | Started (UTC) | Solution |\n\
             | 🟢 @me | Nov 1 | #13 |"}]);
        assert_eq!(
            payment_stage(&json!({"merged": true}), &template, "me"),
            "angenommen"
        );
        let real = json!([{"user": {"login": "algora-pbc[bot]"}, "body": "🎉 @me has been awarded $200! 🎉"}]);
        assert_eq!(
            payment_stage(&json!({"merged": true}), &real, "me"),
            "bezahlt"
        );
        let other = json!([{"user": {"login": "algora-pbc[bot]"}, "body": "🎉 @meier has been awarded $200!"}]);
        assert_eq!(
            payment_stage(&json!({"merged": true}), &other, "me"),
            "angenommen"
        );
        assert!(is_not_found(&anyhow!(
            "GitHub antwortet mit HTTP 404 (Not Found)."
        )));
        assert!(!is_not_found(&anyhow!("GitHub antwortet mit HTTP 500.")));
        assert!(someone_working(&json!([{"body": "/attempt #12"}])));
        assert!(someone_working(&json!([{"body": "I'm working on this"}])));
        assert!(!someone_working(&json!([{"body": "Is anyone on this?"}])));
    }

    #[test]
    fn summaries_match_the_cpp_texts() {
        assert!(money_summary(&json!({"results": []})).starts_with("Noch ist kein Geld unterwegs"));
        let status = json!({"results": [
            {"status": "eingereicht", "title": "Typo", "reward": "$50", "pay": "bezahlt"},
            {"status": "eingereicht", "title": "Doku", "reward": "", "pay": "offen"},
            {"status": "übersprungen", "title": "Groß"}
        ]});
        let text = money_summary(&status);
        assert!(text.starts_with("Eingereicht: 2. Bezahlt: 1, angenommen: 0, wartet: 1"));
        assert!(text.contains("Typo ($50): bezahlt") && text.contains("\n- Doku: wartet"));
        assert!(text.contains("algora.io unter Transaktionen"));
        let pilot = json!({"state": "finished", "step": "Fertig: Zeit abgelaufen.", "submitted": 1, "limit": 3,
                           "results": [{"status": "eingereicht", "title": "Typo", "reward": "$50", "pr": "https://github.com/a/b/pull/1"}]});
        assert_eq!(
            autopilot_summary(&pilot),
            "Der Autopilot ist fertig. Aktuell: Fertig: Zeit abgelaufen. Eingereicht: 1 von höchstens 3.\n- Typo ($50): https://github.com/a/b/pull/1"
        );
        assert!(autopilot_summary(&json!({})).starts_with("Der Autopilot lief noch nicht."));
    }

    #[test]
    fn state_survives_restart_and_config_is_checked() {
        let dir = std::env::temp_dir().join(format!("james-autopilot-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("autopilot.json");
        let hooks = || Hooks {
            notify: Arc::new(|_: &str, _: &str| {}),
            changed: Arc::new(|_| {}),
        };
        let pilot = Autopilot::new(Some(path.clone()), reqwest::Client::new(), hooks());
        assert!(pilot.configure(true, 101, 5.0).is_err());
        assert!(pilot.configure(true, 50, 201.0).is_err());
        pilot.configure(true, 40, 3.0).unwrap();
        pilot.record(
            0,
            RunResult {
                title: "T".into(),
                url: "https://github.com/a/b/issues/1".into(),
                status: "eingereicht".into(),
                ..Default::default()
            },
        );
        let again = Autopilot::new(Some(path.clone()), reqwest::Client::new(), hooks());
        let status = again.status();
        assert_eq!(status["state"], "idle");
        assert_eq!(status["ledger"]["percent"], 40);
        assert_eq!(status["ledger"]["self_funded"], true);
        assert_eq!(status["results"][0]["title"], "T");
        assert!(again
            .inner
            .lock()
            .unwrap()
            .done_urls
            .contains("https://github.com/a/b/issues/1"));
        assert!(!again.wants_funded_run(1 << 40));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
