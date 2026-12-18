//! Erinnerungen und Routinen: Zeiten lesen, Wochentage, nächster Termin und die sechs Werkzeuge.
//! Gleiche Regeln und Texte wie im früheren C++-Kern (native/src/tools.cpp, native/src/learning.cpp).

use super::everyday::learn_text;
use super::{Outcome, Risk, Tool, ToolCtx};
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde_json::{json, Value};

/// Kennzeichen eines Weckers im Erinnerungstext: Die Oberfläche klingelt dann, bis der Nutzer ihn ausschaltet.
pub const ALARM_MARK: &str = "⏰ ";

/// Ist diese Erinnerung ein Wecker? Liefert dann den Text ohne Kennzeichen.
pub fn alarm_text(text: &str) -> Option<&str> {
    text.strip_prefix(ALARM_MARK)
}

pub fn unix_now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Ortszeit als Text, z. B. „Mo. 23.11. 08:30“.
pub fn local_stamp(unix: i64) -> String {
    const DAYS: [&str; 7] = ["So.", "Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa."];
    match Local.timestamp_opt(unix, 0).single() {
        Some(t) => format!(
            "{} {:02}.{:02}. {}",
            DAYS[t.weekday().num_days_from_sunday() as usize],
            t.day(),
            t.month(),
            t.format("%H:%M")
        ),
        None => String::new(),
    }
}

/// Ortszeit → Unix-Sekunden. In einer Lücke der Sommerzeit gilt die nächste gültige Stunde.
pub fn local_unix(time: NaiveDateTime) -> Result<i64> {
    Local
        .from_local_datetime(&time)
        .earliest()
        .or_else(|| {
            Local
                .from_local_datetime(&(time + Duration::hours(1)))
                .earliest()
        })
        .map(|t| t.timestamp())
        .ok_or_else(|| anyhow!("Ungültige Uhrzeit."))
}

fn numbers(text: &str, separator: char, count: usize) -> Option<Vec<u32>> {
    let parts: Vec<u32> = text
        .split(separator)
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    (parts.len() == count).then_some(parts)
}

/// „HH:MM“ (heute, sonst morgen) oder „JJJJ-MM-TT HH:MM“ in Ortszeit → Unix-Sekunden.
pub fn parse_when(text: &str, now: i64) -> Result<i64> {
    let text = text.trim();
    let format_error = || anyhow!("Zeit bitte als HH:MM oder JJJJ-MM-TT HH:MM angeben.");
    let (date, clock) = match text.split_once(' ') {
        Some((date, clock)) => (
            Some(numbers(date.trim(), '-', 3).ok_or_else(format_error)?),
            clock.trim(),
        ),
        None => (None, text),
    };
    let clock = numbers(clock, ':', 2).ok_or_else(format_error)?;
    let time = NaiveTime::from_hms_opt(clock[0], clock[1], 0)
        .ok_or_else(|| anyhow!("Ungültige Uhrzeit."))?;
    let today = Local
        .timestamp_opt(now, 0)
        .single()
        .ok_or_else(|| anyhow!("Die Ortszeit ist nicht lesbar."))?
        .date_naive();
    let day = match &date {
        Some(d) => NaiveDate::from_ymd_opt(d[0] as i32, d[1], d[2])
            .ok_or_else(|| anyhow!("Ungültige Uhrzeit."))?,
        None => today,
    };
    let due = local_unix(day.and_time(time))?;
    // Nur eine Uhrzeit, die heute schon vorbei ist, meint morgen.
    if date.is_none() && due <= now {
        return local_unix((day + Duration::days(1)).and_time(time));
    }
    Ok(due)
}

/// Wochentage als Bitmaske, Montag = Bit 0: täglich 127, werktags 31, Wochenende 96.
pub fn parse_days(text: &str) -> Result<i64> {
    let value = text.trim().to_lowercase();
    if value.is_empty() || ["täglich", "taeglich", "jeden tag", "daily"].contains(&value.as_str())
    {
        return Ok(127);
    }
    if ["werktags", "wochentags", "mo-fr"].contains(&value.as_str()) {
        return Ok(31);
    }
    if ["wochenende", "am wochenende"].contains(&value.as_str()) {
        return Ok(96);
    }
    const NAMES: [&str; 7] = ["mo", "di", "mi", "do", "fr", "sa", "so"];
    let mut mask = 0i64;
    for token in value
        .split([',', ' ', ';', '/'])
        .filter(|t| !t.is_empty() && *t != "und")
    {
        let prefix: String = token.chars().take(2).collect();
        let index = NAMES.iter().position(|n| *n == prefix).ok_or_else(|| {
            anyhow!("Unbekannter Tag: {token}. Erlaubt: täglich, werktags, wochenende oder mo,di,mi,do,fr,sa,so.")
        })?;
        mask |= 1 << index;
    }
    if mask == 0 {
        bail!("Bitte mindestens einen Tag angeben.");
    }
    Ok(mask)
}

