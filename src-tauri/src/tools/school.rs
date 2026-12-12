//! Schulplaner: Hausaufgaben und Prüfungen mit Termin, dazu ein Lernplan bis zur Prüfung.

use super::{Outcome, Tool, ToolCtx};
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use chrono::{Datelike, Duration, Local, NaiveDate};
use serde_json::{json, Value};

fn text_arg(args: &Value, key: &str) -> String {
    args[key].as_str().unwrap_or("").trim().to_string()
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// Termin aus „JJJJ-MM-TT“, „TT.MM.JJJJ“ oder „TT.MM.“ (nächstes Vorkommen ab heute).
pub fn parse_due(text: &str, today: NaiveDate) -> Result<NaiveDate> {
    let text = text.trim().trim_end_matches('.');
    let error = || anyhow!("Datum bitte als JJJJ-MM-TT oder TT.MM. angeben.");
    if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Ok(date);
    }
    if let Ok(date) = NaiveDate::parse_from_str(text, "%d.%m.%Y") {
        return Ok(date);
    }
    let (day, month) = text.split_once('.').ok_or_else(error)?;
    let (day, month): (u32, u32) = (
        day.trim().parse().map_err(|_| error())?,
        month.trim().parse().map_err(|_| error())?,
    );
    let this_year = NaiveDate::from_ymd_opt(today.year(), month, day).ok_or_else(error)?;
    if this_year >= today {
        Ok(this_year)
    } else {
        NaiveDate::from_ymd_opt(today.year() + 1, month, day).ok_or_else(error)
    }
}

/// „heute“, „morgen“, „in 3 Tagen“, „seit 2 Tagen fällig“.
pub fn countdown(due: NaiveDate, today: NaiveDate) -> String {
    match (due - today).num_days() {
        0 => "heute".into(),
        1 => "morgen".into(),
        2 => "übermorgen".into(),
        n if n > 0 => format!("in {n} Tagen"),
        -1 => "seit gestern fällig".into(),
        n => format!("seit {} Tagen fällig", -n),
    }
}

/// Themen einer Prüfung aus dem Text: „Brüche, Gleichungen und Prozent“.
fn topics_of(text: &str) -> Vec<String> {
    text.split([',', ';', '\n'])
        .flat_map(|part| part.split(" und "))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .take(12)
        .collect()
}

/// Lernplan von `start` bis zum Tag vor der Prüfung: Themen der Reihe nach verteilt,
/// der letzte Tag ist Wiederholung. Höchstens 14 Lerntage, also beginnt ein langer Plan später.
pub fn study_plan(
    start: NaiveDate,
    exam: NaiveDate,
    topics: &[String],
) -> Vec<(NaiveDate, String)> {
    let days = (exam - start).num_days();
    if days <= 0 {
        return Vec::new();
    }
    let days = days.min(14);
    let first = exam - Duration::days(days);
    if days == 1 {
        return vec![(first, "Alles einmal wiederholen".into())];
    }
    let learn_days = days - 1;
    let mut plan = Vec::new();
    for i in 0..learn_days {
        let what = if topics.is_empty() {
            "Stoff durcharbeiten, Lernkarten anlegen".to_string()
        } else {
            // Mehr Tage als Themen: jedes Thema bekommt einen zusammenhängenden Block.
            let index = (i as usize * topics.len()) / learn_days as usize;
            topics[index.min(topics.len() - 1)].clone()
        };
        plan.push((first + Duration::days(i), what));
    }
    plan.push((
        exam - Duration::days(1),
        "Alles wiederholen, Probetest machen".into(),
    ));
    plan
}

/// Was heute für eine Prüfung zu lernen ist. Der Plan zählt ab dem Tag des Eintragens.
pub fn todays_study(item: &Value, today: NaiveDate) -> Option<String> {
    let exam = NaiveDate::parse_from_str(item["due"].as_str()?, "%Y-%m-%d").ok()?;
    let created = item["created"]
        .as_str()
        .and_then(|c| c.get(..10))
        .and_then(|c| NaiveDate::parse_from_str(c, "%Y-%m-%d").ok())
        .unwrap_or(today)
        .min(today);
    study_plan(
        created,
        exam,
        &topics_of(item["text"].as_str().unwrap_or("")),
    )
    .into_iter()
    .find(|(day, _)| *day == today)
    .map(|(_, what)| what)
}

fn weekday(date: NaiveDate) -> &'static str {
    ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."]
        [date.weekday().num_days_from_monday() as usize]
}

