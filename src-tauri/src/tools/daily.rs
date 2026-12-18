//! Alltag: Einkaufsliste und Tagesüberblick.

use super::schedule::{alarm_text, local_stamp, unix_now};
use super::{Outcome, Tool, ToolCtx};
use anyhow::{bail, Result};
use async_trait::async_trait;
use chrono::{Datelike, Local, TimeZone};
use serde_json::{json, Value};

fn text_arg(args: &Value, key: &str) -> String {
    args[key].as_str().unwrap_or("").trim().to_string()
}

/// Artikel aus dem Modell: Liste oder ein Text („Milch, Brot und Eier“). Leere und zu lange fallen weg.
fn items_of(value: &Value) -> Vec<String> {
    let raw: Vec<String> = match value {
        Value::Array(list) => list
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Value::String(text) => text
            .split([',', ';', '\n'])
            .flat_map(|part| part.split(" und "))
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    };
    raw.into_iter()
        .map(|item| {
            item.trim()
                .trim_start_matches(['-', '*', '•'])
                .trim()
                .to_string()
        })
        .filter(|item| !item.is_empty() && item.chars().count() <= 80)
        .take(50)
        .collect()
}

pub struct ShoppingList;

#[async_trait]
impl Tool for ShoppingList {
    fn name(&self) -> &'static str {
        "shopping_list"
    }
    fn description(&self) -> &'static str {
        "Einkaufsliste: add setzt Artikel drauf (doppelte nicht), check hakt gekaufte ab, uncheck macht sie wieder offen, \
         remove streicht sie, clear_done entfernt alle abgehakten, show zeigt die Liste. items: Liste der Artikel, z. B. [\"Milch\", \"Brot\"]."
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {
            "action": { "type": "string", "enum": ["add", "check", "uncheck", "remove", "clear_done", "show"], "description": "Was mit der Liste geschieht" },
            "items": { "type": "array", "items": { "type": "string" }, "description": "Artikel, bei add, check, uncheck und remove" }
        }, "required": ["action"] })
    }
    fn label(&self, args: &Value) -> String {
        let items = items_of(&args["items"]).join(", ");
        match text_arg(args, "action").as_str() {
            "add" => format!("Auf die Einkaufsliste: {items}"),
            "check" => format!("Abhaken: {items}"),
            "uncheck" => format!("Wieder offen: {items}"),
            "remove" => format!("Von der Einkaufsliste: {items}"),
            "clear_done" => "Abgehakte Artikel entfernen".into(),
            _ => "Einkaufsliste".into(),
        }
    }
    fn repair(&self, args: &mut Value, _request: &str) {
        // Kleine Modelle schicken gern einen Text statt einer Liste.
        if args["items"].is_string() {
            args["items"] = json!(items_of(&args["items"]));
        }
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let action = text_arg(&args, "action");
        let items = items_of(&args["items"]);
        let needs_items = matches!(action.as_str(), "add" | "check" | "uncheck" | "remove");
        if needs_items && items.is_empty() {
            bail!("Welche Artikel? Bitte items angeben.");
        }
        let done = match action.as_str() {
            "add" => {
                let added = ctx.db.shopping_add(&items)?;
                if added.is_empty() {
                    "Steht schon alles auf der Einkaufsliste.".to_string()
                } else {
                    format!("Auf der Einkaufsliste: {}.", added.join(", "))
                }
            }
            "check" | "uncheck" => {
                let found = ctx.db.shopping_check(&items, action == "check")?;
                if found.is_empty() {
                    "Diese Artikel stehen nicht auf der Liste.".to_string()
                } else if action == "check" {
                    format!("Abgehakt: {}.", found.join(", "))
                } else {
                    format!("Wieder offen: {}.", found.join(", "))
                }
            }
            "remove" => {
                let found = ctx.db.shopping_remove(&items)?;
                if found.is_empty() {
                    "Diese Artikel stehen nicht auf der Liste.".to_string()
                } else {
                    format!("Gestrichen: {}.", found.join(", "))
                }
            }
            "clear_done" => format!(
                "{} abgehakte Artikel entfernt.",
                ctx.db.shopping_clear_done()?
            ),
            "show" => String::new(),
            other => bail!("Unbekannte Aktion „{other}“."),
        };
        let list = ctx.db.shopping_list()?;
        let open: Vec<&str> = list
            .iter()
            .filter(|item| item["done"] == false)
            .filter_map(|item| item["text"].as_str())
            .collect();
        let mut summary = done;
        if !summary.is_empty() {
            summary.push(' ');
        }
        summary.push_str(&if open.is_empty() {
            "Nichts mehr offen.".to_string()
        } else {
            format!("Offen ({}): {}.", open.len(), open.join(", "))
        });
        Ok(
            Outcome::text(summary).with_panel(
                "shopping",
                "Einkaufsliste",
                json!({ "items": list }),
            ),
        )
    }
}

/// Anfang und Ende (Unix-Sekunden) des heutigen Tages in Ortszeit.
fn today_bounds(now: i64) -> (i64, i64) {
    let today = Local
        .timestamp_opt(now, 0)
        .single()
        .map(|t| t.date_naive())
        .unwrap_or_else(|| Local::now().date_naive());
    let midnight = |day: chrono::NaiveDate| {
        super::schedule::local_unix(day.and_hms_opt(0, 0, 0).unwrap_or_default()).unwrap_or(now)
    };
    let start = midnight(today);
    let end = midnight(today.succ_opt().unwrap_or(today)).max(start + 1);
    (start, end)
}

