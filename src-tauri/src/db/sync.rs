//! Abgleich mit dem Konto: Änderungsmarken, Löschmarken und das Übernehmen fremder Stände.
//!
//! Jede lokale Änderung setzt per Trigger `changed` (Millisekunden seit 1970) und `dirty`.
//! Beim Abgleich gewinnt je Eintrag der neuere Stand. Löschen durch den Nutzer hinterlässt
//! eine Löschmarke, damit andere Geräte den Eintrag ebenfalls entfernen. Ältere Gespräche,
//! die nur wegen der Höchstzahl wegfallen, bleiben im Konto.

use super::{conversation_title, now, Db, CONVERSATION_ORDER, MAX_CONVERSATIONS};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

/// Arten im Konto, ihre lokale Tabelle und die Spalten, deren Änderung hochgeladen wird.
pub const KINDS: &[(&str, &str, &str)] = &[
    ("conversation", "conversations", "title, updated"),
    ("memory", "memory", "fact"),
    ("note", "notes", "text"),
    ("task", "tasks", "text, done"),
    ("skill", "skills", "name, use_when, steps"),
];

const NOW_MS: &str = "CAST((julianday('now') - 2440587.5) * 86400000.0 AS INTEGER)";
/// Ein Gespräch im Konto bleibt unter dieser Größe; älteste Nachrichten entfallen dort zuerst.
const MAX_CONVERSATION_BYTES: usize = 4 * 1024 * 1024;
const MAX_MESSAGES: usize = 2000;
const MAX_MESSAGE_CHARS: usize = 400_000;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS cloud_deleted (kind TEXT NOT NULL, cloud_id TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (kind, cloud_id));
CREATE TABLE IF NOT EXISTS cloud_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

/// Ein Eintrag, wie er im Konto liegt.
#[derive(Debug, Clone, PartialEq)]
pub struct CloudRecord {
    pub kind: String,
    pub id: String,
    pub changed: i64,
    pub deleted: bool,
    pub data: Value,
}

impl CloudRecord {
    /// Zeile aus dem Konto; None bei unbekannter Art oder ungültigen Feldern.
    pub fn from_remote(row: &Value) -> Option<Self> {
        let kind = row["kind"].as_str()?;
        let id = row["id"].as_str()?;
        if !(kind == "settings" || KINDS.iter().any(|(k, _, _)| *k == kind)) || !valid_id(id) {
            return None;
        }
        Some(Self {
            kind: kind.to_string(),
            id: id.to_string(),
            changed: row["changed"].as_i64().filter(|c| *c > 0)?,
            deleted: row["deleted"].as_bool().unwrap_or(false),
            data: if row["data"].is_object() {
                row["data"].clone()
            } else {
                json!({})
            },
        })
    }

    /// Zeile für das Konto (ohne Benutzer-ID).
    pub fn to_remote(&self) -> Value {
        json!({ "kind": self.kind, "id": self.id, "changed": self.changed,
                "deleted": self.deleted, "data": self.data })
    }
}

fn valid_id(id: &str) -> bool {
    (1..=80).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn table_of(kind: &str) -> Option<&'static str> {
    KINDS
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map(|(_, table, _)| *table)
}

fn random_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Gleiche Fakten und gleichnamige Fähigkeiten bekommen auf jedem Gerät dieselbe Kennung.
fn stable_id(kind: &str, key: &str) -> String {
    let key = key
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let digest = Sha256::digest(format!("{kind}:{key}").as_bytes());
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// Ergänzt Spalten, Indizes und Trigger; mehrfach aufrufbar.
pub(super) fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA)?;
    for (_, table, columns) in KINDS {
        let present: bool = conn.query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('{table}') WHERE name='cloud_id')"
            ),
            [],
            |row| row.get(0),
        )?;
        if !present {
            conn.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN cloud_id TEXT;
                 ALTER TABLE {table} ADD COLUMN changed INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE {table} ADD COLUMN dirty INTEGER NOT NULL DEFAULT 1;
                 UPDATE {table} SET changed = {NOW_MS};"
            ))?;
        }
        conn.execute_batch(&format!(
            "CREATE UNIQUE INDEX IF NOT EXISTS {table}_cloud ON {table} (cloud_id);
             CREATE INDEX IF NOT EXISTS {table}_dirty ON {table} (dirty) WHERE dirty = 1;
             CREATE TRIGGER IF NOT EXISTS {table}_sync_insert AFTER INSERT ON {table} WHEN NEW.changed = 0
             BEGIN UPDATE {table} SET changed = {NOW_MS}, dirty = 1 WHERE id = NEW.id; END;
             CREATE TRIGGER IF NOT EXISTS {table}_sync_update AFTER UPDATE OF {columns} ON {table}
             WHEN NEW.changed = OLD.changed
             BEGIN UPDATE {table} SET changed = MAX(OLD.changed + 1, {NOW_MS}), dirty = 1 WHERE id = NEW.id; END;"
        ))?;
    }
    Ok(())
}

