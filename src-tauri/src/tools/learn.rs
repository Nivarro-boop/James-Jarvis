//! Erklär-Modus: James erklärt ein Thema Schritt für Schritt im Panel und prüft danach mit Verständnisfragen.
//! Falsch beantwortete Fragen speichert das Panel als Schwächen (Lernkarten), siehe `Db::add_mistakes`.

use super::everyday::{learn_text, quiz_questions};
use super::{Outcome, Tool, ToolCtx};
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use serde_json::{json, Value};

const MAX_STEPS: usize = 8;
const MAX_QUESTIONS: usize = 6;

pub struct ExplainTopic;

#[async_trait]
impl Tool for ExplainTopic {
    fn name(&self) -> &'static str {
        "explain_topic"
    }
    fn description(&self) -> &'static str {
        "Erklär-Modus zum Lernen: zeigt ein Thema Schritt für Schritt im Panel (je Schritt ein Gedanke mit Beispiel) und \
         prüft danach mit Verständnisfragen. Nutze es, wenn der Nutzer etwas verstehen oder lernen will („Erklär mir \
         Schritt für Schritt …“, „Bring mir … bei“). Falsch beantwortete Fragen übt James später als Schwächen."
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "topic": { "type": "string", "description": "Thema, z. B. 'Photosynthese' oder 'Bruchrechnen'" },
                "steps": {
                    "type": "array",
                    "minItems": 2,
                    "maxItems": MAX_STEPS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "title": { "type": "string", "description": "Kurze Überschrift des Schritts" },
                            "text": { "type": "string", "description": "2 bis 5 einfache Sätze, gern mit Beispiel" }
                        },
                        "required": ["title", "text"]
                    }
                },
                "questions": {
                    "type": "array",
                    "maxItems": MAX_QUESTIONS,
                    "description": "2 bis 4 Verständnisfragen zum Schluss",
                    "items": {
                        "type": "object",
                        "properties": {
                            "question": { "type": "string" },
                            "options": { "type": "array", "items": { "type": "string" }, "description": "2 bis 6 Antworten" },
                            "answer": { "type": "integer", "description": "Index der richtigen Antwort, bei 0 beginnend" },
                            "explanation": { "type": "string", "description": "Ein Satz, warum die Antwort stimmt" }
                        },
                        "required": ["question", "options", "answer"]
                    }
                }
            },
            "required": ["topic", "steps"]
        })
    }
    fn label(&self, args: &Value) -> String {
        format!("Erklären: {}", args["topic"].as_str().unwrap_or("").trim())
    }
    async fn run(&self, args: Value, _ctx: &ToolCtx) -> Result<Outcome> {
        let topic = learn_text(&args["topic"], 100, "Das Thema", true)?;
        let list = args["steps"]
            .as_array()
            .filter(|list| list.len() >= 2)
            .ok_or_else(|| anyhow!("Die Erklärung braucht mindestens zwei Schritte."))?;
        if list.len() > MAX_STEPS {
            bail!("Höchstens {MAX_STEPS} Schritte; fasse Schritte zusammen.");
        }
        let steps = list
            .iter()
            .map(|step| {
                Ok(json!({
                    "title": learn_text(&step["title"], 100, "Eine Überschrift", true)?,
                    "text": learn_text(&step["text"], 1500, "Ein Schritt", false)?,
                }))
            })
            .collect::<Result<Vec<_>>>()?;
        let asked = args["questions"].as_array().cloned().unwrap_or_default();
        if asked.len() > MAX_QUESTIONS {
            bail!("Höchstens {MAX_QUESTIONS} Verständnisfragen.");
        }
        let questions = quiz_questions(&asked)?;
        Ok(Outcome::text(format!(
            "Die Erklärung „{topic}“ mit {} Schritten und {} Verständnisfrage(n) steht im Fenster. Sag nur in einem Satz, \
             dass es losgeht; wiederhole die Schritte nicht und verrate keine Lösungen. Der Nutzer kann dir danach Fragen stellen.",
            steps.len(),
            questions.len()
        ))
        .with_panel(
            "explain",
            &format!("Erklärt — {topic}"),
            json!({ "topic": topic, "steps": steps, "questions": questions }),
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
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn explain_checks_steps_and_questions() {
        let c = ctx();
        let good = json!({
            "topic": "  Photosynthese ",
            "steps": [
                { "title": "Was passiert?", "text": "Pflanzen machen aus Licht, Wasser und CO2 Zucker." },
                { "title": "Wo?", "text": "In den Chloroplasten der Blätter." }
            ],
            "questions": [
                { "question": "Was braucht die Pflanze?", "options": ["Licht", "Salz"], "answer": 0, "explanation": "Licht liefert die Energie." }
            ]
        });
        let out = block(ExplainTopic.run(good, &c)).unwrap();
        assert!(out
            .summary
            .contains("2 Schritten und 1 Verständnisfrage(n)"));
        let (kind, title, data) = out.panel.unwrap();
        assert_eq!(
            (kind.as_str(), title.as_str()),
            ("explain", "Erklärt — Photosynthese")
        );
        assert_eq!(data["steps"][1]["title"], "Wo?");
        assert_eq!(data["questions"][0]["answer"], 0);

        let no_questions = json!({ "topic": "X", "steps": [
            { "title": "a", "text": "b" }, { "title": "c", "text": "d" }
        ]});
        let out = block(ExplainTopic.run(no_questions, &c)).unwrap();
        assert_eq!(out.panel.unwrap().2["questions"], json!([]));

        let one_step = json!({ "topic": "X", "steps": [{ "title": "a", "text": "b" }] });
        assert!(block(ExplainTopic.run(one_step, &c)).is_err());
        let bad_answer = json!({ "topic": "X", "steps": [
            { "title": "a", "text": "b" }, { "title": "c", "text": "d" }
        ], "questions": [{ "question": "?", "options": ["a", "b"], "answer": 5 }]});
        assert!(block(ExplainTopic.run(bad_answer, &c)).is_err());
        assert_eq!(
            ExplainTopic.label(&json!({ "topic": "Brüche" })),
            "Erklären: Brüche"
        );
    }
}
