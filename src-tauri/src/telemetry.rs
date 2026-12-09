//! Anonyme Nutzungsstatistik für den Entwickler: nur mit Zustimmung, nur Zähler, keine Inhalte.
//!
//! James zählt je Tag, wie oft Funktionen benutzt wurden (zum Beispiel `tool:get_weather` oder `open:models`).
//! Gesprächstexte, Dateinamen, Namen, Orte oder Schlüssel kommen nie hinein: Erlaubt sind nur feste Bereiche und
//! Namen aus Kleinbuchstaben, Ziffern und Unterstrichen. Abgeschlossene Tage gehen an das in den Build eingebaute
//! Supabase-Projekt (Funktion `james_usage_report`) und werden danach lokal gelöscht. Ohne eingebautes Projekt oder
//! ohne Zustimmung zählt James nichts.

use crate::config::Settings;
use crate::db::cards::{day_text, today_number};
use crate::db::Db;
use rusqlite::params;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub const SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS usage_stats (day INTEGER NOT NULL, event TEXT NOT NULL, \
                          count INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (day, event));";

/// Zustimmung gegeben.
pub const ON: &str = "on";
/// Zustimmung abgelehnt.
pub const OFF: &str = "off";
/// Nicht gesendete Tage bleiben höchstens so lange liegen.
const KEEP_DAYS: i64 = 30;
/// Höchstens so viele verschiedene Ereignisse je Tag.
const MAX_EVENTS_PER_DAY: i64 = 300;
/// Bereiche, die die Oberfläche selbst melden darf.
pub const UI_AREAS: &[&str] = &["open", "learn", "voice", "feature"];
/// Bereiche, die nur der Rust-Kern meldet.
const CORE_AREAS: &[&str] = &[
    "start",
    "turn",
    "provider",
    "tts",
    "tool",
    "tool_error",
    "error",
];

