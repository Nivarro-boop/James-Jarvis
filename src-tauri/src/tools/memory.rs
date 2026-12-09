//! Gedächtnis-Werkzeuge: Fakten über den Nutzer dauerhaft merken und wieder vergessen.
//! Beide brauchen eine Freigabe, damit nichts unbemerkt ins Gedächtnis gelangt.

use super::{Outcome, Risk, Tool, ToolCtx};
use crate::db::Table;
use crate::memory::{clean_fact, MAX_FACTS};
use async_trait::async_trait;
use serde_json::{json, Value};

fn memory_outcome(summary: String, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
    let entries = ctx.db.memory_entries()?;
    Ok(Outcome::text(summary).with_panel("memory", "Gedächtnis", json!({ "entries": entries })))
}

pub struct Remember;

#[async_trait]
impl Tool for Remember {
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn name(&self) -> &'static str {
        "remember"
    }
    fn description(&self) -> &'static str {
        "Merkt sich dauerhaft einen kurzen Fakt über den Nutzer (Vorliebe, Projekt, Person, Arbeitsweise). Steht danach in jedem Gespräch zur Verfügung. Keine Passwörter oder Schlüssel."
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "fact": { "type": "string", "description": "Ein kurzer, eigenständiger Satz in der dritten Person, z. B. 'Trinkt Kaffee schwarz.'" } },
            "required": ["fact"]
        })
    }
    fn label(&self, args: &Value) -> String {
        format!("Merken: {}", args["fact"].as_str().unwrap_or(""))
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let fact =
            clean_fact(args["fact"].as_str().unwrap_or("")).map_err(|e| anyhow::anyhow!(e))?;
        let known = ctx.db.list_memory()?;
        if known.iter().any(|(_, old)| old.eq_ignore_ascii_case(&fact)) {
            return memory_outcome("Das ist bereits gespeichert.".into(), ctx);
        }
        if known.len() >= MAX_FACTS {
            anyhow::bail!(
                "Das Gedächtnis ist voll ({MAX_FACTS} Einträge). Bitte zuerst etwas löschen."
            );
        }
        let id = ctx.db.add_text(Table::Memory, &fact)?;
        memory_outcome(format!("Gemerkt als Eintrag {id}: {fact}"), ctx)
    }
}

pub struct ForgetMemory;

#[async_trait]
impl Tool for ForgetMemory {
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn name(&self) -> &'static str {
        "forget_memory"
    }
    fn description(&self) -> &'static str {
        "Löscht einen Eintrag aus dem Gedächtnis anhand seiner Nummer."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{"id":{"type":"integer","description":"Nummer des Eintrags"}},"required":["id"]})
    }
    fn label(&self, args: &Value) -> String {
        format!("Gedächtnis-Eintrag {} löschen", args["id"])
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        let id = args["id"]
            .as_i64()
            .filter(|id| *id > 0)
            .ok_or_else(|| anyhow::anyhow!("Ungültige Nummer"))?;
        if ctx.db.delete(Table::Memory, id)? {
            memory_outcome(format!("Eintrag {id} ist gelöscht."), ctx)
        } else {
            anyhow::bail!("Eintrag {id} nicht gefunden")
        }
    }
}
