//! Gesprächsgedächtnis: Zu jedem Gespräch eine kurze Zusammenfassung, damit James im
//! nächsten Gespräch noch weiß, worüber zuletzt gesprochen wurde. Bleibt auf diesem PC.

use super::{now, Db};
use anyhow::Result;
use rusqlite::params;
use serde_json::{json, Value};

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS episodes (id INTEGER PRIMARY KEY, session TEXT NOT NULL UNIQUE, summary TEXT NOT NULL, created TEXT NOT NULL, updated TEXT NOT NULL, stamp INTEGER NOT NULL);
";

/// Schlüssel der Zusammenfassung zu einem gespeicherten Gespräch.
pub fn episode_key(conversation: i64) -> String {
    format!("c{conversation}")
}

/// So viele Gespräche merkt sich James; ältere fallen weg.
pub const MAX_EPISODES: i64 = 60;

/// Eine gemerkte Gesprächszusammenfassung.
#[derive(Clone, Debug, PartialEq)]
pub struct Episode {
    pub id: i64,
    pub updated: String,
    pub summary: String,
}

impl Db {
    /// Legt die Zusammenfassung eines Gesprächs an oder ersetzt sie.
    pub fn save_episode(&self, session: &str, summary: &str) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let stamp = now();
        // Laufende Nummer statt Uhrzeit: Mehrere Antworten in einer Minute bleiben geordnet.
        let next: i64 = tx.query_row(
            "SELECT COALESCE(MAX(stamp), 0) + 1 FROM episodes",
            [],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO episodes (session, summary, created, updated, stamp) VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT(session) DO UPDATE SET summary = excluded.summary, updated = excluded.updated, stamp = excluded.stamp",
            params![session, summary, stamp, next],
        )?;
        tx.execute(
            "DELETE FROM episodes WHERE id IN (SELECT id FROM episodes ORDER BY stamp DESC LIMIT -1 OFFSET ?1)",
            params![MAX_EPISODES],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Die neuesten Gespräche außer dem laufenden, neueste zuerst.
    pub fn recent_episodes(&self, except_session: &str, limit: usize) -> Result<Vec<Episode>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, updated, summary FROM episodes WHERE session != ?1 ORDER BY stamp DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![except_session, limit as i64], |r| {
            Ok(Episode {
                id: r.get(0)?,
                updated: r.get(1)?,
                summary: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Alle gemerkten Gespräche für die Oberfläche, neueste zuerst.
    pub fn episode_entries(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt =
            conn.prepare("SELECT id, updated, summary FROM episodes ORDER BY stamp DESC")?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "updated": r.get::<_, String>(1)?,
                "summary": r.get::<_, String>(2)?,
            }))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn delete_episode(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute("DELETE FROM episodes WHERE id = ?1", params![id])? > 0)
    }

    /// Vergisst alle Gespräche. Liefert, wie viele es waren.
    pub fn clear_episodes(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute("DELETE FROM episodes", [])?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episodes_are_replaced_per_session_and_ordered_newest_first() {
        let db = Db::memory().unwrap();
        db.save_episode("a", "Erstes").unwrap();
        db.save_episode("b", "Zweites").unwrap();
        db.save_episode("a", "Erstes, länger").unwrap();
        let all = db.episode_entries().unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0]["summary"], "Erstes, länger");
        let others = db.recent_episodes("a", 5).unwrap();
        assert_eq!(others.len(), 1);
        assert_eq!(others[0].summary, "Zweites");
        assert!(db.delete_episode(others[0].id).unwrap());
        assert_eq!(db.clear_episodes().unwrap(), 1);
        assert!(db.episode_entries().unwrap().is_empty());
    }

    #[test]
    fn deleting_a_conversation_forgets_its_summary() {
        let db = Db::memory().unwrap();
        let id = db.save_exchange(None, "Hallo", "Servus").unwrap();
        db.save_episode(&episode_key(id), "- Du: Hallo — James: Servus")
            .unwrap();
        db.save_episode("c999", "Anderes").unwrap();
        assert!(db.delete_conversation(id).unwrap());
        let left = db.episode_entries().unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0]["summary"], "Anderes");
    }

    #[test]
    fn only_the_newest_episodes_are_kept() {
        let db = Db::memory().unwrap();
        for i in 0..(MAX_EPISODES + 5) {
            db.save_episode(&format!("s{i}"), &format!("Gespräch {i}"))
                .unwrap();
        }
        let all = db.episode_entries().unwrap();
        assert_eq!(all.len() as i64, MAX_EPISODES);
        assert_eq!(all[0]["summary"], format!("Gespräch {}", MAX_EPISODES + 4));
    }
}