/// Ereignis wie `start` oder `tool:get_weather`: bekannter Bereich, Name nur aus a–z, 0–9 und `_`.
pub fn valid_event(event: &str) -> bool {
    let (area, name) = match event.split_once(':') {
        Some((area, name)) => (area, Some(name)),
        None => (event, None),
    };
    let plain = |text: &str, max: usize| {
        !text.is_empty()
            && text.len() <= max
            && text
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    (UI_AREAS.contains(&area) || CORE_AREAS.contains(&area)) && name.is_none_or(|n| plain(n, 40))
}

/// Eingebautes Projekt des Entwicklers; eigene Konto-Projekte der Nutzer bekommen nie Statistik.
pub fn endpoint() -> Option<(String, String)> {
    crate::cloud::builtin_project()
}

/// Zufällige Kennung dieser Installation, nur für die Statistik.
pub fn new_install_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub struct Telemetry {
    db: Arc<Db>,
    settings: Arc<Mutex<Settings>>,
    /// Eingebaute Werkzeuge; Werkzeuge verbundener Apps werden nicht gezählt, ihre Namen wählt der Nutzer.
    tools: HashSet<&'static str>,
    http: reqwest::Client,
}

static GLOBAL: OnceLock<Arc<Telemetry>> = OnceLock::new();

/// Einmal beim Start; danach zählen [`record`] und [`tool_used`] überall im Programm.
pub fn install(telemetry: Arc<Telemetry>) {
    let _ = GLOBAL.set(telemetry);
}

/// Zählt ein Ereignis, wenn der Nutzer zugestimmt hat. Ungültige Ereignisse fallen still weg.
pub fn record(event: &str) {
    if let Some(telemetry) = GLOBAL.get() {
        telemetry.record(event);
    }
}

/// Zählt ein abgeschlossenes Werkzeug aus dem Aktivitäts-Feed.
pub fn tool_used(tool: &str, status: &str) {
    if let Some(telemetry) = GLOBAL.get() {
        if !telemetry.tools.contains(tool) {
            return;
        }
        match status {
            "done" => telemetry.record(&format!("tool:{tool}")),
            "error" => telemetry.record(&format!("tool_error:{tool}")),
            _ => {}
        }
    }
}

impl Telemetry {
    pub fn new(
        db: Arc<Db>,
        settings: Arc<Mutex<Settings>>,
        tools: Vec<&'static str>,
        http: reqwest::Client,
    ) -> Arc<Self> {
        let mut tools: HashSet<&'static str> = tools.into_iter().collect();
        tools.insert(crate::tools::FIND_TOOLS);
        Arc::new(Self {
            db,
            settings,
            tools,
            http,
        })
    }

    fn enabled(&self) -> bool {
        self.settings.lock().unwrap().telemetry == ON && endpoint().is_some()
    }

    pub fn record(&self, event: &str) {
        if self.enabled() && valid_event(event) {
            let _ = count(&self.db, today_number(), event);
        }
    }

    /// Stand für die Oberfläche: was gezählt ist und beim nächsten Senden übertragen wird.
    pub fn status(&self) -> Value {
        let settings = self.settings.lock().unwrap().clone();
        let days = pending(&self.db, i64::MAX).unwrap_or_default();
        json!({
            "available": endpoint().is_some(),
            "consent": settings.telemetry,
            "install_id": settings.telemetry_id,
            "version": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS,
            "pending": days.iter().map(|(day, counts)| json!({ "day": day_text(*day), "counts": counts })).collect::<Vec<_>>(),
        })
    }

    /// Sendet alle abgeschlossenen Tage. Liefert, wie viele Tage angenommen wurden.
    pub async fn send_pending(&self) -> Result<usize, String> {
        let (enabled, install) = {
            let settings = self.settings.lock().unwrap();
            (settings.telemetry == ON, settings.telemetry_id.clone())
        };
        let Some((url, key)) = endpoint() else {
            return Ok(0);
        };
        if !enabled || install.is_empty() {
            return Ok(0);
        }
        let today = today_number();
        prune(&self.db, today).map_err(|e| e.to_string())?;
        let mut sent = 0;
        for (day, counts) in pending(&self.db, today).map_err(|e| e.to_string())? {
            let body = report_body(&install, day, &counts);
            let response = self
                .http
                .post(format!("{url}/rest/v1/rpc/james_usage_report"))
                .header("apikey", &key)
                .bearer_auth(&key)
                .json(&body)
                .timeout(Duration::from_secs(20))
                .send()
                .await
                .map_err(|_| "Statistik: keine Verbindung.".to_string())?;
            if !response.status().is_success() {
                return Err(format!(
                    "Statistik: Der Server hat abgelehnt ({}).",
                    response.status().as_u16()
                ));
            }
            delete_day(&self.db, day).map_err(|e| e.to_string())?;
            sent += 1;
        }
        Ok(sent)
    }

    /// Bittet den Server, alles zu dieser Kennung zu löschen, und löscht die lokalen Zähler.
    pub async fn forget_remote(&self, install: &str) -> Result<(), String> {
        clear(&self.db).map_err(|e| e.to_string())?;
        let Some((url, key)) = endpoint() else {
            return Ok(());
        };
        if install.is_empty() {
            return Ok(());
        }
        let response = self
            .http
            .post(format!("{url}/rest/v1/rpc/james_usage_forget"))
            .header("apikey", &key)
            .bearer_auth(&key)
            .json(&json!({ "p_install": install }))
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|_| {
                "Keine Verbindung zum Statistik-Server. Bitte später erneut versuchen.".to_string()
            })?;
        if !response.status().is_success() {
            return Err(format!(
                "Der Statistik-Server hat das Löschen abgelehnt ({}).",
                response.status().as_u16()
            ));
        }
        Ok(())
    }

    pub fn clear_local(&self) {
        let _ = clear(&self.db);
    }

    /// Hintergrund: kurz nach dem Start und danach alle sechs Stunden senden.
    pub async fn run(self: Arc<Self>) {
        tokio::time::sleep(Duration::from_secs(120)).await;
        loop {
            if self.enabled() {
                let _ = self.send_pending().await;
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    }
}

/// Inhalt einer Meldung an `james_usage_report`.
fn report_body(install: &str, day: i64, counts: &Map<String, Value>) -> Value {
    json!({
        "p_install": install,
        "p_day": day_text(day),
        "p_version": env!("CARGO_PKG_VERSION"),
        "p_os": std::env::consts::OS,
        "p_counts": counts,
    })
}

fn count(db: &Db, day: i64, event: &str) -> rusqlite::Result<()> {
    let conn = db.conn.lock().unwrap();
    let known: i64 = conn.query_row(
        "SELECT COUNT(*) FROM usage_stats WHERE day = ?1",
        [day],
        |r| r.get(0),
    )?;
    if known >= MAX_EVENTS_PER_DAY {
        conn.execute(
            "UPDATE usage_stats SET count = count + 1 WHERE day = ?1 AND event = ?2",
            params![day, event],
        )?;
        return Ok(());
    }
    conn.execute(
        "INSERT INTO usage_stats (day, event, count) VALUES (?1, ?2, 1) \
         ON CONFLICT(day, event) DO UPDATE SET count = count + 1",
        params![day, event],
    )?;
    Ok(())
}

/// Gezählte Tage vor `before`, ältester zuerst.
fn pending(db: &Db, before: i64) -> rusqlite::Result<Vec<(i64, Map<String, Value>)>> {
    let conn = db.conn.lock().unwrap();
    let mut rows = conn
        .prepare("SELECT day, event, count FROM usage_stats WHERE day < ?1 ORDER BY day, event")?;
    let list = rows
        .query_map([before], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut days: BTreeMap<i64, Map<String, Value>> = BTreeMap::new();
    for (day, event, count) in list {
        days.entry(day).or_default().insert(event, json!(count));
    }
    Ok(days.into_iter().collect())
}

fn delete_day(db: &Db, day: i64) -> rusqlite::Result<()> {
    db.conn
        .lock()
        .unwrap()
        .execute("DELETE FROM usage_stats WHERE day = ?1", [day])?;
    Ok(())
}

fn prune(db: &Db, today: i64) -> rusqlite::Result<()> {
    db.conn.lock().unwrap().execute(
        "DELETE FROM usage_stats WHERE day < ?1",
        [today - KEEP_DAYS],
    )?;
    Ok(())
}

fn clear(db: &Db) -> rusqlite::Result<()> {
    db.conn
        .lock()
        .unwrap()
        .execute("DELETE FROM usage_stats", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fixed_areas_and_plain_names_count() {
        for good in [
            "start",
            "turn",
            "tool:get_weather",
            "open:models",
            "learn:quiz_done",
            "provider:local",
        ] {
            assert!(valid_event(good), "{good}");
        }
        for bad in [
            "",
            "tool:",
            "Open:models",
            "open:Models",
            "open:max mustermann",
            "open:c:\\users",
            "secret:abc",
            "open:a:b",
            "learn:ä",
            &format!("open:{}", "x".repeat(41)),
        ] {
            assert!(!valid_event(bad), "{bad}");
        }
    }

    #[test]
    fn counts_group_by_day_and_send_only_finished_days() {
        let db = Db::memory().unwrap();
        count(&db, 10, "start").unwrap();
        count(&db, 10, "start").unwrap();
        count(&db, 10, "tool:clock").unwrap();
        count(&db, 11, "turn").unwrap();
        let days = pending(&db, 11).unwrap();
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].0, 10);
        assert_eq!(days[0].1["start"], 2);
        assert_eq!(days[0].1["tool:clock"], 1);
        assert_eq!(pending(&db, i64::MAX).unwrap().len(), 2);
        let body = report_body("id-1", 10, &days[0].1);
        assert_eq!(body["p_day"], "1970-01-11");
        assert_eq!(body["p_counts"]["start"], 2);
        assert_eq!(body["p_install"], "id-1");
        delete_day(&db, 10).unwrap();
        assert!(pending(&db, 11).unwrap().is_empty());
        prune(&db, 11 + KEEP_DAYS + 1).unwrap();
        assert!(pending(&db, i64::MAX).unwrap().is_empty());
    }

    #[test]
    fn many_distinct_events_are_capped_per_day() {
        let db = Db::memory().unwrap();
        for i in 0..MAX_EVENTS_PER_DAY + 5 {
            count(&db, 1, &format!("tool:t{i}")).unwrap();
        }
        count(&db, 1, "tool:t0").unwrap();
        let days = pending(&db, 2).unwrap();
        assert_eq!(days[0].1.len() as i64, MAX_EVENTS_PER_DAY);
        assert_eq!(days[0].1["tool:t0"], 2);
        clear(&db).unwrap();
        assert!(pending(&db, i64::MAX).unwrap().is_empty());
    }

    #[test]
    fn nothing_counts_without_consent() {
        let db = Arc::new(Db::memory().unwrap());
        let settings = Arc::new(Mutex::new(Settings::default()));
        let telemetry = Telemetry::new(
            db.clone(),
            settings.clone(),
            vec!["clock"],
            reqwest::Client::new(),
        );
        telemetry.record("start");
        assert!(pending(&db, i64::MAX).unwrap().is_empty());
        assert_eq!(telemetry.status()["consent"], "");
    }
}
