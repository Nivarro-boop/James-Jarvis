//! Einkaufsliste: Artikel mit Haken. Abgehakte bleiben sichtbar, bis der Nutzer sie entfernt.

use super::{now, Db};
use anyhow::{bail, Result};
use rusqlite::params;
use serde_json::{json, Value};

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS shopping (id INTEGER PRIMARY KEY, item TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0, created TEXT NOT NULL);
";

/// Höchstens so viele Artikel stehen auf der Liste.
const MAX_ITEMS: i64 = 200;

/// Gleicher Artikel, egal ob groß oder klein geschrieben, mit oder ohne Leerzeichen am Rand.
fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

impl Db {
    /// Setzt Artikel auf die Liste. Steht einer schon offen darauf, kommt er nicht doppelt dazu;
    /// ein abgehakter wird wieder offen. Liefert die neu oder wieder aufgenommenen Artikel.
    pub fn shopping_add(&self, items: &[String]) -> Result<Vec<String>> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let mut existing: Vec<(i64, String, bool)> = {
            let mut rows = tx.prepare("SELECT id, item, done FROM shopping")?;
            let list = rows
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)))?
                .collect::<rusqlite::Result<_>>()?;
            list
        };
        let mut count = existing.len() as i64;
        let mut added = Vec::new();
        for item in items.iter().map(|item| item.trim()) {
            match existing.iter_mut().find(|(_, old, _)| same(old, item)) {
                Some((_, _, false)) => continue,
                Some((id, _, done)) => {
                    tx.execute("UPDATE shopping SET done = 0 WHERE id = ?1", [*id])?;
                    *done = false;
                }
                None => {
                    if count >= MAX_ITEMS {
                        bail!("Die Einkaufsliste ist voll ({MAX_ITEMS} Artikel).");
                    }
                    tx.execute(
                        "INSERT INTO shopping (item, created) VALUES (?1, ?2)",
                        params![item, now()],
                    )?;
                    existing.push((tx.last_insert_rowid(), item.to_string(), false));
                    count += 1;
                }
            }
            added.push(item.to_string());
        }
        tx.commit()?;
        Ok(added)
    }

    /// Hakt Artikel ab (`done`) oder öffnet sie wieder. Liefert die gefundenen.
    pub fn shopping_check(&self, items: &[String], done: bool) -> Result<Vec<String>> {
        self.shopping_each(items, |conn, id| {
            conn.execute(
                "UPDATE shopping SET done = ?2 WHERE id = ?1",
                params![id, done as i64],
            )
        })
    }

    /// Streicht Artikel von der Liste. Liefert die gefundenen.
    pub fn shopping_remove(&self, items: &[String]) -> Result<Vec<String>> {
        self.shopping_each(items, |conn, id| {
            conn.execute("DELETE FROM shopping WHERE id = ?1", [id])
        })
    }

    fn shopping_each(
        &self,
        items: &[String],
        change: impl Fn(&rusqlite::Connection, i64) -> rusqlite::Result<usize>,
    ) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let existing: Vec<(i64, String)> = {
            let mut rows = conn.prepare("SELECT id, item FROM shopping")?;
            let list = rows
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            list
        };
        let mut found = Vec::new();
        for item in items {
            for (id, old) in existing.iter().filter(|(_, old)| same(old, item)) {
                change(&conn, *id)?;
                found.push(old.clone());
            }
        }
        Ok(found)
    }

    /// Entfernt alle abgehakten Artikel (nach dem Einkauf). Liefert ihre Anzahl.
    pub fn shopping_clear_done(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute("DELETE FROM shopping WHERE done = 1", [])?)
    }

    /// Die Liste: offene zuerst, in der Reihenfolge des Eintragens.
    pub fn shopping_list(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut rows =
            conn.prepare("SELECT id, item, done FROM shopping ORDER BY done, id LIMIT 200")?;
        let list = rows
            .query_map([], |r| {
                Ok(json!({ "id": r.get::<_, i64>(0)?, "text": r.get::<_, String>(1)?, "done": r.get::<_, i64>(2)? != 0 }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn list_avoids_duplicates_and_reopens_checked_items() {
        let db = Db::memory().unwrap();
        assert_eq!(
            db.shopping_add(&items(&["Milch", "Brot", "milch "]))
                .unwrap(),
            items(&["Milch", "Brot"])
        );
        assert_eq!(db.shopping_add(&items(&["Milch"])).unwrap().len(), 0);
        assert_eq!(
            db.shopping_check(&items(&["brot"]), true).unwrap(),
            items(&["Brot"])
        );
        let list = db.shopping_list().unwrap();
        assert_eq!(list[0]["text"], "Milch");
        assert_eq!(list[1]["done"], true);
        // Wieder auf die Liste: offen statt doppelt.
        assert_eq!(
            db.shopping_add(&items(&["Brot"])).unwrap(),
            items(&["Brot"])
        );
        assert_eq!(db.shopping_list().unwrap().len(), 2);
        db.shopping_check(&items(&["Milch"]), true).unwrap();
        assert_eq!(db.shopping_clear_done().unwrap(), 1);
        assert_eq!(
            db.shopping_remove(&items(&["Brot", "Käse"])).unwrap(),
            items(&["Brot"])
        );
        assert!(db.shopping_list().unwrap().is_empty());
    }
}
