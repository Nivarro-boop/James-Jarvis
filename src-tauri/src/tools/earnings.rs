use super::{Outcome, Tool, ToolCtx};
use crate::{
    config::Settings,
    db::{
        research::{PaidIssue, ResearchStatus},
        Db,
    },
    network::ResponseExt,
};
use async_trait::async_trait;
use regex::Regex;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

pub struct Research;

#[async_trait]
impl Tool for Research {
    fn name(&self) -> &'static str {
        "earning_research"
    }
    fn description(&self) -> &'static str {
        "Startet, zeigt oder stoppt die Suche nach öffentlichen GitHub-Aufträgen mit ausgeschriebener Prämie. Bei start ist die vom Nutzer gewünschte Laufzeit in Sekunden erforderlich. Sucht sofort und danach alle 15 Minuten, solange James geöffnet ist."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{
            "action":{"type":"string","enum":["start","status","stop"]},
            "duration_seconds":{"type":"integer","description":"Positive Laufzeit in Sekunden, nur bei start."}
        },"required":["action"]})
    }
    fn label(&self, args: &Value) -> String {
        match args["action"].as_str() {
            Some("start") => "Auftragssuche starten",
            Some("stop") => "Auftragssuche stoppen",
            _ => "Auftragssuche anzeigen",
        }
        .into()
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let action = args["action"].as_str().unwrap_or("");
        let now = chrono::Utc::now().timestamp();
        let report = ctx.db.research_command(
            action,
            args["duration_seconds"].as_i64(),
            now,
            ctx.permissions.web,
        )?;
        let mut text = summary(&report);
        // A running search keeps its deadline; say so instead of implying the new duration.
        if action == "start" && report.started != Some(now) {
            text = format!(
                "Es läuft bereits eine Suche. Die neue Dauer wurde nicht übernommen; zum Ändern zuerst stoppen.\n{text}"
            );
        }
        Ok(Outcome::text(text).with_panel("earning_research", "Bezahlte Aufträge", json!(report)))
    }
}

fn summary(report: &ResearchStatus) -> String {
    let state = match report.state {
        "running" => "läuft bei geöffnetem James",
        "paused" => "pausiert, weil die Websuche ausgeschaltet ist",
        "stopped" => "ist gestoppt",
        "finished" => "ist beendet",
        _ => return "Bisher kein Rechercheauftrag.".into(),
    };
    let mut lines = vec![format!("Die Auftragssuche {state}.")];
    if let Some(end) = report
        .deadline
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
    {
        lines.push(format!(
            "Geplantes Ende am {}.",
            end.with_timezone(&chrono::Local)
                .format("%d.%m.%Y um %H:%M:%S")
        ));
    }
    if !report.issue.is_empty() {
        lines.push(report.issue.clone());
    }
    if !report.legacy_report.is_empty() {
        lines.push(report.legacy_report.clone());
    }
    for hit in &report.hits {
        lines.push(format!("{} · {}\n{}", hit.reward, hit.title, hit.url));
    }
    if report.hits.is_empty() && report.legacy_report.is_empty() && report.issue.is_empty() {
        lines.push(
            if report.checked.is_none() {
                "Bisher keine abgeschlossene Abfrage."
            } else {
                "Keine passenden Treffer in der letzten Abfrage."
            }
            .into(),
        );
    }
    lines.join("\n")
}

static REWARD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)(?:[$€£]\s*[0-9]+(?:[.,][0-9]+)*k?\b(?:\s+USDC\b)?
            |\b(?:USD|EUR|GBP|CHF)\s*[0-9]+(?:[.,][0-9]+)*\b
            |\b[0-9]+(?:[.,][0-9]+)*\s*(?:USD\b|EUR\b|GBP\b|CHF\b|€|£))",
    )
    .unwrap()
});

static ISSUE_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https://github\.com/[A-Za-z0-9_-]+/[A-Za-z0-9_.-]+/issues/[1-9][0-9]*$").unwrap()
});