pub fn days_text(mask: i64) -> String {
    match mask {
        127 => "täglich".into(),
        31 => "werktags".into(),
        96 => "am Wochenende".into(),
        _ => ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, n)| *n)
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// Nächster Lauf einer Routine nach `after` (Unix-Sekunden).
pub fn next_routine_run(at: &str, days: i64, after: i64) -> Result<i64> {
    let clock_error = || anyhow!("Bitte die Uhrzeit als HH:MM angeben, zum Beispiel 07:30.");
    let (hour, minute) = at.split_once(':').ok_or_else(clock_error)?;
    if hour.is_empty()
        || hour.len() > 2
        || minute.len() != 2
        || !hour
            .chars()
            .chain(minute.chars())
            .all(|c| c.is_ascii_digit())
    {
        return Err(clock_error());
    }
    let time =
        NaiveTime::from_hms_opt(hour.parse()?, minute.parse()?, 0).ok_or_else(clock_error)?;
    if days <= 0 || days > 127 {
        bail!("Bitte mindestens einen Tag angeben.");
    }
    let today = Local
        .timestamp_opt(after, 0)
        .single()
        .ok_or_else(|| anyhow!("Die Ortszeit ist nicht lesbar."))?
        .date_naive();
    for offset in 0..=8 {
        let day = today + Duration::days(offset);
        let Ok(when) = local_unix(day.and_time(time)) else {
            continue;
        };
        if when <= after {
            continue;
        }
        let weekday = Local
            .timestamp_opt(when, 0)
            .single()
            .map(|t| t.weekday().num_days_from_monday());
        if weekday.is_some_and(|index| days & (1 << index) != 0) {
            return Ok(when);
        }
    }
    bail!("Für diese Routine gibt es keinen nächsten Termin.")
}

/// Passwörter, Schlüssel, Kartennummern gehören nicht in Routinen oder Fähigkeiten.
pub fn looks_secret(text: &str) -> bool {
    static SECRET: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    SECRET
        .get_or_init(|| {
            regex::Regex::new(
                r"(?i)passw|kennwort|\bpin\b|api[ _-]?key|api-schlüssel|\btoken\b|\bsk-[A-Za-z0-9_-]{8}|\bghp_|\biban\b|kreditkart|\bcvc\b|\bcvv\b|\b[0-9]{13,19}\b",
            )
            .unwrap()
        })
        .is_match(text)
}

fn reminders_outcome(summary: String, ctx: &ToolCtx) -> Result<Outcome> {
    Ok(Outcome::text(summary).with_panel(
        "reminders",
        "Erinnerungen",
        json!({ "reminders": ctx.db.list_reminders()?, "now": unix_now() }),
    ))
}

/// Routinen mit lesbaren Tagen, wie im Panel.
pub fn routines_json(db: &crate::db::Db) -> Result<Vec<Value>> {
    let mut list = db.list_routines()?;
    for routine in &mut list {
        routine["days_text"] = json!(days_text(routine["days"].as_i64().unwrap_or(0)));
    }
    Ok(list)
}

fn routines_outcome(summary: String, ctx: &ToolCtx) -> Result<Outcome> {
    Ok(Outcome::text(summary).with_panel(
        "routines",
        "Routinen",
        json!({ "routines": routines_json(&ctx.db)?, "now": unix_now() }),
    ))
}

fn text_arg(args: &Value, key: &str) -> String {
    args[key].as_str().unwrap_or("").trim().to_string()
}

pub struct SetReminder;

