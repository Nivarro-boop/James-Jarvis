//! Schema des Werkzeugs delegate_tasks. Ausgeführt wird es im Agenten selbst (agent::delegate), weil die
//! Hilfsagenten Anbieter, Freigaben und Oberfläche des laufenden Gesprächs brauchen.

use super::{Outcome, Tool, ToolCtx};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct DelegateTasks;

#[async_trait]
impl Tool for DelegateTasks {
    fn name(&self) -> &'static str {
        crate::agent::DELEGATE_TOOL
    }
    fn description(&self) -> &'static str {
        "Verteilt einen großen Auftrag auf bis zu fünf Hilfsagenten, die gleichzeitig arbeiten (z. B. mehrere Themen \
         recherchieren, Angebote oder Produkte vergleichen). Jeder Hilfsagent hat die gleichen Werkzeuge, kennt aber das \
         Gespräch nicht: Schreib jede Anweisung vollständig und gib Gemeinsames in context mit. Liefert die Ergebnisse \
         aller Teilaufgaben zurück, auch Teilergebnisse, wenn ein Hilfsagent nicht fertig wurde."
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "context": { "type": "string", "description": "Optional: gemeinsamer Hintergrund für alle Hilfsagenten (Ziel, Vorgaben, bisherige Ergebnisse aus dem Gespräch)" },
                "tasks": {
                    "type": "array",
                    "maxItems": crate::agent::MAX_SUBAGENTS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "title": { "type": "string", "description": "Kurzer Titel der Teilaufgabe" },
                            "instructions": { "type": "string", "description": "Vollständige, eigenständige Anweisung mit allen nötigen Angaben" }
                        },
                        "required": ["title", "instructions"]
                    }
                }
            },
            "required": ["tasks"]
        })
    }
    fn label(&self, args: &Value) -> String {
        let count = args["tasks"].as_array().map_or(0, Vec::len);
        format!(
            "{count} Hilfsagent{} starten",
            if count == 1 { "" } else { "en" }
        )
    }
    async fn run(&self, _args: Value, _ctx: &ToolCtx) -> anyhow::Result<Outcome> {
        anyhow::bail!("Hilfsagenten können keine weiteren Hilfsagenten starten.")
    }
}