pub fn offers(response: &Value) -> anyhow::Result<Vec<PaidIssue>> {
    let items = response["items"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("GitHub lieferte keine Trefferliste."))?;
    let mut seen = HashSet::new();
    let mut hits = Vec::new();
    for item in items {
        let Some(url) = item["html_url"].as_str().filter(|u| ISSUE_URL.is_match(u)) else {
            continue;
        };
        let Some(title) = item["title"].as_str().filter(|t| !t.trim().is_empty()) else {
            continue;
        };
        let labels = item["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l["name"].as_str());
        if labels.clone().any(|l| {
            [
                "delivered",
                "reward claimed",
                "bounty claimed",
                "bounty paid",
                "bounty cancelled",
                "bounty withdrawn",
            ]
            .iter()
            .any(|v| l.eq_ignore_ascii_case(v))
        }) {
            continue;
        }
        // A marked reward is more specific than a price mentioned in the issue title.
        let reward_labels = labels.clone().filter(|label| {
            let label = label.to_ascii_lowercase();
            label.contains("bounty") || label.contains("reward")
        });
        let Some(reward) = reward_labels
            .chain(std::iter::once(title))
            .chain(labels)
            .find_map(|s| REWARD.find(s))
        else {
            continue;
        };
        if seen.insert(url) {
            hits.push(PaidIssue {
                title: title.chars().take(200).collect(),
                url: url.into(),
                reward: reward.as_str().into(),
                source: "GitHub".into(),
                note: String::new(),
            });
        }
    }
    Ok(hits)
}

/// Offene Prämien aus der öffentlichen Liste von Opire (nur GitHub-Issues, niemand beansprucht oder versucht sie).
pub fn opire_offers(response: &Value) -> Vec<PaidIssue> {
    let mut out = Vec::new();
    for item in response.as_array().into_iter().flatten() {
        if item["platform"] != "GitHub" {
            continue;
        }
        let Some(url) = item["url"].as_str().filter(|u| ISSUE_URL.is_match(u)) else {
            continue;
        };
        let title = item["title"].as_str().unwrap_or("").trim();
        if title.is_empty() {
            continue;
        }
        let busy = |key: &str| item[key].as_array().is_some_and(|list| !list.is_empty());
        if busy("claimerUsers") || busy("tryingUsers") {
            continue;
        }
        let price = &item["pendingPrice"];
        let Some(cents) = price["value"]
            .as_i64()
            .filter(|c| *c > 0 && price["unit"] == "USD_CENT")
        else {
            continue;
        };
        let reward = if cents % 100 != 0 {
            format!("${}.{:02}", cents / 100, cents % 100)
        } else {
            format!("${}", cents / 100)
        };
        out.push(PaidIssue {
            title: title.chars().take(200).collect(),
            url: url.into(),
            reward,
            source: "Opire".into(),
            note: String::new(),
        });
    }
    out
}

/// Offene Superteam-Earn-Prämien (Schreiben, Video, Entwicklung; Auszahlung in Krypto an Gewinner) vor `now_iso` (UTC).
pub fn superteam_offers(response: &Value, now_iso: &str) -> Vec<PaidIssue> {
    static SLUG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9-]{1,120}$").unwrap());
    let mut out = Vec::new();
    for item in response.as_array().into_iter().flatten() {
        if item["type"] != "bounty"
            || item["status"] != "OPEN"
            || item["isWinnersAnnounced"] == true
        {
            continue;
        }
        let deadline = item["deadline"].as_str().unwrap_or("");
        // Fremde Daten: erst ein ASCII-Datum „JJJJ-MM-TT“ verlangen, dann sicher schneiden.
        let Some(date) = deadline.get(..10) else {
            continue;
        };
        let bytes = date.as_bytes();
        if !bytes.iter().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                *b == b'-'
            } else {
                b.is_ascii_digit()
            }
        }) || deadline <= now_iso
        {
            continue;
        }
        let slug = item["slug"].as_str().unwrap_or("");
        let title = item["title"].as_str().unwrap_or("").trim();
        let (Some(amount), Some(token)) = (item["rewardAmount"].as_f64(), item["token"].as_str())
        else {
            continue;
        };
        if !SLUG.is_match(slug)
            || title.is_empty()
            || amount <= 0.0
            || token.is_empty()
            || token.len() > 12
        {
            continue;
        }
        let submissions = item["_count"]["Submission"].as_i64().unwrap_or(0);
        out.push(PaidIssue {
            title: title.chars().take(200).collect(),
            url: format!("https://superteam.fun/earn/listing/{slug}"),
            reward: format!("{} {token}", amount.round() as i64),
            source: "Superteam Earn".into(),
            note: format!(
                "Wettbewerb, nur Gewinner werden bezahlt · {submissions} Einreichungen · bis {}.{}.",
                &date[8..10],
                &date[5..7]
            ),
        });
    }
    out
}

async fn get_list(
    http: &reqwest::Client,
    url: &str,
    query: &[(&str, &str)],
    accept: &str,
    timeout: Duration,
) -> anyhow::Result<Value> {
    http.get(url)
        .header("User-Agent", "James-Desktop")
        .header("Accept", accept)
        .query(query)
        .timeout(timeout)
        .send()
        .await?
        .error_for_status()?
        .bounded_json()
        .await
}

