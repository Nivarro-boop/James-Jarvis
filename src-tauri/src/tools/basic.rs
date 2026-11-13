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
        let date = now.format("%A, %d.%m.%Y").to_string();
        let time = now.format("%H:%M").to_string();
        Ok(Outcome::text(format!("{date}, {time} Uhr")).with_panel(
            "clock",
            "Uhr",
            json!({ "date": date, "time": time, "iso": now.to_rfc3339() }),
        ))
    }
}

pub struct AddNote;

#[async_trait]
impl Tool for AddNote {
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
        if text.is_empty() {
            anyhow::bail!("Leere Notiz");
        }
        ctx.db.add_text(Table::Notes, text)?;
        let notes = ctx.db.list_notes()?;
        Ok(Outcome::text(format!("Notiz gespeichert: {text}")).with_panel(
            "notes",
            "Notizen",
            json!({ "notes": notes }),
        ))
    }
}

pub struct ListNotes;

#[async_trait]
impl Tool for ListNotes {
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
            format!("{} Notiz(en).", notes.len())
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
        let expr = args["expr"].as_str().unwrap_or("");
        let value = meval::eval_str(expr).map_err(|e| anyhow::anyhow!("Ungültiger Ausdruck: {e}"))?;
        // Ganze Zahlen ohne Nachkommastellen zeigen.
        let shown = if value.fract() == 0.0 {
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

// Macht `Risk::Safe` explizit (alle hier sind ungefährlich).
#[allow(dead_code)]
const _: Risk = Risk::Safe;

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
        }
    }

    fn block<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(f)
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
    fn calc_rejects_garbage() {
        assert!(block(Calc.run(json!({ "expr": "abc(" }), &ctx())).is_err());
    }
}
