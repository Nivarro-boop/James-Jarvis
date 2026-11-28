//! Basis-Tools ohne Netz: Uhr, Notizen, Rechnen.

use super::{Outcome, Risk, Tool, ToolCtx};
use crate::db::Table;
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct Clock;

#[async_trait]
impl Tool for Clock {
    fn name(&self) -> &'static str {
        "clock"
    }
    fn description(&self) -> &'static str {
        "Gibt das aktuelle Datum und die Uhrzeit zurück."
    }
    fn label(&self, _args: &Value) -> String {
        "Uhrzeit".into()
    }
    async fn run(&self, _args: Value, _ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let now = chrono::Local::now();
        let date = format!(
            "{}, {}",
            super::everyday::weekday_name(now.date_naive()),
            now.format("%d.%m.%Y")
        );
        let time = now.format("%H:%M").to_string();
        Ok(Outcome::text(format!("{date}, {time} Uhr")).with_panel(
            "clock",
            "Uhr",
            json!({ "date": date, "time": time, "iso": now.to_rfc3339() }),
        ))
    }
}

/// Wie der frühere C++-Rechner: Namen ohne Groß-/Kleinschreibung, log = Zehnerlogarithmus, ln = natürlich.
fn eval_expr(expr: &str) -> Result<f64, meval::Error> {
    let mut context = meval::Context::new();
    context.func("log", f64::log10);
    meval::eval_str_with_context(expr.to_lowercase(), &context)
}

pub struct AddNote;

#[async_trait]
impl Tool for AddNote {
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn name(&self) -> &'static str {
        "add_note"
    }
    fn description(&self) -> &'static str {
        "Speichert eine Notiz."
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "text": { "type": "string", "description": "Inhalt der Notiz" } },
            "required": ["text"]
        })
    }
    fn label(&self, args: &Value) -> String {
        format!("Notiz: {}", args["text"].as_str().unwrap_or(""))
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let text = args["text"].as_str().unwrap_or("").trim();
        if text.is_empty() || text.len() > 4000 {
            anyhow::bail!("Notiz ist leer oder zu lang.");
        }
        ctx.db.add_text(Table::Notes, text)?;
        let notes = ctx.db.list_notes()?;
        Ok(
            Outcome::text(format!("Notiz gespeichert: {text}")).with_panel(
                "notes",
                "Notizen",
                json!({ "notes": notes }),
            ),
        )
    }
}

pub struct ListNotes;

#[async_trait]
impl Tool for ListNotes {
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn name(&self) -> &'static str {
        "list_notes"
    }
    fn description(&self) -> &'static str {
        "Zeigt alle gespeicherten Notizen."
    }
    fn label(&self, _args: &Value) -> String {
        "Notizen anzeigen".into()
    }
    async fn run(&self, _args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let notes = ctx.db.list_notes()?;
        let summary = if notes.is_empty() {
            "Keine Notizen vorhanden.".to_string()
        } else {
            format!("Notizen: {}", serde_json::to_string(&notes)?)
        };
        Ok(Outcome::text(summary).with_panel("notes", "Notizen", json!({ "notes": notes })))
    }
}

pub struct Calc;

#[async_trait]
impl Tool for Calc {
    fn name(&self) -> &'static str {
        "calc"
    }
    fn description(&self) -> &'static str {
        "Berechnet einen mathematischen Ausdruck, z. B. (3+4)*2."
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "expr": { "type": "string", "description": "Ausdruck" } },
            "required": ["expr"]
        })
    }
    fn label(&self, args: &Value) -> String {
        format!("Rechnen: {}", args["expr"].as_str().unwrap_or(""))
    }
    async fn run(&self, args: Value, _ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let expr = args["expr"].as_str().unwrap_or("").trim();
        if expr.is_empty() || expr.len() > 500 {
            anyhow::bail!("Ausdruck fehlt oder ist zu lang.");
        }
        let value = eval_expr(expr).map_err(|e| anyhow::anyhow!("Ungültiger Ausdruck: {e}"))?;
        if !value.is_finite() {
            anyhow::bail!("Das Ergebnis ist nicht definiert, z. B. bei einer Division durch null.");
        }
        // Ganze Zahlen ohne Nachkommastellen zeigen; sehr große Werte passen nicht in i64.
        let shown = if value.fract() == 0.0 && value.abs() < 1e15 {
            format!("{}", value as i64)
        } else {
            format!("{value}")
        };
        Ok(Outcome::text(format!("{expr} = {shown}")).with_panel(
            "calc",
            "Rechnen",
            json!({ "expr": expr, "result": shown }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use std::sync::Arc;

    fn ctx() -> ToolCtx {
        ToolCtx {
            db: Arc::new(Db::memory().unwrap()),
            http: reqwest::Client::new(),
            city: "Wien".into(),
            permissions: crate::security::ToolPermissions::default(),
            provider_name: "mock".into(),
            secrets: Arc::new(crate::secrets::Secrets::memory()),
            services: None,
        }
    }

    fn block<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn clock_returns_time_panel() {
        let out = block(Clock.run(json!({}), &ctx())).unwrap();
        assert!(out.panel.is_some());
        assert_eq!(out.panel.unwrap().0, "clock");
    }

    #[test]
    fn notes_add_then_list() {
        let c = ctx();
        block(AddNote.run(json!({ "text": "Milch" }), &c)).unwrap();
        let out = block(ListNotes.run(json!({}), &c)).unwrap();
        let data = out.panel.unwrap().2;
        assert_eq!(data["notes"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn calc_evaluates() {
        let out = block(Calc.run(json!({ "expr": "(3+4)*2" }), &ctx())).unwrap();
        assert_eq!(out.summary, "(3+4)*2 = 14");
    }

    #[test]
    fn calc_knows_log_and_ignores_case() {
        let out = block(Calc.run(json!({ "expr": "log(1000)" }), &ctx())).unwrap();
        assert_eq!(out.summary, "log(1000) = 3");
        let out = block(Calc.run(json!({ "expr": "SQRT(16)+LN(E)" }), &ctx())).unwrap();
        assert_eq!(out.summary, "SQRT(16)+LN(E) = 5");
    }

    #[test]
    fn clock_uses_german_weekday() {
        let out = block(Clock.run(json!({}), &ctx())).unwrap();
        let days = [
            "Montag",
            "Dienstag",
            "Mittwoch",
            "Donnerstag",
            "Freitag",
            "Samstag",
            "Sonntag",
        ];
        assert!(
            days.iter().any(|d| out.summary.starts_with(d)),
            "{}",
            out.summary
        );
    }

    #[test]
    fn calc_rejects_garbage() {
        assert!(block(Calc.run(json!({ "expr": "abc(" }), &ctx())).is_err());
        assert!(block(Calc.run(json!({ "expr": " " }), &ctx())).is_err());
    }

    #[test]
    fn calc_reports_undefined_and_keeps_large_results_exact() {
        assert!(block(Calc.run(json!({ "expr": "1/0" }), &ctx())).is_err());
        let out = block(Calc.run(json!({ "expr": "10^20" }), &ctx())).unwrap();
        assert_eq!(out.summary, "10^20 = 100000000000000000000");
    }
}