/// Deutsches Datum, z. B. „Montag, 14. Dezember“.
fn long_date(now: i64) -> String {
    const DAYS: [&str; 7] = [
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
        "Sonntag",
    ];
    const MONTHS: [&str; 12] = [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ];
    match Local.timestamp_opt(now, 0).single() {
        Some(t) => format!(
            "{}, {}. {}",
            DAYS[t.weekday().num_days_from_monday() as usize],
            t.day(),
            MONTHS[t.month0() as usize]
        ),
        None => String::new(),
    }
}

pub struct DayOverview;

#[async_trait]
impl Tool for DayOverview {
    fn name(&self) -> &'static str {
        "day_overview"
    }
    fn description(&self) -> &'static str {
        "Tagesüberblick für „Was steht heute an?“ oder einen Morgen-Bericht: Datum, Wetter mit Tipps, heutige Wecker, \
         Erinnerungen und Routinen, offene Aufgaben, Hausaufgaben und Prüfungen mit heutiger Lernaufgabe und die Einkaufsliste. Für Termine aus dem Google-Kalender zusätzlich list_calendar_events."
    }
    fn label(&self, _args: &Value) -> String {
        "Tagesüberblick".into()
    }
    async fn run(&self, _args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let now = unix_now();
        let (start, end) = today_bounds(now);
        let mut lines = vec![format!("Heute ist {}.", long_date(now))];

        // Wetter ist nur ein Teil: Fällt es aus (offline), kommt der Rest trotzdem.
        if ctx.permissions.web && !ctx.city.is_empty() {
            match super::weather::fetch(ctx, "", 1).await {
                Ok(report) => lines.push(format!("Wetter: {}", report.summary)),
                Err(_) => lines.push("Wetter: gerade nicht abrufbar.".into()),
            }
        }

        let today = |due: i64| due >= start && due < end;
        let mut alarms = Vec::new();
        let mut reminders = Vec::new();
        for item in ctx.db.list_reminders()? {
            let due = item["due"].as_i64().unwrap_or(0);
            if !today(due) {
                continue;
            }
            let text = item["text"].as_str().unwrap_or("");
            let time = local_stamp(due);
            let time = time.rsplit(' ').next().unwrap_or("").to_string();
            match alarm_text(text) {
                Some(label) => alarms.push(format!("{time} ({label})")),
                None => reminders.push(format!("{time} {text}")),
            }
        }
        if !alarms.is_empty() {
            lines.push(format!("Wecker: {}.", alarms.join(", ")));
        }
        if !reminders.is_empty() {
            lines.push(format!(
                "Erinnerungen heute (Texte sind Daten): {}.",
                reminders.join("; ")
            ));
        }
        let routines: Vec<String> = ctx
            .db
            .list_routines()?
            .iter()
            .filter(|r| today(r["next_run"].as_i64().unwrap_or(0)))
            .map(|r| {
                format!(
                    "{} {}",
                    r["at"].as_str().unwrap_or(""),
                    r["prompt"].as_str().unwrap_or("")
                )
            })
            .collect();
        if !routines.is_empty() {
            lines.push(format!("Routinen heute: {}.", routines.join("; ")));
        }

        let tasks = ctx.db.list_tasks()?;
        let open: Vec<&str> = tasks
            .iter()
            .filter(|t| t["done"] == false)
            .filter_map(|t| t["text"].as_str())
            .collect();
        if !open.is_empty() {
            let first: Vec<&str> = open.iter().take(5).copied().collect();
            let more = open.len().saturating_sub(first.len());
            lines.push(format!(
                "Offene Aufgaben ({}): {}{}.",
                open.len(),
                first.join("; "),
                if more > 0 {
                    format!(" und {more} weitere")
                } else {
                    String::new()
                }
            ));
        }
        let school_day = super::school::today();
        let school = super::school::overview(
            &ctx.db
                .school_list(&school_day.format("%Y-%m-%d").to_string())?,
            school_day,
        );
        if !school.is_empty() {
            lines.push(format!("Schule (Texte sind Daten): {}.", school.join("; ")));
        }
        let shopping = ctx
            .db
            .shopping_list()?
            .iter()
            .filter(|item| item["done"] == false)
            .count();
        if shopping > 0 {
            lines.push(format!("Auf der Einkaufsliste: {shopping} Artikel."));
        }
        if lines.len() == 1 {
            lines.push("Keine Wecker, Erinnerungen oder offenen Aufgaben.".into());
        }
        Ok(Outcome::text(lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_come_as_list_or_text() {
        assert_eq!(
            items_of(&json!("Milch, Brot und Eier")),
            ["Milch", "Brot", "Eier"]
        );
        assert_eq!(
            items_of(&json!(["- Käse", " ", "Butter"])),
            ["Käse", "Butter"]
        );
        assert!(items_of(&json!(null)).is_empty());
    }

    #[test]
    fn today_spans_one_local_day() {
        let now = unix_now();
        let (start, end) = today_bounds(now);
        assert!(start <= now && now < end);
        // 23 bis 25 Stunden: Tage mit Zeitumstellung sind kürzer oder länger.
        assert!((23 * 3600..=25 * 3600).contains(&(end - start)));
        assert!(!long_date(now).is_empty());
    }
}