/// Merkt das Löschen eines abgeglichenen Eintrags für andere Geräte vor.
pub(super) fn mark_deleted(tx: &Connection, table: &str, id: i64) -> Result<()> {
    let Some((kind, _, _)) = KINDS.iter().find(|(_, t, _)| *t == table) else {
        return Ok(());
    };
    let row: Option<(Option<String>, i64)> = tx
        .query_row(
            &format!("SELECT cloud_id, changed FROM {table} WHERE id = ?1"),
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    // Das Löschen muss neuer sein als der letzte Stand, sonst verwerfen andere Geräte es.
    if let Some((Some(cloud_id), changed)) = row {
        tx.execute(
            &format!("INSERT OR REPLACE INTO cloud_deleted (kind, cloud_id, at) VALUES (?1, ?2, MAX({NOW_MS}, ?3))"),
            params![kind, cloud_id, changed + 1],
        )?;
    }
    Ok(())
}

/// Zeichenfolge aus den Daten, höchstens `max` Zeichen; Nullzeichen fallen weg.
fn text(data: &Value, key: &str, max: usize) -> Option<String> {
    let value = data[key].as_str()?;
    (value.chars().count() <= max).then(|| value.replace('\0', ""))
}

/// Zeitstempel wie lokal üblich (`YYYY-MM-DD HH:MM`), sonst jetzt.
fn stamp(data: &Value, key: &str) -> String {
    data[key]
        .as_str()
        .filter(|s| {
            s.len() == 16
                && s.char_indices().all(|(i, c)| match i {
                    4 | 7 => c == '-',
                    10 => c == ' ',
                    13 => c == ':',
                    _ => c.is_ascii_digit(),
                })
        })
        .map(String::from)
        .unwrap_or_else(now)
}

/// Gesprächszeilen aus den Daten: nur Nutzer und James, höchstens 2000.
fn messages_of(data: &Value) -> Vec<(String, String, String)> {
    data["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let role = m["role"]
                .as_str()
                .filter(|r| *r == "user" || *r == "assistant")?;
            Some((
                role.to_string(),
                text(m, "text", MAX_MESSAGE_CHARS)?,
                stamp(m, "created"),
            ))
        })
        .take(MAX_MESSAGES)
        .collect()
}

