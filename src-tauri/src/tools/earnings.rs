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

fn offers(response: &Value) -> anyhow::Result<Vec<PaidIssue>> {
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
            });
        }
    }
    Ok(hits)
}

async fn search(http: &reqwest::Client) -> anyhow::Result<Vec<PaidIssue>> {
    let response = http
        .get("https://api.github.com/search/issues")
        .header("User-Agent", "James-Desktop")
        .query(&[
            ("q", "is:issue is:open no:assignee label:bounty"),
            ("sort", "updated"),
            ("per_page", "50"),
        ])
        .send()
        .await?
        .error_for_status()?
        .bounded_json()
        .await?;
    offers(&response)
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
                        result = tokio::time::timeout(timeout, search(&http)) => result,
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
}
