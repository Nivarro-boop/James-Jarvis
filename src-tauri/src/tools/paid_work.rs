use super::{Outcome, Tool, ToolCtx};
use anyhow::{ensure, Result};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_JOBS: usize = 16;

#[derive(Deserialize)]
struct Job {
    title: String,
    seconds: i64,
    payout_cents: i64,
    cost_cents: i64,
}

#[derive(Deserialize)]
pub(crate) struct Request {
    budget_seconds: i64,
    currency: String,
    jobs: Vec<Job>,
}

#[derive(Clone, Copy, Default)]
struct Selection {
    net: i64,
    seconds: i64,
    mask: u32,
}

/// Each independent job can be done once. At most 2^16 combinations, regardless of the budget.
fn choose(jobs: &[Job], index: usize, budget: i64, current: Selection, best: &mut Selection) {
    if current.net > best.net || (current.net == best.net && current.seconds < best.seconds) {
        *best = current;
    }
    for (i, job) in jobs.iter().enumerate().skip(index) {
        let net = job.payout_cents - job.cost_cents;
        if net > 0 && job.seconds <= budget - current.seconds {
            choose(
                jobs,
                i + 1,
                budget,
                Selection {
                    net: current.net + net,
                    seconds: current.seconds + job.seconds,
                    mask: current.mask | (1 << i),
                },
                best,
            );
        }
    }
}

pub(crate) fn calculate(request: Request) -> Result<Value> {
    ensure!(
        request.budget_seconds > 0,
        "Das Zeitbudget muss positiv sein."
    );
    ensure!(
        matches!(request.currency.as_str(), "EUR" | "USD" | "GBP" | "CHF"),
        "Alle Beträge müssen in derselben unterstützten Währung vorliegen."
    );
    ensure!(
        (1..=MAX_JOBS).contains(&request.jobs.len()),
        "Bitte 1 bis 16 unabhängige Aufträge angeben."
    );
    for job in &request.jobs {
        ensure!(
            !job.title.trim().is_empty() && job.title.chars().count() <= 200 && job.seconds > 0,
            "Jeder Auftrag braucht einen Titel und einen positiven Zeitaufwand."
        );
        ensure!(
            [job.payout_cents, job.cost_cents]
                .iter()
                .all(|n| (0..=1_000_000_000_000i64).contains(n)),
            "Vergütung und Kosten müssen gültige, nichtnegative Centbeträge sein."
        );
    }
    let mut best = Selection::default();
    choose(
        &request.jobs,
        0,
        request.budget_seconds,
        Selection::default(),
        &mut best,
    );
    let chosen: Vec<_> = request.jobs.iter().enumerate().filter(|(i, _)| best.mask & (1 << i) != 0)
        .map(|(_, j)| json!({"title":j.title,"seconds":j.seconds,"net_cents":j.payout_cents-j.cost_cents})).collect();
    Ok(
        json!({"currency":request.currency, "net_cents":best.net, "used_seconds":best.seconds,
        "budget_seconds":request.budget_seconds, "remaining_seconds":request.budget_seconds-best.seconds, "chosen":chosen}),
    )
}

pub struct Plan;

/// The assistant can display the handoff. Only the user opens a provider session.
pub struct PayoutOptions;

#[async_trait]
impl Tool for PayoutOptions {
    fn name(&self) -> &'static str {
        "payout_options"
    }
    fn description(&self) -> &'static str {
        "Zeigt die Auszahlungswege für Produktverkäufe über Dodo Payments oder Etsy, Algora-Prämien sowie Zahlungen über PayPal oder Stripe. Ist ein Stripe-Konto verbunden, liefert es zusätzlich Stripe-Guthaben, letzte Zahlungen und Auszahlungen. Nutze es auch für Fragen wie „Wie viel Geld liegt bei Stripe?“."
    }
    fn label(&self, _: &Value) -> String {
        "Auszahlungswege anzeigen".into()
    }
    async fn run(&self, _: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let mut text = String::from("Die Auszahlungswege sind geöffnet. Wähle den Anbieter, bei dem die Zahlung eingegangen ist. Dort siehst du den verfügbaren Betrag und die Auszahlungsdetails.");
        let mut data = json!({});
        if let Some(token) = ctx
            .secrets
            .get("stripe_api_key")
            .filter(|_| ctx.permissions.web)
        {
            let account = crate::stripe::Account {
                http: &ctx.http,
                token: &token,
                api: crate::stripe::API,
            };
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64);
            match account.overview(now).await {
                Ok(overview) => {
                    text = format!("{text} {}", crate::stripe::summary(&overview));
                    data["stripe"] = overview;
                }
                Err(e) => {
                    text = format!("{text} Stripe-Abruf fehlgeschlagen: {e}");
                    data["stripe_error"] = json!(e.to_string());
                }
            }
        }
        Ok(Outcome::text(text).with_panel("payout_options", "Geld auszahlen", data))
    }
}

