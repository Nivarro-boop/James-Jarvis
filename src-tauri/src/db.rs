//! Lokale Daten (Notizen, Aufgaben, Gedächtnis, Einnahmen) in SQLite.

use anyhow::Result;
use rusqlite::{params, Connection, Transaction};
use serde_json::{json, Value};
use std::{path::Path, sync::Mutex};

pub mod cards;
pub mod engine;
pub mod episodes;
pub mod jobs;
pub mod research;
pub mod schedule;
pub mod school;
pub mod shopping;
pub mod skills;
pub mod sync;

pub struct Db {
    pub(crate) conn: Mutex<Connection>,
    pub research_changed: tokio::sync::Notify,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS notes  (id INTEGER PRIMARY KEY, text TEXT NOT NULL, created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS tasks  (id INTEGER PRIMARY KEY, text TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0, created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS memory (id INTEGER PRIMARY KEY, fact TEXT NOT NULL, created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS conversations (id INTEGER PRIMARY KEY, title TEXT NOT NULL, created TEXT NOT NULL, updated TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS messages (id INTEGER PRIMARY KEY, conversation_id INTEGER NOT NULL, role TEXT NOT NULL, text TEXT NOT NULL, created TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS messages_by_conversation ON messages (conversation_id, id);
CREATE TABLE IF NOT EXISTS earning_run (id INTEGER PRIMARY KEY CHECK(id=1), started INTEGER NOT NULL, deadline INTEGER NOT NULL, stopped INTEGER NOT NULL DEFAULT 0, checked INTEGER NOT NULL DEFAULT 0, report TEXT NOT NULL DEFAULT '', issue TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS income (id INTEGER PRIMARY KEY, amount REAL NOT NULL, source TEXT NOT NULL, date TEXT NOT NULL, note TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS cards (id INTEGER PRIMARY KEY, deck TEXT NOT NULL, front TEXT NOT NULL, back TEXT NOT NULL, ease REAL NOT NULL DEFAULT 2.5, interval_days INTEGER NOT NULL DEFAULT 0, reps INTEGER NOT NULL DEFAULT 0, lapses INTEGER NOT NULL DEFAULT 0, due INTEGER NOT NULL, created TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS cards_by_due ON cards (due, id);
CREATE TABLE IF NOT EXISTS study_days (day INTEGER PRIMARY KEY, reviews INTEGER NOT NULL DEFAULT 0, correct INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS skills (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, use_when TEXT NOT NULL, steps TEXT NOT NULL, uses INTEGER NOT NULL DEFAULT 0, source TEXT NOT NULL DEFAULT 'agent', created TEXT NOT NULL, updated TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS reminders (id INTEGER PRIMARY KEY, text TEXT NOT NULL, due INTEGER NOT NULL, fired INTEGER NOT NULL DEFAULT 0, created TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS reminders_open ON reminders (fired, due);
CREATE TABLE IF NOT EXISTS routines (id INTEGER PRIMARY KEY, prompt TEXT NOT NULL, at TEXT NOT NULL, days INTEGER NOT NULL, next_run INTEGER NOT NULL, last_run INTEGER NOT NULL DEFAULT 0, last_result TEXT NOT NULL DEFAULT '', created TEXT NOT NULL);
";

/// So viele Gespräche bleiben gespeichert; ältere entfallen beim Anlegen eines neuen.
pub const MAX_CONVERSATIONS: i64 = 200;
// Zuletzt geändert zuerst; Nachrichten-IDs ordnen Gespräche innerhalb derselben Minute.
// Aus dem Konto übernommene Gespräche sortieren so nach ihrem Stand, nicht nach dem Einfügen.
const CONVERSATION_ORDER: &str =
    "updated DESC, (SELECT MAX(id) FROM messages WHERE conversation_id = conversations.id) DESC, id DESC";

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

    #[cfg(test)]
    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch(engine::SCHEMA)?;
        conn.execute_batch(jobs::SCHEMA)?;
        conn.execute_batch(shopping::SCHEMA)?;
        conn.execute_batch(school::SCHEMA)?;
        conn.execute_batch(episodes::SCHEMA)?;
        conn.execute_batch(crate::usage::SCHEMA)?;
        conn.execute_batch(crate::telemetry::SCHEMA)?;
        cards::migrate(&conn)?;
        sync::migrate(&conn)?;
        let has_generation: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('earning_run') WHERE name='generation')",
            [],
            |row| row.get(0),
        )?;
        if !has_generation {
            conn.execute(
                "ALTER TABLE earning_run ADD COLUMN generation INTEGER NOT NULL DEFAULT 1",
                [],
            )?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
            research_changed: tokio::sync::Notify::new(),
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

    /// Löscht einen Eintrag; im Konto verschwindet er beim nächsten Abgleich ebenfalls.
    pub fn delete(&self, table: Table, id: i64) -> Result<bool> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        sync::mark_deleted(&tx, table.name(), id)?;
        let n = tx.execute(
            &format!("DELETE FROM {} WHERE id = ?1", table.name()),
            params![id],
        )?;
        tx.commit()?;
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

    /// Ein bestätigter Aufgabenplan wird vollständig oder gar nicht angelegt.
    pub fn add_task_list(&self, lines: &str) -> Result<usize> {
        let tasks: Vec<&str> = lines
            .lines()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
        anyhow::ensure!(
            (1..=20).contains(&tasks.len()) && tasks.iter().all(|t| t.chars().count() <= 500),
            "Bitte 1 bis 20 Aufgaben mit höchstens 500 Zeichen je Aufgabe angeben."
        );
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let created = now();
        // Die Aufgabenansicht sortiert neue Einträge nach absteigender ID.
        for task in tasks.iter().rev() {
            tx.execute(
                "INSERT INTO tasks(text,created) VALUES (?1,?2)",
                params![task, created],
            )?;
        }
        tx.commit()?;
        Ok(tasks.len())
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

    /// Speichert Frage und Antwort gemeinsam, auch beim ersten Wechsel eines Gesprächs.
    pub fn save_exchange(
        &self,
        conversation: Option<i64>,
        question: &str,
        answer: &str,
    ) -> Result<i64> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let stamp = now();
        let id = if let Some(id) = conversation {
            let changed = tx.execute(
                "UPDATE conversations SET updated = ?1 WHERE id = ?2",
                params![stamp, id],
            )?;
            anyhow::ensure!(changed == 1, "Dieses Gespräch gibt es nicht mehr.");
            id
        } else {
            tx.execute(
                "INSERT INTO conversations (title, created, updated) VALUES (?1, ?2, ?2)",
                params![conversation_title(question), stamp],
            )?;
            tx.last_insert_rowid()
        };
        tx.execute(
            "INSERT INTO messages (conversation_id, role, text, created)
             VALUES (?1, 'user', ?2, ?4), (?1, 'assistant', ?3, ?4)",
            params![id, question, answer, stamp],
        )?;
        if conversation.is_none() {
            let mut stmt = tx.prepare(&format!(
                "SELECT id FROM conversations ORDER BY {CONVERSATION_ORDER} LIMIT -1 OFFSET ?1"
            ))?;
            let obsolete = stmt.query_map([MAX_CONVERSATIONS], |r| r.get::<_, i64>(0))?;
            for old_id in obsolete.collect::<rusqlite::Result<Vec<_>>>()? {
                Self::delete_conversation_rows(&tx, old_id)?;
            }
        }
        tx.commit()?;
        Ok(id)
    }

    /// Gespeicherte Gespräche, zuletzt benutzte zuerst.
    pub fn list_conversations(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT id, title, updated FROM conversations ORDER BY {CONVERSATION_ORDER} LIMIT ?1"
        ))?;
        let rows = stmt.query_map([MAX_CONVERSATIONS], |r| {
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

    /// Löscht ein Gespräch auf Wunsch des Nutzers, auch im Konto.
    pub fn delete_conversation(&self, conversation: i64) -> Result<bool> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        sync::mark_deleted(&tx, "conversations", conversation)?;
        let deleted = Self::delete_conversation_rows(&tx, conversation)?;
        tx.commit()?;
        Ok(deleted)
    }

    fn delete_conversation_rows(tx: &Transaction<'_>, conversation: i64) -> Result<bool> {
        tx.execute(
            "DELETE FROM episodes WHERE session = ?1",
            params![episodes::episode_key(conversation)],
        )?;
        tx.execute(
            "DELETE FROM messages WHERE conversation_id = ?1",
            params![conversation],
        )?;
        Ok(tx.execute(
            "DELETE FROM conversations WHERE id = ?1",
            params![conversation],
        )? > 0)
    }

    /// Ändert einen Gedächtnis-Eintrag. Der Abgleich übernimmt die Änderung über den Trigger.
    pub fn update_memory(&self, id: i64, fact: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "UPDATE memory SET fact = ?1 WHERE id = ?2",
            params![fact, id],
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
}

impl Table {
    fn name(self) -> &'static str {
        match self {
            Table::Notes => "notes",
            Table::Tasks => "tasks",
            Table::Memory => "memory",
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
    fn task_plan_keeps_order_and_rejects_invalid_batches() {
        let db = Db::memory().unwrap();
        assert_eq!(
            db.add_task_list("Raum buchen\nEinladung schreiben")
                .unwrap(),
            2
        );
        assert!(db
            .add_task_list(&format!("Neue Aufgabe\n{}", "x".repeat(501)))
            .is_err());
        let rows = db.list_tasks().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["text"], "Raum buchen");
    }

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

        let c = db.save_exchange(None, "Wetter in Wien", "Sonnig.").unwrap();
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

    #[test]
    fn failed_history_write_preserves_the_previous_conversation() {
        let db = Db::memory().unwrap();
        let id = db
            .save_exchange(None, "Erste Frage", "Erste Antwort")
            .unwrap();
        let original = db.conversation_messages(id).unwrap();
        db.conn.lock().unwrap().execute_batch(
            "CREATE TEMP TRIGGER reject_answer BEFORE INSERT ON messages WHEN NEW.role='assistant'
             BEGIN SELECT RAISE(ABORT, 'Schreibfehler'); END;
             CREATE TEMP TRIGGER reject_delete BEFORE DELETE ON conversations
             BEGIN SELECT RAISE(ABORT, 'Schreibfehler'); END;",
        ).unwrap();

        assert!(db
            .save_exchange(Some(id), "Zweite Frage", "Antwort")
            .is_err());
        assert!(db.save_exchange(None, "Neues Gespräch", "Antwort").is_err());
        assert!(db.delete_conversation(id).is_err());
        assert_eq!(db.list_conversations().unwrap().len(), 1);
        assert_eq!(db.conversation_messages(id).unwrap(), original);
    }

    #[test]
    fn recently_continued_conversation_survives_the_history_limit() {
        let db = Db::memory().unwrap();
        let first = db
            .save_exchange(None, "Erstes Gespräch", "Antwort")
            .unwrap();
        let second = db
            .save_exchange(None, "Zweites Gespräch", "Antwort")
            .unwrap();
        for _ in 2..MAX_CONVERSATIONS {
            db.save_exchange(None, "Weiteres Gespräch", "Antwort")
                .unwrap();
        }
        db.save_exchange(Some(first), "Rückfrage", "Ergänzung")
            .unwrap();
        let latest = db.save_exchange(None, "Neues Gespräch", "Antwort").unwrap();
        let entries = db.list_conversations().unwrap();
        assert_eq!(entries.len(), MAX_CONVERSATIONS as usize);
        assert_eq!(entries[0]["id"], latest);
        assert_eq!(entries[1]["id"], first);
        assert_eq!(db.conversation_messages(first).unwrap().len(), 4);
        assert!(db.conversation_messages(second).unwrap().is_empty());
        assert!(db
            .save_exchange(Some(second), "Rückfrage", "Antwort")
            .is_err());
    }
}