/// Bezahlte GitHub-Aufträge: zwei Suchen (allgemeine Prämien und Algoras „💎 Bounty“) und Opire. Eine
/// fehlgeschlagene Zusatzsuche verwirft die Treffer der anderen nicht.
pub async fn search_paid_issues(
    http: &reqwest::Client,
    timeout: Duration,
) -> anyhow::Result<Vec<PaidIssue>> {
    let mut hits = Vec::new();
    let mut seen = HashSet::new();
    let mut failure = None;
    for query in [
        "is:issue is:open no:assignee label:bounty",
        "is:issue is:open no:assignee label:\"💎 Bounty\"",
    ] {
        let result = get_list(
            http,
            "https://api.github.com/search/issues",
            &[("q", query), ("sort", "updated"), ("per_page", "50")],
            "application/vnd.github+json",
            timeout,
        )
        .await
        .and_then(|response| offers(&response));
        match result {
            Ok(list) => hits.extend(list.into_iter().filter(|hit| seen.insert(hit.url.clone()))),
            Err(error) => failure = Some(error),
        }
    }
    if let Ok(response) = get_list(
        http,
        "https://api.opire.dev/rewards",
        &[],
        "application/json",
        timeout,
    )
    .await
    {
        hits.extend(
            opire_offers(&response)
                .into_iter()
                .filter(|hit| seen.insert(hit.url.clone())),
        );
    }
    match failure {
        Some(error) if hits.is_empty() => Err(error),
        _ => Ok(hits),
    }
}

/// Weitere Quellen außer GitHub: Superteam Earn. Ist sie nicht erreichbar, bleibt die Liste leer.
pub async fn search_other_offers(http: &reqwest::Client, timeout: Duration) -> Vec<PaidIssue> {
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    match get_list(
        http,
        "https://superteam.fun/api/listings",
        &[("type", "bounty"), ("take", "40")],
        "application/json",
        timeout,
    )
    .await
    {
        Ok(response) => superteam_offers(&response, &now),
        Err(_) => Vec::new(),
    }
}

