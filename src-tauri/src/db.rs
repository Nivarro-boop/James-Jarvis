//! Lokale Daten (Notizen, Aufgaben, Gedächtnis, Einnahmen) in SQLite.

use anyhow::Result;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{path::Path, sync::Mutex};

pub struct Db {
    conn: Mutex<Connection>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS notes  (id INTEGER PRIMARY KEY, text TEXT NOT NULL, created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS tasks  (id INTEGER PRIMARY KEY, text TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0, created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS memory (id INTEGER PRIMARY KEY, fact TEXT NOT NULL, created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS conversations (id INTEGER PRIMARY KEY, title TEXT NOT NULL, created TEXT NOT NULL, updated TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS messages (id INTEGER PRIMARY KEY, conversation_id INTEGER NOT NULL, role TEXT NOT NULL, text TEXT NOT NULL, created TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS messages_by_conversation ON messages (conversation_id, id);
CREATE TABLE IF NOT EXISTS income (id INTEGER PRIMARY KEY, amount REAL NOT NULL, source TEXT NOT NULL, date TEXT NOT NULL, note TEXT NOT NULL DEFAULT '');
";

/// So viele Gespräche bleiben gespeichert; ältere entfallen beim Anlegen eines neuen.
pub const MAX_CONVERSATIONS: i64 = 200;

/// Titel eines Gesprächs: der Anfang der ersten Frage, einzeilig und kurz.
pub fn conversation_title(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= 60 {
        return line;
    }
    let mut title: String = line.chars().take(59).collect();
    title.push('…');
    title
}

fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Fügt eine Textzeile in notes | tasks | memory ein und gibt die ID zurück.
    pub fn add_text(&self, table: Table, text: &str) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let sql = format!(
            "INSERT INTO {} ({}, created) VALUES (?1, ?2)",
            table.name(),
            table.column()
        );
        conn.execute(&sql, params![text, now()])?;
        Ok(conn.last_insert_rowid())
    }

    pub fn delete(&self, table: Table, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute(
            &format!("DELETE FROM {} WHERE id = ?1", table.name()),
            params![id],
        )?;
        Ok(n > 0)
    }

    pub fn list_notes(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt =
            conn.prepare("SELECT id, text, created FROM notes ORDER BY id DESC LIMIT 200")?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "text": r.get::<_, String>(1)?, "created": r.get::<_, String>(2)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn list_tasks(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, text, done, created FROM tasks ORDER BY done ASC, id DESC LIMIT 200",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "text": r.get::<_, String>(1)?, "done": r.get::<_, i64>(2)? != 0, "created": r.get::<_, String>(3)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn set_task_done(&self, id: i64, done: bool) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "UPDATE tasks SET done = ?1 WHERE id = ?2",
            params![done as i64, id],
        )? > 0)
    }

    pub fn list_memory(&self) -> Result<Vec<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, fact FROM memory ORDER BY id ASC")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Legt ein Gespräch an und entfernt die ältesten über der Obergrenze.
    pub fn create_conversation(&self, title: &str) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let stamp = now();
        conn.execute(
            "INSERT INTO conversations (title, created, updated) VALUES (?1, ?2, ?2)",
            params![title, stamp],
        )?;
        let id = conn.last_insert_rowid();
        conn.execute(
            "DELETE FROM messages WHERE conversation_id IN (SELECT id FROM conversations ORDER BY id DESC LIMIT -1 OFFSET ?1)",
            params![MAX_CONVERSATIONS],
        )?;
        conn.execute(
            "DELETE FROM conversations WHERE id IN (SELECT id FROM conversations ORDER BY id DESC LIMIT -1 OFFSET ?1)",
            params![MAX_CONVERSATIONS],
        )?;
        Ok(id)
    }

    /// Hängt eine Zeile (user | assistant) an ein Gespräch an.
    pub fn add_message(&self, conversation: i64, role: &str, text: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let stamp = now();
        conn.execute(
            "INSERT INTO messages (conversation_id, role, text, created) VALUES (?1, ?2, ?3, ?4)",
            params![conversation, role, text, stamp],
        )?;
        conn.execute(
            "UPDATE conversations SET updated = ?1 WHERE id = ?2",
            params![stamp, conversation],
        )?;
        Ok(())
    }

    /// Gespeicherte Gespräche, zuletzt benutzte zuerst.
    pub fn list_conversations(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, title, updated FROM conversations ORDER BY updated DESC, id DESC LIMIT 200",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "updated": r.get::<_, String>(2)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Zeilen eines Gesprächs als (Rolle, Text), älteste zuerst.
    pub fn conversation_messages(&self, conversation: i64) -> Result<Vec<(String, String)>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT role, text FROM messages WHERE conversation_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![conversation], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn delete_conversation(&self, conversation: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM messages WHERE conversation_id = ?1",
            params![conversation],
        )?;
        Ok(conn.execute(
            "DELETE FROM conversations WHERE id = ?1",
            params![conversation],
        )? > 0)
    }

    /// Gedächtnis-Einträge für die Oberfläche, älteste zuerst.
    pub fn memory_entries(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, fact, created FROM memory ORDER BY id ASC")?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "fact": r.get::<_, String>(1)?, "created": r.get::<_, String>(2)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn add_income(&self, amount: f64, source: &str, date: &str, note: &str) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO income (amount, source, date, note) VALUES (?1, ?2, ?3, ?4)",
            params![amount, source, date, note],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Einnahmen ab einem Datum (YYYY-MM-DD), neueste zuerst.
    pub fn list_income(&self, since: &str) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, amount, source, date, note FROM income WHERE date >= ?1 ORDER BY date DESC, id DESC LIMIT 500")?;
        let rows = stmt.query_map(params![since], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "amount": r.get::<_, f64>(1)?, "source": r.get::<_, String>(2)?, "date": r.get::<_, String>(3)?, "note": r.get::<_, String>(4)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

#[derive(Clone, Copy)]
pub enum Table {
    Notes,
    Tasks,
    Memory,
    Income,
}

impl Table {
    fn name(self) -> &'static str {
        match self {
            Table::Notes => "notes",
            Table::Tasks => "tasks",
            Table::Memory => "memory",
            Table::Income => "income",
        }
    }
    fn column(self) -> &'static str {
        match self {
            Table::Memory => "fact",
            _ => "text",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_tasks_memory_income() {
        let db = Db::memory().unwrap();
        let n = db.add_text(Table::Notes, "Milch kaufen").unwrap();
        assert_eq!(db.list_notes().unwrap()[0]["text"], "Milch kaufen");
        assert!(db.delete(Table::Notes, n).unwrap());
        assert!(db.list_notes().unwrap().is_empty());

        let t = db.add_text(Table::Tasks, "Angebot schreiben").unwrap();
        assert!(db.set_task_done(t, true).unwrap());
        assert_eq!(db.list_tasks().unwrap()[0]["done"], true);

        db.add_text(Table::Memory, "Trinkt Kaffee schwarz").unwrap();
        assert_eq!(db.list_memory().unwrap()[0].1, "Trinkt Kaffee schwarz");
        assert_eq!(
            db.memory_entries().unwrap()[0]["fact"],
            "Trinkt Kaffee schwarz"
        );

        let c = db.create_conversation("Wetter in Wien").unwrap();
        db.add_message(c, "user", "Wie wird das Wetter?").unwrap();
        db.add_message(c, "assistant", "Sonnig.").unwrap();
        assert_eq!(
            db.list_conversations().unwrap()[0]["title"],
            "Wetter in Wien"
        );
        let lines = db.conversation_messages(c).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1], ("assistant".to_string(), "Sonnig.".to_string()));
        assert!(db.delete_conversation(c).unwrap());
        assert!(db.conversation_messages(c).unwrap().is_empty());
        assert!(db.list_conversations().unwrap().is_empty());
        assert_eq!(conversation_title("  Kurz\n gesagt "), "Kurz gesagt");
        assert_eq!(conversation_title(&"ä".repeat(80)).chars().count(), 60);

        db.add_income(250.0, "Kunde A", "2026-11-10", "").unwrap();
        db.add_income(100.0, "Kunde B", "2026-10-01", "").unwrap();
        assert_eq!(db.list_income("2026-11-01").unwrap().len(), 1);
        assert_eq!(db.list_income("2026-01-01").unwrap().len(), 2);
    }
}
