//! Gelernte Fähigkeiten und die Suche in früheren Gesprächen. Gleiche Tabelle und Regeln wie im früheren C++-Kern.

use super::{now, Db};
use anyhow::{bail, Result};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

impl Db {
    /// Legt eine Fähigkeit an oder verbessert die gleichnamige. Liefert (id, neu angelegt).
    pub fn upsert_skill(
        &self,
        name: &str,
        use_when: &str,
        steps: &str,
        source: &str,
    ) -> Result<(i64, bool)> {
        let conn = self.conn.lock().unwrap();
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM skills WHERE name = ?1 COLLATE NOCASE",
                [name],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            conn.execute(
                "UPDATE skills SET name = ?1, use_when = ?2, steps = ?3, updated = ?4 WHERE id = ?5",
                params![name, use_when, steps, now(), id],
            )?;
            return Ok((id, false));
        }
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))?;
        if count >= 200 {
            bail!("Es gibt schon 200 Fähigkeiten. Bitte zuerst alte löschen.");
        }
        let created = now();
        conn.execute(
            "INSERT INTO skills (name, use_when, steps, source, created, updated) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![name, use_when, steps, source, created],
        )?;
        Ok((conn.last_insert_rowid(), true))
    }

    pub fn list_skills(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut rows = conn.prepare(
            "SELECT id, name, use_when, steps, uses, source, updated FROM skills ORDER BY uses DESC, updated DESC, id DESC LIMIT 200",
        )?;
        let list = rows
            .query_map([], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "use_when": r.get::<_, String>(2)?,
                    "steps": r.get::<_, String>(3)?, "uses": r.get::<_, i64>(4)?, "source": r.get::<_, String>(5)?,
                    "updated": r.get::<_, String>(6)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }

    /// Lädt eine Fähigkeit und zählt die Nutzung mit.
    pub fn use_skill(&self, name: &str) -> Result<Option<Value>> {
        let conn = self.conn.lock().unwrap();
        let skill = conn
            .query_row(
                "SELECT id, name, use_when, steps, uses FROM skills WHERE name = ?1 COLLATE NOCASE",
                [name],
                |r| {
                    Ok(json!({
                        "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "use_when": r.get::<_, String>(2)?,
                        "steps": r.get::<_, String>(3)?, "uses": r.get::<_, i64>(4)? + 1
                    }))
                },
            )
            .optional()?;
        if let Some(skill) = &skill {
            conn.execute(
                "UPDATE skills SET uses = uses + 1 WHERE id = ?1",
                [skill["id"].as_i64()],
            )?;
        }
        Ok(skill)
    }

    pub fn delete_skill(&self, id: i64) -> Result<bool> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        super::sync::mark_deleted(&tx, "skills", id)?;
        let deleted = tx.execute("DELETE FROM skills WHERE id = ?1", [id])? > 0;
        tx.commit()?;
        Ok(deleted)
    }

    /// Nachrichten früherer Gespräche, die alle Wörter enthalten, neueste zuerst.
    pub fn search_messages(&self, words: &[String], limit: i64) -> Result<Vec<Value>> {
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().unwrap();
        let mut sql =
            "SELECT m.conversation_id, c.title, m.role, m.text, m.created FROM messages m \
                       JOIN conversations c ON c.id = m.conversation_id WHERE 1"
                .to_string();
        for i in 0..words.len() {
            sql.push_str(&format!(" AND m.text LIKE ?{} ESCAPE '!'", i + 1));
        }
        sql.push_str(&format!(" ORDER BY m.id DESC LIMIT ?{}", words.len() + 1));
        let mut values: Vec<Box<dyn rusqlite::ToSql>> = words
            .iter()
            .map(|word| {
                let escaped: String = word
                    .chars()
                    .flat_map(|c| {
                        if matches!(c, '%' | '_' | '!') {
                            vec!['!', c]
                        } else {
                            vec![c]
                        }
                    })
                    .collect();
                Box::new(format!("%{escaped}%")) as Box<dyn rusqlite::ToSql>
            })
            .collect();
        values.push(Box::new(limit));
        let mut rows = conn.prepare(&sql)?;
        let list = rows
            .query_map(rusqlite::params_from_iter(values.iter()), |r| {
                Ok(json!({
                    "conversation": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "role": r.get::<_, String>(2)?,
                    "text": r.get::<_, String>(3)?, "created": r.get::<_, String>(4)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }
}