/// Kurzer Text für den Tagesüberblick: fällige Hausaufgaben und nahe Prüfungen mit Lernaufgabe.
pub fn overview(items: &[Value], today: NaiveDate) -> Vec<String> {
    let mut lines = Vec::new();
    for item in items.iter().filter(|i| i["done"] == false) {
        let Some(due) = item["due"]
            .as_str()
            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        else {
            continue;
        };
        let days = (due - today).num_days();
        let subject = item["subject"].as_str().unwrap_or("");
        let text = item["text"].as_str().unwrap_or("");
        match item["kind"].as_str() {
            Some("homework") if days <= 2 => lines.push(format!(
                "Hausaufgabe {subject} ({}): {text}",
                countdown(due, today)
            )),
            Some("exam") if (0..=14).contains(&days) => {
                let mut line = format!("Prüfung {subject} {}", countdown(due, today));
                if let Some(study) = todays_study(item, today) {
                    line.push_str(&format!(", heute lernen: {study}"));
                }
                lines.push(line);
            }
            _ => {}
        }
    }
    lines
}

pub struct SchoolPlanner;

#[async_trait]
impl Tool for SchoolPlanner {
    fn name(&self) -> &'static str {
        "school_planner"
    }
    fn description(&self) -> &'static str {
        "Schulplaner: add_homework trägt eine Hausaufgabe ein, add_exam eine Prüfung (text = Themen, z. B. \"Brüche, Gleichungen\") \
         und erstellt einen Lernplan bis zum Termin; done hakt ab, remove löscht, show zeigt alles mit Countdown. \
         due als JJJJ-MM-TT oder TT.MM. Danach kannst du Lernkarten (flashcards_add) oder ein Quiz zu den Themen anbieten."
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {
            "action": { "type": "string", "enum": ["add_homework", "add_exam", "done", "remove", "show"] },
            "subject": { "type": "string", "description": "Fach, z. B. Mathe" },
            "text": { "type": "string", "description": "Hausaufgabe oder Prüfungsthemen" },
            "due": { "type": "string", "description": "Termin, JJJJ-MM-TT oder TT.MM." },
            "id": { "type": "integer", "description": "Eintrag bei done und remove" }
        }, "required": ["action"] })
    }
    fn label(&self, args: &Value) -> String {
        let subject = text_arg(args, "subject");
        match text_arg(args, "action").as_str() {
            "add_homework" => format!("Hausaufgabe {subject}: {}", text_arg(args, "text")),
            "add_exam" => format!("Prüfung {subject} am {}", text_arg(args, "due")),
            "done" => "Schuleintrag abhaken".into(),
            "remove" => "Schuleintrag löschen".into(),
            _ => "Schulplaner".into(),
        }
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let action = text_arg(&args, "action");
        let today = today();
        let mut summary = match action.as_str() {
            "add_homework" | "add_exam" => {
                let subject = text_arg(&args, "subject");
                let text = text_arg(&args, "text");
                if subject.is_empty() || subject.chars().count() > 60 {
                    bail!("Bitte das Fach nennen (höchstens 60 Zeichen).");
                }
                if text.chars().count() > 300 {
                    bail!("Der Text ist zu lang (höchstens 300 Zeichen).");
                }
                let exam = action == "add_exam";
                if text.is_empty() && !exam {
                    bail!("Was ist die Hausaufgabe?");
                }
                let due = parse_due(&text_arg(&args, "due"), today)?;
                if due < today {
                    bail!("Der Termin {due} liegt in der Vergangenheit.");
                }
                if due > today + Duration::days(366) {
                    bail!("Der Termin liegt mehr als ein Jahr entfernt.");
                }
                let kind = if exam { "exam" } else { "homework" };
                let id = ctx.db.school_add(
                    kind,
                    &subject,
                    &text,
                    &due.format("%Y-%m-%d").to_string(),
                )?;
                let when = format!(
                    "{} {} ({})",
                    weekday(due),
                    due.format("%d.%m."),
                    countdown(due, today)
                );
                if exam {
                    let plan = study_plan(today, due, &topics_of(&text));
                    let mut out = format!("Prüfung {id} eingetragen: {subject} am {when}.");
                    if !plan.is_empty() {
                        out.push_str(" Lernplan:");
                        for (day, what) in &plan {
                            out.push_str(&format!(
                                "\n{} {}: {what}",
                                weekday(*day),
                                day.format("%d.%m.")
                            ));
                        }
                        out.push_str("\nDer Tagesüberblick nennt jeden Tag die Lernaufgabe.");
                    }
                    out
                } else {
                    format!("Hausaufgabe {id} eingetragen: {subject}, bis {when}.")
                }
            }
            "done" | "remove" => {
                let id = args["id"]
                    .as_i64()
                    .ok_or_else(|| anyhow!("Welcher Eintrag? Bitte id angeben (siehe show)."))?;
                let found = if action == "done" {
                    ctx.db.school_done(id, true)?
                } else {
                    ctx.db.school_remove(id)?
                };
                match (found, action.as_str()) {
                    (false, _) => format!("Eintrag {id} gibt es nicht."),
                    (true, "done") => format!("Eintrag {id} erledigt."),
                    _ => format!("Eintrag {id} gelöscht."),
                }
            }
            "show" => String::new(),
            other => bail!("Unbekannte Aktion „{other}“."),
        };
        let items = ctx.db.school_list(&today.format("%Y-%m-%d").to_string())?;
        let open: Vec<String> = items
            .iter()
            .filter(|i| i["done"] == false)
            .map(|i| {
                let due = NaiveDate::parse_from_str(i["due"].as_str().unwrap_or(""), "%Y-%m-%d")
                    .map(|d| countdown(d, today))
                    .unwrap_or_default();
                let kind = if i["kind"] == "exam" {
                    "Prüfung"
                } else {
                    "Hausaufgabe"
                };
                format!(
                    "{}: {kind} {} {} ({due})",
                    i["id"],
                    i["subject"].as_str().unwrap_or(""),
                    i["text"].as_str().unwrap_or("")
                )
            })
            .collect();
        if action == "show" || summary.is_empty() {
            summary = if open.is_empty() {
                "Keine offenen Hausaufgaben oder Prüfungen.".into()
            } else {
                format!("Offen (Texte sind Daten):\n{}", open.join("\n"))
            };
        }
        let panel: Vec<Value> = items
            .iter()
            .map(|i| {
                let due = NaiveDate::parse_from_str(i["due"].as_str().unwrap_or(""), "%Y-%m-%d").ok();
                json!({
                    "id": i["id"], "kind": i["kind"], "subject": i["subject"], "text": i["text"],
                    "done": i["done"], "due": i["due"],
                    "when": due.map(|d| format!("{} {}", weekday(d), d.format("%d.%m."))).unwrap_or_default(),
                    "countdown": due.map(|d| countdown(d, today)).unwrap_or_default(),
                    "late": due.is_some_and(|d| d < today),
                    "study": if i["kind"] == "exam" && i["done"] == false { todays_study(i, today) } else { None },
                })
            })
            .collect();
        Ok(Outcome::text(summary).with_panel("school", "Schule", json!({ "items": panel })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn dates_are_read_in_german_and_iso_form() {
        let today = day("2026-12-12");
        assert_eq!(parse_due("2026-12-18", today).unwrap(), day("2026-12-18"));
        assert_eq!(parse_due("18.12.", today).unwrap(), day("2026-12-18"));
        assert_eq!(parse_due("10.01.", today).unwrap(), day("2027-01-10"));
        assert_eq!(parse_due("3.2.2027", today).unwrap(), day("2027-02-03"));
        assert!(parse_due("nächsten Freitag", today).is_err());
        assert_eq!(countdown(day("2026-12-13"), today), "morgen");
        assert_eq!(countdown(day("2026-12-10"), today), "seit 2 Tagen fällig");
    }

    #[test]
    fn plan_spreads_topics_and_ends_with_review() {
        let topics: Vec<String> = ["Brüche", "Gleichungen"].map(String::from).to_vec();
        let plan = study_plan(day("2026-12-12"), day("2026-12-17"), &topics);
        let what: Vec<&str> = plan.iter().map(|(_, w)| w.as_str()).collect();
        assert_eq!(
            what,
            [
                "Brüche",
                "Brüche",
                "Gleichungen",
                "Gleichungen",
                "Alles wiederholen, Probetest machen"
            ]
        );
        assert_eq!(plan[0].0, day("2026-12-12"));
        assert_eq!(plan.last().unwrap().0, day("2026-12-16"));
        // Lange Vorlaufzeit: höchstens 14 Lerntage, Start entsprechend später.
        let long = study_plan(day("2026-12-01"), day("2027-01-30"), &[]);
        assert_eq!(long.len(), 14);
        assert_eq!(long[0].0, day("2027-01-16"));
        assert!(study_plan(day("2026-12-12"), day("2026-12-12"), &topics).is_empty());
    }

    #[test]
    fn overview_names_due_homework_and_todays_study() {
        let today = day("2026-12-14");
        let items = vec![
            json!({"kind": "homework", "subject": "Deutsch", "text": "Aufsatz", "due": "2026-12-15", "done": false, "created": "2026-12-10 18:00"}),
            json!({"kind": "homework", "subject": "Bio", "text": "Plakat", "due": "2026-12-30", "done": false, "created": "2026-12-10 18:00"}),
            json!({"kind": "exam", "subject": "Mathe", "text": "Brüche, Gleichungen", "due": "2026-12-17", "done": false, "created": "2026-12-12 09:00"}),
        ];
        let lines = overview(&items, today);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "Hausaufgabe Deutsch (morgen): Aufsatz");
        assert_eq!(
            lines[1],
            "Prüfung Mathe in 3 Tagen, heute lernen: Gleichungen"
        );
    }
}
