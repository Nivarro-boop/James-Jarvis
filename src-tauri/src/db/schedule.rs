//! Erinnerungen und Routinen. Gleiche Tabellen und Grenzen wie im früheren C++-Kern (native/src/db.cpp),
//! damit eine vorhandene Datenbank in beiden Versionen gilt.

use super::{now, Db};
use anyhow::{bail, Result};
use rusqlite::params;
use serde_json::{json, Value};

impl Db {
    pub fn add_reminder(&self, text: &str, due: i64) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let open: i64 =
            conn.query_row("SELECT COUNT(*) FROM reminders WHERE fired = 0", [], |r| {
                r.get(0)
            })?;
        if open >= 100 {
            bail!("Es gibt schon 100 offene Erinnerungen.");
        }
        conn.execute(
            "INSERT INTO reminders (text, due, created) VALUES (?1, ?2, ?3)",
            params![text, due, now()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_reminders(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut rows = conn.prepare(
            "SELECT id, text, due FROM reminders WHERE fired = 0 ORDER BY due, id LIMIT 100",
        )?;
        let list = rows
            .query_map([], |r| {
                Ok(json!({ "id": r.get::<_, i64>(0)?, "text": r.get::<_, String>(1)?, "due": r.get::<_, i64>(2)? }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }

    /// Fällige Erinnerungen (id, text, due); sie gelten danach als ausgelöst.
    pub fn take_due_reminders(&self, now_unix: i64) -> Result<Vec<(i64, String, i64)>> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let due = {
            let mut rows =
                tx.prepare("SELECT id, text, due FROM reminders WHERE fired = 0 AND due <= ?1 ORDER BY due, id LIMIT 20")?;
            let list = rows
                .query_map([now_unix], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<Vec<(i64, String, i64)>>>()?;
            list
        };
        for (id, _, _) in &due {
            tx.execute("UPDATE reminders SET fired = 1 WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(due)
    }

    pub fn cancel_reminder(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute("DELETE FROM reminders WHERE id = ?1 AND fired = 0", [id])? > 0)
    }

    pub fn add_routine(&self, prompt: &str, at: &str, days: i64, next_run: i64) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM routines", [], |r| r.get(0))?;
        if count >= 20 {
            bail!("Es gibt schon 20 Routinen. Bitte zuerst eine löschen.");
        }
        conn.execute(
            "INSERT INTO routines (prompt, at, days, next_run, created) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![prompt, at, days, next_run, now()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_routines(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut rows =
            conn.prepare("SELECT id, prompt, at, days, next_run, last_run, last_result FROM routines ORDER BY at, id")?;
        let list = rows
            .query_map([], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "prompt": r.get::<_, String>(1)?,
                    "at": r.get::<_, String>(2)?,
                    "days": r.get::<_, i64>(3)?,
                    "next_run": r.get::<_, i64>(4)?,
                    "last_run": r.get::<_, i64>(5)?,
                    "last_result": r.get::<_, String>(6)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }

    pub fn delete_routine(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute("DELETE FROM routines WHERE id = ?1", [id])? > 0)
    }

    /// Fällige Routinen (id, prompt, at, days); der Aufrufer setzt danach mit `routine_done` den nächsten Lauf.
    pub fn due_routines(&self, now_unix: i64) -> Result<Vec<(i64, String, String, i64)>> {
        let conn = self.conn.lock().unwrap();
        let mut rows =
            conn.prepare("SELECT id, prompt, at, days FROM routines WHERE next_run <= ?1 ORDER BY next_run, id LIMIT 5")?;
        let list = rows
            .query_map([now_unix], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }

    /// Speichert das Ergebnis nur, wenn die Routine unverändert ist (Id kann nach Löschen neu vergeben sein).
    #[allow(clippy::too_many_arguments)]
    pub fn routine_done(
        &self,
        id: i64,
        prompt: &str,
        at: &str,
        days: i64,
        ran: i64,
        next_run: i64,
        result: &str,
    ) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "UPDATE routines SET last_run = ?1, next_run = ?2, last_result = ?3 \
             WHERE id = ?4 AND prompt = ?5 AND at = ?6 AND days = ?7",
            params![ran, next_run, result, id, prompt, at, days],
        )? > 0)
    }
}

#[cfg(test)]
mod tests {
    use crate::db::Db;

    #[test]
    fn routine_done_ignores_changed_or_reused_ids() {
        let db = Db::memory().unwrap();
        let id = db.add_routine("Wetter", "07:00", 31, 0).unwrap();
        assert!(db
            .routine_done(id, "Wetter", "07:00", 31, 1, 100, "Sonnig")
            .unwrap());
        assert!(!db
            .routine_done(id, "Anderes", "07:00", 31, 1, 100, "x")
            .unwrap());
        assert!(!db
            .routine_done(id, "Wetter", "08:00", 31, 1, 100, "x")
            .unwrap());
        assert!(!db
            .routine_done(id, "Wetter", "07:00", 1, 1, 100, "x")
            .unwrap());
        assert!(db.delete_routine(id).unwrap());
        assert!(!db
            .routine_done(id, "Wetter", "07:00", 31, 1, 100, "x")
            .unwrap());
    }
}
