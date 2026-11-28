//! Daten der Money Engine: Ideen, Produkte, Freigaben, Berichte, Protokoll und echte Buchungen.
//! Gleiche Tabellen wie im früheren C++-Kern (native/src/db.cpp), damit eine vorhandene Datenbank weiter gilt.

use super::Db;
use anyhow::Result;
use rusqlite::{params, OptionalExtension, Row};
use serde_json::{json, Value};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS engine_items (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, status TEXT NOT NULL, data TEXT NOT NULL, created INTEGER NOT NULL, updated INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS engine_items_kind ON engine_items (kind, id);
CREATE TABLE IF NOT EXISTS engine_log (id INTEGER PRIMARY KEY, time INTEGER NOT NULL, module TEXT NOT NULL, level TEXT NOT NULL, text TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS engine_finance (id INTEGER PRIMARY KEY, time INTEGER NOT NULL, kind TEXT NOT NULL, cents INTEGER NOT NULL, currency TEXT NOT NULL, source TEXT NOT NULL, note TEXT NOT NULL, estimated INTEGER NOT NULL DEFAULT 0, product INTEGER NOT NULL DEFAULT 0);
";

fn item(r: &Row) -> rusqlite::Result<Value> {
    let data: String = r.get(3)?;
    let data = serde_json::from_str::<Value>(&data)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    Ok(json!({
        "id": r.get::<_, i64>(0)?,
        "kind": r.get::<_, String>(1)?,
        "status": r.get::<_, String>(2)?,
        "data": data,
        "created": r.get::<_, i64>(4)?,
        "updated": r.get::<_, i64>(5)?,
    }))
}

impl Db {
    /// Einträge einer Art, neueste zuerst.
    pub fn engine_items(&self, kind: &str, limit: usize) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut rows = conn.prepare(
            "SELECT id, kind, status, data, created, updated FROM engine_items WHERE kind = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let list = rows
            .query_map(params![kind, limit as i64], item)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }

    pub fn engine_put(&self, kind: &str, status: &str, data: &Value, now: i64) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO engine_items (kind, status, data, created, updated) VALUES (?1, ?2, ?3, ?4, ?4)",
            params![kind, status, data.to_string(), now],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Neuer Status und auf Wunsch neue Daten. Liefert, ob es den Eintrag gab.
    pub fn engine_update(
        &self,
        id: i64,
        status: &str,
        data: Option<&Value>,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = match data {
            Some(data) => conn.execute(
                "UPDATE engine_items SET status = ?1, data = ?2, updated = ?3 WHERE id = ?4",
                params![status, data.to_string(), now, id],
            )?,
            None => conn.execute(
                "UPDATE engine_items SET status = ?1, updated = ?2 WHERE id = ?3",
                params![status, now, id],
            )?,
        };
        Ok(changed > 0)
    }

    pub fn engine_get(&self, id: i64) -> Result<Option<Value>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .query_row(
                "SELECT id, kind, status, data, created, updated FROM engine_items WHERE id = ?1",
                [id],
                item,
            )
            .optional()?)
    }

    /// Protokollzeile; es bleiben die letzten 2000.
    pub fn engine_log(&self, time: i64, module: &str, level: &str, text: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO engine_log (time, module, level, text) VALUES (?1, ?2, ?3, ?4)",
            params![time, module, level, text],
        )?;
        conn.execute(
            "DELETE FROM engine_log WHERE id <= (SELECT MAX(id) FROM engine_log) - 2000",
            [],
        )?;
        Ok(())
    }

    pub fn engine_logs(&self, limit: usize) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut rows = conn.prepare(
            "SELECT id, time, module, level, text FROM engine_log ORDER BY id DESC LIMIT ?1",
        )?;
        let list = rows
            .query_map([limit as i64], |r| {
                Ok(json!({ "id": r.get::<_, i64>(0)?, "time": r.get::<_, i64>(1)?, "module": r.get::<_, String>(2)?,
                           "level": r.get::<_, String>(3)?, "text": r.get::<_, String>(4)? }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn engine_money(
        &self,
        time: i64,
        kind: &str,
        cents: i64,
        currency: &str,
        source: &str,
        note: &str,
        estimated: bool,
        product: i64,
    ) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO engine_finance (time, kind, cents, currency, source, note, estimated, product) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![time, kind, cents, currency, source, note, estimated as i64, product],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn engine_money_list(&self, limit: usize) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut rows = conn.prepare(
            "SELECT id, time, kind, cents, currency, source, note, estimated, product FROM engine_finance ORDER BY id DESC LIMIT ?1",
        )?;
        let list = rows
            .query_map([limit as i64], |r| {
                Ok(json!({ "id": r.get::<_, i64>(0)?, "time": r.get::<_, i64>(1)?, "kind": r.get::<_, String>(2)?,
                           "cents": r.get::<_, i64>(3)?, "currency": r.get::<_, String>(4)?, "source": r.get::<_, String>(5)?,
                           "note": r.get::<_, String>(6)?, "estimated": r.get::<_, i64>(7)? != 0, "product": r.get::<_, i64>(8)? }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_logs_and_money_round_trip() {
        let db = Db::memory().unwrap();
        let id = db
            .engine_put("idea", "neu", &json!({"title": "A"}), 10)
            .unwrap();
        db.engine_put("idea", "neu", &json!({"title": "B"}), 11)
            .unwrap();
        let items = db.engine_items("idea", 10).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["data"]["title"], "B");
        assert!(db.engine_update(id, "verworfen", None, 12).unwrap());
        assert_eq!(db.engine_get(id).unwrap().unwrap()["status"], "verworfen");
        assert_eq!(db.engine_get(id).unwrap().unwrap()["data"]["title"], "A");
        assert!(!db.engine_update(999, "x", None, 12).unwrap());
        assert!(db.engine_get(999).unwrap().is_none());

        db.engine_log(1, "Orchestrator", "info", "Zyklus").unwrap();
        assert_eq!(db.engine_logs(5).unwrap()[0]["module"], "Orchestrator");

        db.engine_money(1, "einnahme", 500, "EUR", "Verkauf", "", false, id)
            .unwrap();
        let money = db.engine_money_list(5).unwrap();
        assert_eq!(money[0]["cents"], 500);
        assert_eq!(money[0]["estimated"], false);
        assert_eq!(money[0]["product"], id);
    }
}