#[async_trait]
impl Tool for Plan {
    fn name(&self) -> &'static str {
        "plan_paid_work"
    }
    fn label(&self, _: &Value) -> String {
        "Bezahlte Aufträge vergleichen".into()
    }
    fn description(&self) -> &'static str {
        "Wählt aus bis zu 16 unabhängigen, je einmal ausführbaren Aufträgen den höchsten Überschuss vor Steuern innerhalb des Zeitbudgets. Bei Gleichstand gewinnt die kürzere Arbeitszeit. Nutze bekannte Vergütung, direkte Kosten und vom Nutzer genannte oder bestätigte Aufwände, alles in einer Währung. Frage nach fehlenden Werten."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{
            "budget_seconds":{"type":"integer"},
            "currency":{"type":"string","enum":["EUR","USD","CHF","GBP"]},
            "jobs":{"type":"array","maxItems":MAX_JOBS,"items":{"type":"object","properties":{
                "title":{"type":"string"},"seconds":{"type":"integer","description":"Gesamter geschätzter Aufwand inklusive Abwicklung"},
                "payout_cents":{"type":"integer"},"cost_cents":{"type":"integer","description":"Direkte Kosten in Hundertsteln der Währung"}
            },"required":["title","seconds","payout_cents","cost_cents"]}}
        },"required":["budget_seconds","currency","jobs"]})
    }
    async fn run(&self, args: Value, _: &ToolCtx) -> Result<Outcome> {
        let plan = calculate(serde_json::from_value(args)?)?;
        Ok(Outcome::text(format!("Möglicher Überschuss vor Steuern bei Ausführung und Bezahlung der Auswahl. Beträge in Hundertsteln der Währung. {plan}"))
            .with_panel("paid_work_plan", "Dein Auftragsplan", plan))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn job(title: &str, seconds: i64, payout_cents: i64, cost_cents: i64) -> Job {
        Job {
            title: title.into(),
            seconds,
            payout_cents,
            cost_cents,
        }
    }
    #[test]
    fn two_hour_selection_changes_with_remaining_time() {
        for (budget, net, count) in [(7200, 13000, 2), (6600, 10000, 1)] {
            let plan = calculate(Request {
                budget_seconds: budget,
                currency: "EUR".into(),
                jobs: vec![
                    job("Layout", 5400, 10000, 0),
                    job("Text", 3900, 7000, 0),
                    job("Grafik", 3300, 6000, 0),
                ],
            })
            .unwrap();
            assert_eq!(plan["net_cents"], net);
            assert_eq!(plan["chosen"].as_array().unwrap().len(), count);
        }
    }
    #[test]
    fn picks_best_combination_after_costs() {
        let plan = calculate(Request {
            budget_seconds: 60,
            currency: "EUR".into(),
            jobs: vec![
                job("A", 35, 3000, 200),
                job("B", 30, 2400, 100),
                job("C", 30, 2000, 0),
                job("D", 61, 10000, 0),
            ],
        })
        .unwrap();
        assert_eq!(plan["net_cents"], 4300);
        assert_eq!(plan["chosen"][0]["title"], "B");
        assert_eq!(plan["chosen"][1]["title"], "C");
        assert_eq!(plan["remaining_seconds"], 0);
    }
    #[test]
    fn allows_empty_selection_and_prefers_shorter_tie() {
        let plan = |budget| {
            calculate(Request {
                budget_seconds: budget,
                currency: "USD".into(),
                jobs: vec![
                    job("Lang", 60, 100, 0),
                    job("Kurz", 45, 100, 0),
                    job("Verlust", 1, 20, 21),
                ],
            })
            .unwrap()
        };
        assert_eq!(plan(60)["chosen"][0]["title"], "Kurz");
        assert_eq!(plan(40)["chosen"], json!([]));
        assert_eq!(plan(40)["remaining_seconds"], 40);
    }
}
