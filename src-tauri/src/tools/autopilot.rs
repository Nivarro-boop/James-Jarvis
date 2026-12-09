//! Werkzeuge für den Autopiloten: starten, Stand zeigen oder stoppen, Geld-Stand prüfen.
//! Der Autopilot selbst gehört dem Hauptprogramm; die Werkzeuge erreichen ihn über `ToolCtx::services`.

use super::{Outcome, Risk, Tool, ToolCtx};
use crate::autopilot::{autopilot_summary, money_summary};
use async_trait::async_trait;
use serde_json::{json, Value};

fn services(ctx: &ToolCtx, what: &str) -> anyhow::Result<std::sync::Arc<dyn super::Services>> {
    ctx.services
        .clone()
        .ok_or_else(|| anyhow::anyhow!("{what} ist hier nicht verfügbar."))
}

/// Das Fenster „Bezahlte Aufträge“ mit dem Stand der Auftragssuche.
fn with_research_panel(text: String, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
    let now = chrono::Utc::now().timestamp();
    let report = ctx
        .db
        .research_command("status", None, now, ctx.permissions.web)?;
    Ok(Outcome::text(text).with_panel("earning_research", "Bezahlte Aufträge", json!(report)))
}

pub struct StartAutopilot;

#[async_trait]
impl Tool for StartAutopilot {
    fn name(&self) -> &'static str {
        "start_autopilot"
    }
    fn description(&self) -> &'static str {
        "Startet den Autopilot: James sucht für die genannte Dauer allein bezahlte GitHub-Aufträge, löst kleine davon und \
         reicht höchstens 3 als Pull Request unter dem GitHub-Konto des Nutzers ein. Nur auf ausdrücklichen Wunsch, etwa \
         „mach allein Geld, während ich joggen gehe“."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{
            "duration_seconds":{"type":"integer","description":"Laufzeit in Sekunden, 60 bis 28800."}
        },"required":["duration_seconds"]})
    }
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn label(&self, args: &Value) -> String {
        let seconds = args["duration_seconds"].as_i64().unwrap_or(0);
        format!(
            "Autopilot für {} Minuten starten: James reicht bis zu 3 Pull Requests unter deinem GitHub-Namen ein",
            (seconds + 59) / 60
        )
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let services = services(ctx, "Der Autopilot")?;
        let seconds = args["duration_seconds"]
            .as_i64()
            .ok_or_else(|| anyhow::anyhow!("Bitte eine Dauer angeben."))?;
        let status = services.autopilot("start", Some(seconds)).await?;
        with_research_panel(autopilot_summary(&status), ctx)
    }
}

pub struct MoneyStatus;

#[async_trait]
impl Tool for MoneyStatus {
    fn name(&self) -> &'static str {
        "money_status"
    }
    fn description(&self) -> &'static str {
        "Beantwortet „Wo ist mein Geld?“ und „Wie komme ich zu meinem Geld?“: prüft bei GitHub, ob eingereichte Aufträge \
         angenommen und von Algora bezahlt wurden, und nennt den nächsten Schritt bis zum Bankkonto."
    }
    fn label(&self, _args: &Value) -> String {
        "Geld-Stand prüfen".into()
    }
    async fn run(&self, _args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let services = services(ctx, "Der Geld-Stand")?;
        let (status, note) = match services.autopilot("check", None).await {
            Ok(status) => (status, String::new()),
            Err(error) => (
                services.autopilot("status", None).await?,
                format!("\n(GitHub nicht abgefragt: {error})"),
            ),
        };
        with_research_panel(money_summary(&status) + &note, ctx)
    }
}

pub struct AutopilotStatus;

#[async_trait]
impl Tool for AutopilotStatus {
    fn name(&self) -> &'static str {
        "autopilot_status"
    }
    fn description(&self) -> &'static str {
        "Zeigt den Stand des Autopiloten mit den eingereichten Pull Requests oder stoppt ihn."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{
            "action":{"type":"string","enum":["status","stop"]}
        },"required":["action"]})
    }
    fn label(&self, args: &Value) -> String {
        if args["action"] == "stop" {
            "Autopilot stoppen"
        } else {
            "Autopilot anzeigen"
        }
        .into()
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let services = services(ctx, "Der Autopilot")?;
        let action = if args["action"] == "stop" {
            "stop"
        } else {
            "status"
        };
        let status = services.autopilot(action, None).await?;
        with_research_panel(autopilot_summary(&status), ctx)
    }
}

pub struct MoneyEngineTool;

#[async_trait]
impl Tool for MoneyEngineTool {
    fn name(&self) -> &'static str {
        "money_engine"
    }
    fn description(&self) -> &'static str {
        "Öffnet die Jarvis Money Engine (kleines Online-Geschäft mit digitalen Produkten) oder startet einen Arbeitszyklus: \
         Nischen suchen, Markt prüfen, Produkt erstellen und prüfen, Verkaufstext schreiben. Veröffentlichen und Zahlungen gibt \
         immer der Nutzer frei."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{
            "action":{"type":"string","enum":["status","run"]}
        },"required":["action"]})
    }
    fn label(&self, args: &Value) -> String {
        if args["action"] == "run" {
            "Money Engine starten"
        } else {
            "Money Engine anzeigen"
        }
        .into()
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let services = services(ctx, "Die Money Engine")?;
        let run = args["action"] == "run";
        let status = services
            .money_engine(if run { "run" } else { "status" })
            .await?;
        let p = &status["pipeline"];
        let n = |key: &str| p[key].as_i64().unwrap_or(0);
        let text = format!(
            "Money Engine: {} Ideen, {} Produkte, {} offene Freigaben, {} veröffentlicht.{}",
            n("ideas"),
            n("products"),
            n("approvals_open"),
            n("published"),
            if run {
                " Ein Zyklus läuft jetzt im Hintergrund."
            } else {
                ""
            }
        );
        Ok(Outcome::text(text).with_panel("money_engine", "Money Engine", status))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_engine_labels_match_the_cpp_core() {
        assert_eq!(
            MoneyEngineTool.label(&json!({"action": "run"})),
            "Money Engine starten"
        );
        assert_eq!(
            MoneyEngineTool.label(&json!({"action": "status"})),
            "Money Engine anzeigen"
        );
        assert_eq!(MoneyEngineTool.risk(), Risk::Safe);
    }

    #[test]
    fn labels_match_the_cpp_core() {
        assert_eq!(
            StartAutopilot.label(&json!({"duration_seconds": 3600})),
            "Autopilot für 60 Minuten starten: James reicht bis zu 3 Pull Requests unter deinem GitHub-Namen ein"
        );
        assert_eq!(StartAutopilot.risk(), Risk::Confirm);
        assert_eq!(
            AutopilotStatus.label(&json!({"action": "stop"})),
            "Autopilot stoppen"
        );
        assert_eq!(MoneyStatus.risk(), Risk::Safe);
    }
}