#[async_trait]
impl Tool for SetReminder {
    fn name(&self) -> &'static str {
        "set_reminder"
    }
    fn description(&self) -> &'static str {
        "Erinnert den Nutzer zu einer Zeit mit Windows-Benachrichtigung und Ansage, auch wenn das Fenster verborgen ist. \
         Entweder in_minutes (relativ) oder at (HH:MM heute bzw. morgen, oder JJJJ-MM-TT HH:MM). \
         Für einen Wecker („weck mich um 7“) alarm = true: Er klingelt, bis der Nutzer ihn ausschaltet."
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "text": { "type": "string", "description": "Woran erinnert wird, kurz, z. B. 'Wäsche aufhängen'" },
                "in_minutes": { "type": "integer", "description": "In so vielen Minuten, 1 bis 525600" },
                "at": { "type": "string", "description": "Uhrzeit HH:MM oder Datum und Uhrzeit JJJJ-MM-TT HH:MM" },
                "alarm": { "type": "boolean", "description": "true = Wecker, klingelt bis zum Ausschalten" }
            },
            "required": ["text"]
        })
    }
    fn label(&self, args: &Value) -> String {
        if args["alarm"].as_bool() == Some(true) {
            return format!("Wecker: {}", text_arg(args, "at"));
        }
        format!("Erinnerung: {}", text_arg(args, "text"))
    }
    fn repair(&self, args: &mut Value, _request: &str) {
        // Ein Wecker braucht keinen eigenen Text.
        if args["alarm"].as_bool() == Some(true) && text_arg(args, "text").is_empty() {
            args["text"] = json!("Aufstehen");
        }
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let alarm = args["alarm"].as_bool() == Some(true);
        let text = learn_text(&args["text"], 200, "Der Erinnerungstext", true)?;
        let now = unix_now();
        let due = if let Some(minutes) = args["in_minutes"].as_i64() {
            if !(1..=525_600).contains(&minutes) {
                bail!("Die Erinnerung muss 1 Minute bis 1 Jahr entfernt sein.");
            }
            now + minutes * 60
        } else if !text_arg(&args, "at").is_empty() {
            let due = parse_when(&text_arg(&args, "at"), now)?;
            if due <= now {
                bail!("Dieser Zeitpunkt liegt in der Vergangenheit.");
            }
            if due - now > 366 * 86400 {
                bail!("Höchstens ein Jahr im Voraus.");
            }
            due
        } else {
            bail!("Bitte in_minutes oder at angeben.");
        };
        if alarm {
            let id = ctx.db.add_reminder(&format!("{ALARM_MARK}{text}"), due)?;
            return reminders_outcome(
                format!(
                    "Wecker {id} gestellt: {} Uhr („{text}“). Er klingelt, bis du ihn ausschaltest; James muss dafür laufen.",
                    local_stamp(due)
                ),
                ctx,
            );
        }
        let id = ctx.db.add_reminder(&text, due)?;
        reminders_outcome(
            format!(
                "Erinnerung {id} gestellt: „{text}“ am {} Uhr.",
                local_stamp(due)
            ),
            ctx,
        )
    }
}

pub struct ListReminders;

#[async_trait]
impl Tool for ListReminders {
    fn name(&self) -> &'static str {
        "list_reminders"
    }
    fn description(&self) -> &'static str {
        "Zeigt die offenen Erinnerungen mit Nummer und Zeitpunkt."
    }
    fn label(&self, _args: &Value) -> String {
        "Erinnerungen anzeigen".into()
    }
    async fn run(&self, _args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let list = ctx.db.list_reminders()?;
        if list.is_empty() {
            return reminders_outcome("Keine offenen Erinnerungen.".into(), ctx);
        }
        let mut lines = "Offene Erinnerungen:".to_string();
        for r in &list {
            lines.push_str(&format!(
                "\n[{}] {} Uhr: {}",
                r["id"],
                local_stamp(r["due"].as_i64().unwrap_or(0)),
                r["text"].as_str().unwrap_or("")
            ));
        }
        reminders_outcome(lines, ctx)
    }
}

pub struct CancelReminder;

#[async_trait]
impl Tool for CancelReminder {
    fn name(&self) -> &'static str {
        "cancel_reminder"
    }
    fn description(&self) -> &'static str {
        "Löscht eine offene Erinnerung anhand ihrer Nummer."
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "id": { "type": "integer", "description": "Nummer der Erinnerung" } }, "required": ["id"] })
    }
    fn label(&self, args: &Value) -> String {
        format!("Erinnerung {} löschen", args["id"])
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let id = args["id"].as_i64().unwrap_or(0);
        if !ctx.db.cancel_reminder(id)? {
            bail!("Diese Erinnerung gibt es nicht oder sie ist schon fällig gewesen.");
        }
        reminders_outcome(format!("Erinnerung {id} gelöscht."), ctx)
    }
}