pub fn start_worker(db: Arc<Db>, settings: Arc<Mutex<Settings>>, http: reqwest::Client) {
    tauri::async_runtime::spawn(async move {
        loop {
            let allowed = {
                let s = settings.lock().unwrap();
                s.tool_permissions.business && s.tool_permissions.web
            };
            let now = chrono::Utc::now().timestamp();
            if allowed {
                if let Ok(Some((generation, deadline))) = db.due_research(now) {
                    let timeout = Duration::from_secs((deadline - now).min(30) as u64);
                    let result = tokio::select! {
                        biased;
                        _ = db.research_changed.notified() => continue,
                        result = tokio::time::timeout(timeout, async {
                            let mut hits = search_paid_issues(&http, timeout).await?;
                            // Außer GitHub: Aufgaben zum Selbermachen, etwa Texte und Videos auf Superteam Earn.
                            hits.extend(search_other_offers(&http, timeout).await);
                            anyhow::Ok(hits)
                        }) => result,
                    };
                    let (hits, issue) = match result {
                        Ok(Ok(hits)) => (Some(hits), ""),
                        _ => (None, "GitHub-Abfrage fehlgeschlagen. Vorhandene Treffer stammen aus der letzten erfolgreichen Suche."),
                    };
                    if let Err(e) = db.finish_research(
                        generation,
                        chrono::Utc::now().timestamp(),
                        hits.as_deref(),
                        issue,
                    ) {
                        eprintln!("Rechercheergebnis konnte nicht gespeichert werden: {e}");
                    }
                }
            }
            tokio::select! {
                _ = db.research_changed.notified() => {},
                _ = tokio::time::sleep(Duration::from_secs(10)) => {},
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_expiry_stop_and_stale_results() {
        let db = Db::memory().unwrap();
        for bad in [None, Some(-1), Some(0), Some(i64::MAX)] {
            assert!(db.research_command("start", bad, 10000, true).is_err());
        }
        assert!(db
            .research_command("start", Some(60), 10000, false)
            .is_err());
        let start = |seconds, now| {
            db.research_command("start", Some(seconds), now, true)
                .unwrap()
        };
        assert_eq!(start(45, 10000).deadline, Some(10045));
        assert_eq!(start(1800, 10001).deadline, Some(10045));
        let (old, _) = db.due_research(10000).unwrap().unwrap();
        db.research_command("stop", None, 10000, false).unwrap();
        let restarted = start(7200, 10000);
        let (new, end) = db.due_research(10000).unwrap().unwrap();
        assert_eq!(restarted.generation, Some(new));
        assert_ne!(old, new);
        db.finish_research(old, 10001, None, "veraltet").unwrap();
        assert_eq!(db.due_research(10001).unwrap(), Some((new, end)));
        let hits = vec![PaidIssue {
            title: "Test".into(),
            url: "https://github.com/a/b/issues/1".into(),
            reward: "€200".into(),
            source: "GitHub".into(),
            note: String::new(),
        }];
        db.finish_research(new, 10001, Some(&hits), "").unwrap();
        assert_eq!(db.due_research(10900).unwrap(), None);
        assert!(db.due_research(10901).unwrap().is_some());
        db.finish_research(new, 10901, None, "Netzwerkfehler")
            .unwrap();
        let paused = db.research_command("status", None, 10902, false).unwrap();
        assert_eq!(paused.state, "paused");
        assert_eq!(paused.hits[0].reward, "€200");
        assert_eq!(db.due_research(end).unwrap(), None);
        assert_eq!(
            db.research_command("status", None, end, true)
                .unwrap()
                .state,
            "finished"
        );
    }

    #[test]
    fn only_public_issues_with_an_amount_and_currency() {
        let value = json!({"items":[
            {"title":"Version 3: documentation","labels":[{"name":"reward: 250 EUR"}],"html_url":"https://github.com/a/b/issues/1"},
            {"title":"Version 3 costs $ someday","html_url":"https://github.com/a/b/issues/2"},
            {"title":"$400","html_url":"https://example.com/job"},
            {"title":"$100","html_url":"https://github.com/a/b/issues/1"}
        ]});
        let hits = offers(&value).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].reward, "250 EUR");
    }

    #[test]
    fn prefers_reward_labels_and_skips_withdrawn_offers() {
        let data = json!({"items":[
            {"title":"Explain a $500 billing example","labels":[{"name":"bounty: €125"}],"html_url":"https://github.com/a/b/issues/1"},
            {"title":"$50","labels":[{"name":"Bounty Withdrawn"}],"html_url":"https://github.com/a/b/issues/2"},
            {"title":"$100","html_url":"https://github.com/login"}
        ]});
        let hits = offers(&data).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].reward, "€125");
    }

    #[test]
    fn opire_and_superteam_sources() {
        let opire = json!([
            {"platform":"GitHub","url":"https://github.com/a/b/issues/3","title":"Fix crash","claimerUsers":[],"tryingUsers":[],"pendingPrice":{"value":4250,"unit":"USD_CENT"}},
            {"platform":"GitHub","url":"https://github.com/a/b/issues/4","title":"Taken","claimerUsers":["x"],"tryingUsers":[],"pendingPrice":{"value":1000,"unit":"USD_CENT"}},
            {"platform":"GitLab","url":"https://gitlab.com/a/b/-/issues/1","title":"Other","pendingPrice":{"value":1000,"unit":"USD_CENT"}},
            {"platform":"GitHub","url":"https://github.com/a/b/issues/5","title":"Even","pendingPrice":{"value":10000,"unit":"USD_CENT"}}
        ]);
        let hits = opire_offers(&opire);
        assert_eq!(hits.len(), 2);
        assert_eq!(
            (
                hits[0].reward.as_str(),
                hits[0].source.as_str(),
                hits[1].reward.as_str()
            ),
            ("$42.50", "Opire", "$100")
        );
        assert!(opire_offers(&json!({})).is_empty());

        let superteam = json!([
            {"type":"bounty","status":"OPEN","deadline":"2026-12-13T22:59:59.000Z","slug":"write-an-article","title":"Write an article","rewardAmount":500,"token":"USDC","isWinnersAnnounced":false,"_count":{"Submission":42}},
            {"type":"bounty","status":"OPEN","deadline":"2026-11-01T00:00:00.000Z","slug":"late","title":"Too late","rewardAmount":100,"token":"USDC"},
            {"type":"project","status":"OPEN","deadline":"2026-12-13T00:00:00.000Z","slug":"job","title":"Job","rewardAmount":100,"token":"USDC"},
            {"type":"bounty","status":"OPEN","deadline":"2026-12-ü","slug":"umlaut","title":"Umlaut","rewardAmount":100,"token":"USDC"},
            {"type":"bounty","status":"OPEN","deadline":"9äää","slug":"kurz","title":"Kurz","rewardAmount":100,"token":"USDC"},
            {"type":"bounty","status":"OPEN","deadline":"2026-12-13T00:00:00.000Z","slug":"../evil","title":"Evil","rewardAmount":100,"token":"USDC"}
        ]);
        let hits = superteam_offers(&superteam, "2026-11-23T18:00:00");
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].url,
            "https://superteam.fun/earn/listing/write-an-article"
        );
        assert_eq!(hits[0].reward, "500 USDC");
        assert_eq!(hits[0].source, "Superteam Earn");
        assert_eq!(
            hits[0].note,
            "Wettbewerb, nur Gewinner werden bezahlt · 42 Einreichungen · bis 13.12."
        );
    }
}