impl Db {
    pub fn cloud_state(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .query_row("SELECT value FROM cloud_state WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_cloud_state(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO cloud_state (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Verknüpft diesen PC mit einem Konto. Bei einem anderen Konto als zuletzt wird alles neu
    /// abgeglichen: Die Daten dieses PCs kommen in das neue Konto.
    pub fn cloud_link_account(&self, account: &str) -> Result<bool> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let previous: Option<String> = tx
            .query_row(
                "SELECT value FROM cloud_state WHERE key = 'account'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if previous.as_deref() == Some(account) {
            return Ok(false);
        }
        for (_, table, _) in KINDS {
            tx.execute(&format!("UPDATE {table} SET dirty = 1"), [])?;
        }
        tx.execute(
            "DELETE FROM cloud_state WHERE key IN ('cursor', 'settings_pushed')",
            [],
        )?;
        tx.execute(
            "INSERT INTO cloud_state (key, value) VALUES ('account', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [account],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Gibt Einträgen ohne Kennung eine: zufällig, für Fakten und Fähigkeiten aus dem Inhalt.
    pub fn cloud_assign_ids(&self) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        for (kind, table, _) in KINDS {
            let key = match *kind {
                "memory" => "fact",
                "skill" => "name",
                _ => "''",
            };
            let rows: Vec<(i64, String)> = {
                let mut stmt = tx.prepare(&format!(
                    "SELECT id, {key} FROM {table} WHERE cloud_id IS NULL"
                ))?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for (id, content) in rows {
                let mut cloud_id = if key == "''" {
                    random_id()
                } else {
                    stable_id(kind, &content)
                };
                let taken: bool = tx.query_row(
                    &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE cloud_id = ?1)"),
                    [&cloud_id],
                    |r| r.get(0),
                )?;
                if taken {
                    cloud_id = random_id();
                }
                tx.execute(
                    &format!("UPDATE {table} SET cloud_id = ?1 WHERE id = ?2"),
                    params![cloud_id, id],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Lokale Änderungen und Löschmarken, die noch ins Konto müssen (höchstens `limit`).
    pub fn cloud_pending(&self, limit: usize) -> Result<Vec<CloudRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut records = Vec::new();
        {
            let mut stmt =
                conn.prepare("SELECT kind, cloud_id, at FROM cloud_deleted ORDER BY at LIMIT ?1")?;
            let rows = stmt.query_map([limit as i64], |r| {
                Ok(CloudRecord {
                    kind: r.get(0)?,
                    id: r.get(1)?,
                    changed: r.get(2)?,
                    deleted: true,
                    data: json!({}),
                })
            })?;
            records.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        for (kind, table, _) in KINDS {
            let left = limit.saturating_sub(records.len());
            if left == 0 {
                break;
            }
            let rows: Vec<(i64, String, i64)> = {
                let mut stmt = conn.prepare(&format!(
                    "SELECT id, cloud_id, changed FROM {table} WHERE dirty = 1 AND cloud_id IS NOT NULL ORDER BY changed LIMIT ?1"
                ))?;
                let rows =
                    stmt.query_map([left as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for (id, cloud_id, changed) in rows {
                let data = record_data(&conn, kind, id)?;
                records.push(CloudRecord {
                    kind: kind.to_string(),
                    id: cloud_id,
                    changed,
                    deleted: false,
                    data,
                });
            }
        }
        Ok(records)
    }

    /// Nach dem Hochladen: Einträge gelten als abgeglichen, wenn sie sich seitdem nicht geändert haben.
    pub fn cloud_mark_pushed(&self, records: &[CloudRecord]) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        for record in records {
            if record.deleted {
                tx.execute(
                    "DELETE FROM cloud_deleted WHERE kind = ?1 AND cloud_id = ?2 AND at = ?3",
                    params![record.kind, record.id, record.changed],
                )?;
            } else if let Some(table) = table_of(&record.kind) {
                tx.execute(
                    &format!("UPDATE {table} SET dirty = 0 WHERE cloud_id = ?1 AND changed = ?2"),
                    params![record.id, record.changed],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Übernimmt einen Stand aus dem Konto, wenn er neuer ist als der lokale. `keep` ist das gerade
    /// offene Gespräch: Es bleibt unverändert und wird stattdessen erneut hochgeladen.
    /// Liefert true, wenn sich lokal etwas geändert hat.
    pub fn cloud_apply(&self, record: &CloudRecord, keep: Option<i64>) -> Result<bool> {
        let Some(table) = table_of(&record.kind) else {
            return Ok(false);
        };
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let local: Option<(i64, i64)> = tx
            .query_row(
                &format!("SELECT id, changed FROM {table} WHERE cloud_id = ?1"),
                [&record.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((_, changed)) = local {
            if record.changed <= changed {
                return Ok(false);
            }
        }
        if let (Some((id, _)), true) = (local, record.kind == "conversation") {
            if keep == Some(id) {
                // Das offene Gespräch gewinnt; der neue Stand geht beim nächsten Senden hoch.
                tx.execute(
                    "UPDATE conversations SET changed = ?1, dirty = 1 WHERE id = ?2",
                    params![record.changed + 1, id],
                )?;
                tx.commit()?;
                return Ok(false);
            }
        }
        let applied = if record.deleted {
            match local {
                Some((id, _)) => {
                    if record.kind == "conversation" {
                        tx.execute("DELETE FROM messages WHERE conversation_id = ?1", [id])?;
                    }
                    tx.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id])?;
                    true
                }
                None => false,
            }
        } else {
            apply_record(&tx, record, local.map(|(id, _)| id))?
        };
        tx.commit()?;
        Ok(applied)
    }

    /// Hält die Höchstzahl gespeicherter Gespräche ein, ohne im Konto etwas zu löschen.
    pub fn cloud_prune_conversations(&self, keep: Option<i64>) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let obsolete: Vec<i64> = {
            let mut stmt = tx.prepare(&format!(
                "SELECT id FROM conversations ORDER BY {CONVERSATION_ORDER} LIMIT -1 OFFSET ?1"
            ))?;
            let rows = stmt.query_map([MAX_CONVERSATIONS], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for id in obsolete.into_iter().filter(|id| Some(*id) != keep) {
            tx.execute("DELETE FROM messages WHERE conversation_id = ?1", [id])?;
            tx.execute("DELETE FROM conversations WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Anzahl gespeicherter Einträge je Art und offene Änderungen für die Kontoanzeige.
    pub fn cloud_counts(&self) -> Result<(Value, i64)> {
        let conn = self.conn.lock().unwrap();
        let mut counts = Map::new();
        let mut pending: i64 =
            conn.query_row("SELECT COUNT(*) FROM cloud_deleted", [], |r| r.get(0))?;
        for (kind, table, _) in KINDS {
            let (all, dirty): (i64, i64) = conn.query_row(
                &format!("SELECT COUNT(*), COALESCE(SUM(dirty), 0) FROM {table}"),
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            counts.insert(kind.to_string(), json!(all));
            pending += dirty;
        }
        Ok((Value::Object(counts), pending))
    }
}

/// Inhalt eines lokalen Eintrags, wie er ins Konto geht.
fn record_data(conn: &Connection, kind: &str, id: i64) -> Result<Value> {
    Ok(match kind {
        "conversation" => {
            let (title, created, updated): (String, String, String) = conn.query_row(
                "SELECT title, created, updated FROM conversations WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            let mut stmt = conn.prepare(
                "SELECT role, text, created FROM messages WHERE conversation_id = ?1 ORDER BY id ASC",
            )?;
            let rows = stmt.query_map([id], |r| {
                Ok(json!({"role": r.get::<_, String>(0)?, "text": r.get::<_, String>(1)?, "created": r.get::<_, String>(2)?}))
            })?;
            let mut messages = rows.collect::<rusqlite::Result<Vec<_>>>()?;
            if messages.len() > MAX_MESSAGES {
                messages.drain(..messages.len() - MAX_MESSAGES);
            }
            // Sehr lange Gespräche: Im Konto bleiben die neuesten Nachrichten.
            let mut size: usize = messages.iter().map(|m| m.to_string().len()).sum();
            while size > MAX_CONVERSATION_BYTES && messages.len() > 1 {
                size -= messages.remove(0).to_string().len();
            }
            json!({"title": title, "created": created, "updated": updated, "messages": messages})
        }
        "memory" => conn.query_row(
            "SELECT fact, created FROM memory WHERE id = ?1",
            [id],
            |r| Ok(json!({"fact": r.get::<_, String>(0)?, "created": r.get::<_, String>(1)?})),
        )?,
        "note" => conn.query_row("SELECT text, created FROM notes WHERE id = ?1", [id], |r| {
            Ok(json!({"text": r.get::<_, String>(0)?, "created": r.get::<_, String>(1)?}))
        })?,
        "task" => conn.query_row(
            "SELECT text, done, created FROM tasks WHERE id = ?1",
            [id],
            |r| {
                Ok(
                    json!({"text": r.get::<_, String>(0)?, "done": r.get::<_, i64>(1)? != 0,
                          "created": r.get::<_, String>(2)?}),
                )
            },
        )?,
        "skill" => conn.query_row(
            "SELECT name, use_when, steps, source, created, updated FROM skills WHERE id = ?1",
            [id],
            |r| {
                Ok(
                    json!({"name": r.get::<_, String>(0)?, "use_when": r.get::<_, String>(1)?,
                          "steps": r.get::<_, String>(2)?, "source": r.get::<_, String>(3)?,
                          "created": r.get::<_, String>(4)?, "updated": r.get::<_, String>(5)?}),
                )
            },
        )?,
        _ => json!({}),
    })
}

/// Schreibt einen neueren Stand aus dem Konto; `local` ist die lokale Zeile, falls es sie gibt.
/// Ungültige Daten bleiben unbeachtet (false).
fn apply_record(tx: &Transaction<'_>, record: &CloudRecord, local: Option<i64>) -> Result<bool> {
    let data = &record.data;
    let (cloud_id, changed) = (&record.id, record.changed);
    match record.kind.as_str() {
        "conversation" => {
            let messages = messages_of(data);
            let title = text(data, "title", 200)
                .map(|t| conversation_title(&t))
                .filter(|t| !t.is_empty())
                .or_else(|| messages.first().map(|m| conversation_title(&m.1)))
                .unwrap_or_else(|| "Gespräch".into());
            let (created, updated) = (stamp(data, "created"), stamp(data, "updated"));
            let id = match local {
                Some(id) => {
                    tx.execute(
                        "UPDATE conversations SET title = ?1, created = ?2, updated = ?3, changed = ?4, dirty = 0 WHERE id = ?5",
                        params![title, created, updated, changed, id],
                    )?;
                    tx.execute("DELETE FROM messages WHERE conversation_id = ?1", [id])?;
                    id
                }
                None => {
                    tx.execute(
                        "INSERT INTO conversations (title, created, updated, cloud_id, changed, dirty) VALUES (?1, ?2, ?3, ?4, ?5, 0)",
                        params![title, created, updated, cloud_id, changed],
                    )?;
                    tx.last_insert_rowid()
                }
            };
            let mut insert = tx.prepare(
                "INSERT INTO messages (conversation_id, role, text, created) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (role, text, created) in &messages {
                insert.execute(params![id, role, text, created])?;
            }
        }
        "memory" => {
            let Ok(fact) = crate::memory::clean_fact(data["fact"].as_str().unwrap_or("")) else {
                return Ok(false);
            };
            let created = stamp(data, "created");
            match local {
                Some(id) => tx.execute(
                    "UPDATE memory SET fact = ?1, changed = ?2, dirty = 0 WHERE id = ?3",
                    params![fact, changed, id],
                )?,
                None => tx.execute(
                    "INSERT INTO memory (fact, created, cloud_id, changed, dirty) VALUES (?1, ?2, ?3, ?4, 0)",
                    params![fact, created, cloud_id, changed],
                )?,
            };
        }
        "note" | "task" => {
            let Some(body) = text(data, "text", 10_000).filter(|t| !t.trim().is_empty()) else {
                return Ok(false);
            };
            let created = stamp(data, "created");
            let done = data["done"].as_bool().unwrap_or(false) as i64;
            match (record.kind.as_str(), local) {
                ("note", Some(id)) => tx.execute(
                    "UPDATE notes SET text = ?1, changed = ?2, dirty = 0 WHERE id = ?3",
                    params![body, changed, id],
                )?,
                ("note", None) => tx.execute(
                    "INSERT INTO notes (text, created, cloud_id, changed, dirty) VALUES (?1, ?2, ?3, ?4, 0)",
                    params![body, created, cloud_id, changed],
                )?,
                (_, Some(id)) => tx.execute(
                    "UPDATE tasks SET text = ?1, done = ?2, changed = ?3, dirty = 0 WHERE id = ?4",
                    params![body, done, changed, id],
                )?,
                (_, None) => tx.execute(
                    "INSERT INTO tasks (text, done, created, cloud_id, changed, dirty) VALUES (?1, ?2, ?3, ?4, ?5, 0)",
                    params![body, done, created, cloud_id, changed],
                )?,
            };
        }
        "skill" => {
            let (Some(name), Some(use_when), Some(steps)) = (
                text(data, "name", 80).filter(|t| !t.trim().is_empty()),
                text(data, "use_when", 2_000),
                text(data, "steps", 8_000),
            ) else {
                return Ok(false);
            };
            let source = text(data, "source", 40).unwrap_or_else(|| "agent".into());
            let (created, updated) = (stamp(data, "created"), stamp(data, "updated"));
            // Gleichnamige Fähigkeit ohne diese Kennung: Sie übernimmt Kennung und Stand.
            let target = match local {
                Some(id) => Some(id),
                None => tx
                    .query_row(
                        "SELECT id FROM skills WHERE name = ?1 COLLATE NOCASE",
                        [&name],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?,
            };
            match target {
                Some(id) => tx.execute(
                    "UPDATE skills SET name = ?1, use_when = ?2, steps = ?3, updated = ?4, cloud_id = ?5, changed = ?6, dirty = 0 WHERE id = ?7",
                    params![name, use_when, steps, updated, cloud_id, changed, id],
                )?,
                None => tx.execute(
                    "INSERT INTO skills (name, use_when, steps, source, created, updated, cloud_id, changed, dirty) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
                    params![name, use_when, steps, source, created, updated, cloud_id, changed],
                )?,
            };
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Table;

    fn pending(db: &Db) -> Vec<CloudRecord> {
        db.cloud_assign_ids().unwrap();
        db.cloud_pending(100).unwrap()
    }

    #[test]
    fn local_changes_are_marked_and_pushed_once() {
        let db = Db::memory().unwrap();
        db.add_text(Table::Memory, "Trinkt Kaffee schwarz").unwrap();
        let conversation = db
            .save_exchange(None, "Wie spät ist es?", "Kurz nach neun.")
            .unwrap();
        let records = pending(&db);
        assert_eq!(records.len(), 2);
        let chat = records.iter().find(|r| r.kind == "conversation").unwrap();
        assert_eq!(chat.data["messages"].as_array().unwrap().len(), 2);
        assert_eq!(chat.data["title"], "Wie spät ist es?");
        db.cloud_mark_pushed(&records).unwrap();
        assert!(pending(&db).is_empty());

        // Weiterreden ändert das Gespräch erneut.
        db.save_exchange(Some(conversation), "Und morgen?", "Auch.")
            .unwrap();
        let again = pending(&db);
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].data["messages"].as_array().unwrap().len(), 4);
        assert!(again[0].changed > chat.changed);
    }

    #[test]
    fn same_fact_gets_the_same_id_on_every_device() {
        let (a, b) = (Db::memory().unwrap(), Db::memory().unwrap());
        a.add_text(Table::Memory, "Wohnt in Wien").unwrap();
        b.add_text(Table::Memory, "wohnt  in wien").unwrap();
        assert_eq!(pending(&a)[0].id, pending(&b)[0].id);
        // Ein doppelter Eintrag auf demselben Gerät bekommt eine eigene Kennung.
        a.add_text(Table::Memory, "Wohnt in Wien").unwrap();
        let ids: Vec<String> = pending(&a).into_iter().map(|r| r.id).collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn newer_remote_state_wins_and_older_is_ignored() {
        let (a, b) = (Db::memory().unwrap(), Db::memory().unwrap());
        a.add_text(Table::Notes, "Einkaufen").unwrap();
        let from_a = pending(&a).remove(0);
        assert!(b.cloud_apply(&from_a, None).unwrap());
        assert!(
            pending(&b).is_empty(),
            "übernommene Einträge gehen nicht wieder hoch"
        );
        assert_eq!(b.list_notes().unwrap()[0]["text"], "Einkaufen");

        let mut newer = from_a.clone();
        newer.changed += 10;
        newer.data["text"] = json!("Einkaufen: Milch");
        assert!(b.cloud_apply(&newer, None).unwrap());
        assert_eq!(b.list_notes().unwrap()[0]["text"], "Einkaufen: Milch");
        assert!(
            !b.cloud_apply(&from_a, None).unwrap(),
            "älterer Stand ändert nichts"
        );
        assert_eq!(b.list_notes().unwrap()[0]["text"], "Einkaufen: Milch");
    }

    #[test]
    fn deleting_leaves_a_marker_and_remote_deletes_apply() {
        let (a, b) = (Db::memory().unwrap(), Db::memory().unwrap());
        let task = a.add_text(Table::Tasks, "Steuer machen").unwrap();
        let record = pending(&a).remove(0);
        a.cloud_mark_pushed(std::slice::from_ref(&record)).unwrap();
        b.cloud_apply(&record, None).unwrap();

        assert!(a.delete(Table::Tasks, task).unwrap());
        let marker = pending(&a).remove(0);
        assert!(marker.deleted);
        assert_eq!(marker.id, record.id);
        assert!(b.cloud_apply(&marker, None).unwrap());
        assert!(b.list_tasks().unwrap().is_empty());
        a.cloud_mark_pushed(&[marker]).unwrap();
        assert!(pending(&a).is_empty());
    }

    #[test]
    fn conversations_round_trip_and_the_open_one_is_kept() {
        let (a, b) = (Db::memory().unwrap(), Db::memory().unwrap());
        let id = a.save_exchange(None, "Hallo", "Hallo zurück").unwrap();
        a.save_exchange(Some(id), "Wetter?", "Sonnig").unwrap();
        let record = pending(&a).remove(0);
        assert!(b.cloud_apply(&record, None).unwrap());
        let copy = b.list_conversations().unwrap()[0]["id"].as_i64().unwrap();
        assert_eq!(b.conversation_messages(copy).unwrap().len(), 4);

        let mut newer = record.clone();
        newer.changed += 5;
        newer.data["messages"] = json!([{"role": "user", "text": "Neu", "created": "2026-12-07 10:00"},
                                         {"role": "system", "text": "verboten"}]);
        assert!(
            !b.cloud_apply(&newer, Some(copy)).unwrap(),
            "offenes Gespräch bleibt"
        );
        assert_eq!(b.conversation_messages(copy).unwrap().len(), 4);
        assert_eq!(pending(&b).len(), 1, "und geht stattdessen hoch");
        newer.changed += 10;
        assert!(b.cloud_apply(&newer, None).unwrap());
        assert_eq!(
            b.conversation_messages(copy).unwrap(),
            vec![("user".to_string(), "Neu".to_string())]
        );
    }

    #[test]
    fn skills_merge_by_name_and_invalid_data_is_skipped() {
        let db = Db::memory().unwrap();
        db.upsert_skill(
            "Wetter melden",
            "Bei Wetterfragen",
            "1. Ort klären",
            "agent",
        )
        .unwrap();
        let record = CloudRecord {
            kind: "skill".into(),
            id: "abc123".into(),
            changed: i64::MAX / 2,
            deleted: false,
            data: json!({"name": "wetter melden", "use_when": "Immer", "steps": "2. Antworten"}),
        };
        assert!(db.cloud_apply(&record, None).unwrap());
        let skills = db.list_skills().unwrap();
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0]["steps"], "2. Antworten");

        let broken = CloudRecord {
            kind: "memory".into(),
            id: "x1".into(),
            changed: 5,
            deleted: false,
            data: json!({"fact": ""}),
        };
        assert!(!db.cloud_apply(&broken, None).unwrap());
        assert!(
            CloudRecord::from_remote(&json!({"kind": "evil", "id": "a", "changed": 1})).is_none()
        );
        assert!(
            CloudRecord::from_remote(&json!({"kind": "note", "id": "../x", "changed": 1}))
                .is_none()
        );
        assert!(
            CloudRecord::from_remote(&json!({"kind": "note", "id": "a", "changed": 0})).is_none()
        );
        let ok =
            CloudRecord::from_remote(&json!({"kind": "note", "id": "a", "changed": 3, "data": []}))
                .unwrap();
        assert_eq!(ok.data, json!({}));
    }

    #[test]
    fn new_account_uploads_everything_again() {
        let db = Db::memory().unwrap();
        db.add_text(Table::Notes, "Eins").unwrap();
        let records = pending(&db);
        assert!(db.cloud_link_account("https://a.supabase.co|u1").unwrap());
        db.cloud_mark_pushed(&records).unwrap();
        assert!(pending(&db).is_empty());
        assert!(!db.cloud_link_account("https://a.supabase.co|u1").unwrap());
        assert!(pending(&db).is_empty());
        assert!(db.cloud_link_account("https://a.supabase.co|u2").unwrap());
        assert_eq!(pending(&db).len(), 1);
        let (counts, waiting) = db.cloud_counts().unwrap();
        assert_eq!(counts["note"], 1);
        assert_eq!(waiting, 1);
    }

    #[test]
    fn pruning_keeps_the_newest_conversations_without_markers() {
        let db = Db::memory().unwrap();
        for i in 0..3 {
            let record = CloudRecord {
                kind: "conversation".into(),
                id: format!("old{i}"),
                changed: 10 + i,
                deleted: false,
                data: json!({"title": format!("Alt {i}"), "updated": format!("2020-01-0{} 10:00", i + 1),
                             "messages": [{"role": "user", "text": "x"}]}),
            };
            db.cloud_apply(&record, None).unwrap();
        }
        db.save_exchange(None, "Heute", "Ja").unwrap();
        // Die Reihenfolge richtet sich nach der letzten Änderung, nicht nach dem Einfügen.
        assert_eq!(db.list_conversations().unwrap()[0]["title"], "Heute");
        assert_eq!(db.list_conversations().unwrap()[3]["title"], "Alt 0");
        db.cloud_prune_conversations(None).unwrap();
        assert_eq!(db.list_conversations().unwrap().len(), 4);
        db.cloud_assign_ids().unwrap();
        assert!(db.cloud_pending(10).unwrap().iter().all(|r| !r.deleted));
    }
}