pub struct AddRoutine;

#[async_trait]
impl Tool for AddRoutine {
    fn name(&self) -> &'static str {
        "add_routine"
    }
    fn description(&self) -> &'static str {
        "Legt eine Routine an: James führt den Auftrag regelmäßig zur Uhrzeit selbst aus und meldet das Ergebnis, etwa \
         jeden Morgen um 7 Wetter und Termine. Aktionen, die eine Freigabe brauchen, führt eine Routine nie aus."
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "prompt": { "type": "string", "description": "Auftrag, wie der Nutzer ihn sagen würde, z. B. 'Wie wird das Wetter heute?'" },
                "at": { "type": "string", "description": "Uhrzeit HH:MM" },
                "days": { "type": "string", "description": "täglich, werktags, wochenende oder Tage wie 'mo,mi,fr'" }
            },
            "required": ["prompt", "at"]
        })
    }
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn label(&self, args: &Value) -> String {
        let days = text_arg(args, "days");
        format!(
            "Routine {} um {}: {}",
            if days.is_empty() {
                "täglich".to_string()
            } else {
                days
            },
            text_arg(args, "at"),
            text_arg(args, "prompt")
        )
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let prompt = text_arg(&args, "prompt");
        if prompt.is_empty() || prompt.chars().count() > 300 || prompt.chars().any(char::is_control)
        {
            bail!("Der Auftrag muss 1 bis 300 Zeichen lang sein.");
        }
        if looks_secret(&prompt) {
            bail!("Routinen dürfen keine Passwörter oder Schlüssel enthalten.");
        }
        let mut at = text_arg(&args, "at");
        if at.len() == 4 && at.as_bytes()[1] == b':' {
            at.insert(0, '0');
        }
        let days = parse_days(&text_arg(&args, "days"))?;
        let next = next_routine_run(&at, days, unix_now())?;
        let id = ctx.db.add_routine(&prompt, &at, days, next)?;
        routines_outcome(
            format!(
                "Routine {id} angelegt: {} um {at} Uhr, zuerst am {}.",
                days_text(days),
                local_stamp(next)
            ),
            ctx,
        )
    }
}

pub struct ListRoutines;

#[async_trait]
impl Tool for ListRoutines {
    fn name(&self) -> &'static str {
        "list_routines"
    }
    fn description(&self) -> &'static str {
        "Zeigt die Routinen mit nächstem Termin und letztem Ergebnis."
    }
    fn label(&self, _args: &Value) -> String {
        "Routinen anzeigen".into()
    }
    async fn run(&self, _args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let list = routines_json(&ctx.db)?;
        if list.is_empty() {
            return routines_outcome("Keine Routinen.".into(), ctx);
        }
        let mut text = "Routinen:".to_string();
        for r in &list {
            text.push_str(&format!(
                "\n[{}] {} um {}: {}",
                r["id"],
                r["days_text"].as_str().unwrap_or(""),
                r["at"].as_str().unwrap_or(""),
                r["prompt"].as_str().unwrap_or("")
            ));
        }
        routines_outcome(text, ctx)
    }
}

pub struct DeleteRoutine;

