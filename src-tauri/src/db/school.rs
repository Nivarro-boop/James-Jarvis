//! Schulplaner: Hausaufgaben und Prüfungen mit Fach und Termin.

use super::{now, Db};
use anyhow::{bail, Result};
use rusqlite::params;
use serde_json::{json, Value};

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS school (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, subject TEXT NOT NULL, text TEXT NOT NULL, due TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0, created TEXT NOT NULL);
";

/// Höchstens so viele offene Einträge.
const MAX_OPEN: i64 = 300;

impl Db {
    /// Legt eine Hausaufgabe (`homework`) oder Prüfung (`exam`) an. `due` ist „JJJJ-MM-TT“.
    pub fn school_add(&self, kind: &str, subject: &str, text: &str, due: &str) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let open: i64 = conn.query_row("SELECT COUNT(*) FROM school WHERE done = 0", [], |r| {
            r.get(0)
        })?;
        if open >= MAX_OPEN {
            bail!("Der Schulplaner ist voll ({MAX_OPEN} offene Einträge).");
        }
        conn.execute(
            "INSERT INTO school (kind, subject, text, due, created) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![kind, subject, text, due, now()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Hakt einen Eintrag ab oder öffnet ihn wieder.
    pub fn school_done(&self, id: i64, done: bool) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "UPDATE school SET done = ?2 WHERE id = ?1",
            params![id, done as i64],
        )? > 0)
    }

    pub fn school_remove(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute("DELETE FROM school WHERE id = ?1", [id])? > 0)
    }

    /// Offene Einträge nach Termin, dazu erledigte der letzten Woche. `today` ist „JJJJ-MM-TT“.
    /// Erledigte, deren Termin über 30 Tage zurückliegt, räumt die Liste dabei weg.
    pub fn school_list(&self, today: &str) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM school WHERE done = 1 AND due < date(?1, '-30 days')",
            [today],
        )?;
        let mut rows = conn.prepare(
            "SELECT id, kind, subject, text, due, done, created FROM school
             WHERE done = 0 OR due >= date(?1, '-7 days')
             ORDER BY done, due, id LIMIT 300",
        )?;
        let list = rows
            .query_map([today], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "kind": r.get::<_, String>(1)?,
                    "subject": r.get::<_, String>(2)?,
                    "text": r.get::<_, String>(3)?,
                    "due": r.get::<_, String>(4)?,
                    "done": r.get::<_, i64>(5)? != 0,
                    "created": r.get::<_, String>(6)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planner_keeps_open_items_and_tidies_old_ones() {
        let db = Db::memory().unwrap();
        let a = db
            .school_add("exam", "Mathe", "Brüche", "2026-12-18")
            .unwrap();
        let b = db
            .school_add("homework", "Deutsch", "Aufsatz", "2026-12-14")
            .unwrap();
        let old = db
            .school_add("homework", "Englisch", "Vokabeln", "2026-10-01")
            .unwrap();
        db.school_done(old, true).unwrap();
        let list = db.school_list("2026-12-12").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["id"], b);
        assert_eq!(list[1]["id"], a);
        assert!(db.school_done(a, true).unwrap());
        assert_eq!(db.school_list("2026-12-12").unwrap()[1]["done"], true);
        assert!(db.school_remove(b).unwrap());
        assert!(!db.school_remove(b).unwrap());
    }
}