#[async_trait]
impl Tool for DeleteRoutine {
    fn name(&self) -> &'static str {
        "delete_routine"
    }
    fn description(&self) -> &'static str {
        "Löscht eine Routine anhand ihrer Nummer."
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": { "id": { "type": "integer", "description": "Nummer der Routine" } }, "required": ["id"] })
    }
    fn label(&self, args: &Value) -> String {
        format!("Routine {} löschen", args["id"])
    }
    async fn run(&self, args: Value, ctx: &ToolCtx) -> Result<Outcome> {
        let id = args["id"].as_i64().unwrap_or(0);
        if id <= 0 || !ctx.db.delete_routine(id)? {
            bail!("Routine nicht gefunden.");
        }
        routines_outcome(format!("Routine {id} gelöscht."), ctx)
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

    fn local(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        Local
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .single()
            .unwrap()
            .timestamp()
    }

    #[test]
    fn times_days_and_next_runs_match_the_cpp_core() {
        let now = local(2026, 11, 25, 10, 0); // Mittwoch
        assert_eq!(
            parse_when("11:30", now).unwrap(),
            local(2026, 11, 25, 11, 30)
        );
        assert_eq!(parse_when("09:00", now).unwrap(), local(2026, 11, 26, 9, 0));
        assert_eq!(
            parse_when("2026-12-24 18:00", now).unwrap(),
            local(2026, 12, 24, 18, 0)
        );
        assert!(
            parse_when("25:00", now).is_err()
                && parse_when("morgen", now).is_err()
                && parse_when("2026-02-30 10:00", now).is_err()
        );
        assert_eq!(parse_days("").unwrap(), 127);
        assert_eq!(parse_days("werktags").unwrap(), 31);
        assert_eq!(parse_days("Mo, Mittwoch und Fr").unwrap(), 1 | 4 | 16);
        assert!(parse_days("blub").is_err());
        assert_eq!(days_text(1 | 4 | 16), "Mo, Mi, Fr");
        assert_eq!(days_text(96), "am Wochenende");
        assert_eq!(
            next_routine_run("07:30", 127, now).unwrap(),
            local(2026, 11, 26, 7, 30)
        );
        assert_eq!(
            next_routine_run("7:30", 96, now).unwrap(),
            local(2026, 11, 28, 7, 30)
        );
        assert_eq!(
            next_routine_run("12:00", 4, now).unwrap(),
            local(2026, 11, 25, 12, 0)
        );
        assert!(
            next_routine_run("7.30", 127, now).is_err()
                && next_routine_run("07:30", 0, now).is_err()
        );
        assert!(local_stamp(local(2026, 11, 23, 8, 30)) == "Mo. 23.11. 08:30");
        assert!(
            looks_secret("Mein Passwort ist 123")
                && looks_secret("IBAN AT61")
                && !looks_secret("Wie wird das Wetter?")
        );
    }

    #[test]
    fn reminders_and_routines_round_trip() {
        let c = ctx();
        let set = block(SetReminder.run(
            json!({ "text": " Wäsche   aufhängen ", "in_minutes": 5 }),
            &c,
        ))
        .unwrap();
        assert!(set
            .summary
            .starts_with("Erinnerung 1 gestellt: „Wäsche aufhängen“"));
        assert!(block(SetReminder.run(json!({ "text": "x", "in_minutes": 0 }), &c)).is_err());
        assert!(block(SetReminder.run(json!({ "text": "x" }), &c)).is_err());
        assert_eq!(c.db.take_due_reminders(unix_now()).unwrap().len(), 0);
        assert_eq!(c.db.take_due_reminders(unix_now() + 600).unwrap().len(), 1);
        assert_eq!(c.db.take_due_reminders(unix_now() + 600).unwrap().len(), 0);
        assert!(block(CancelReminder.run(json!({ "id": 1 }), &c)).is_err());

        assert_eq!(AddRoutine.risk(), Risk::Confirm);
        let added = block(AddRoutine.run(
            json!({ "prompt": "Wie wird das Wetter?", "at": "7:00", "days": "werktags" }),
            &c,
        ))
        .unwrap();
        assert!(added
            .summary
            .starts_with("Routine 1 angelegt: werktags um 07:00 Uhr"));
        assert!(block(AddRoutine.run(
            json!({ "prompt": "Sag mir mein Passwort", "at": "07:00" }),
            &c
        ))
        .is_err());
        let listed = block(ListRoutines.run(json!({}), &c)).unwrap();
        assert_eq!(
            listed.panel.as_ref().unwrap().2["routines"][0]["days_text"],
            "werktags"
        );
        let id = 1;
        let days = listed.panel.as_ref().unwrap().2["routines"][0]["days"]
            .as_i64()
            .unwrap();
        assert!(c
            .db
            .routine_done(
                id,
                "Wie wird das Wetter?",
                "07:00",
                days,
                unix_now(),
                unix_now() + 60,
                "Sonnig"
            )
            .unwrap());
        assert_eq!(c.db.due_routines(unix_now() + 120).unwrap().len(), 1);
        assert!(block(DeleteRoutine.run(json!({ "id": 1 }), &c)).is_ok());
        assert!(block(DeleteRoutine.run(json!({ "id": 1 }), &c)).is_err());
    }
}
