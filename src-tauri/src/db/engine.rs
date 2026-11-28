//! Daten der Money Engine: Ideen, Produkte, Freigaben, Berichte, Protokoll und echte Buchungen.
//! Gleiche Tabellen wie im früheren C++-Kern (native/src/db.cpp), damit eine vorhandene Datenbank weiter gilt.

use super::Db;
use anyhow::{bail, Result};
use rusqlite::{params, OptionalExtension, Row};
use serde_json::{json, Value};
use std::collections::BTreeMap;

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

    pub fn engine_request_approval(
        &self,
        product: i64,
        data: &Value,
        approval: &Value,
        now: i64,
    ) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        if tx.execute(
            "UPDATE engine_items SET status = 'freigabe_nötig', data = ?2, updated = ?3
             WHERE id = ?1 AND kind = 'product' AND status = 'geprüft'",
            params![product, data.to_string(), now],
        )? != 1
        {
            bail!("Für dieses Produkt kann keine Freigabe angefragt werden.");
        }
        tx.execute(
            "INSERT INTO engine_items (kind, status, data, created, updated) VALUES ('approval', 'offen', ?1, ?2, ?2)",
            params![approval.to_string(), now],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Der Freigabestatus und die Produktentscheidung werden gemeinsam gespeichert.
    pub fn engine_decide(&self, approval: i64, yes: bool, now: i64) -> Result<Value> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let encoded: Option<String> = tx
            .query_row(
                "UPDATE engine_items SET status = ?1, updated = ?2
             WHERE id = ?3 AND kind = 'approval' AND status = 'offen' RETURNING data",
                params![if yes { "ja" } else { "nein" }, now, approval],
                |row| row.get(0),
            )
            .optional()?;
        let Some(encoded) = encoded else {
            bail!("Diese Freigabe gibt es nicht oder sie ist schon beantwortet.");
        };
        let data: Value = serde_json::from_str(&encoded)?;
        let platform = data["platform"].as_str().unwrap_or("Gumroad");
        let patch = if yes {
            json!({"todo": format!("Auf {platform} hochladen und danach die Adresse eintragen.")})
        } else {
            json!({})
        };
        let changed = tx.execute(
            "UPDATE engine_items SET status = ?1, data = json_patch(data, ?2), updated = ?3
             WHERE id = ?4 AND kind = 'product' AND status = 'freigabe_nötig'",
            params![
                if yes { "freigegeben" } else { "abgelehnt" },
                patch.to_string(),
                now,
                data["product"].as_i64()
            ],
        )?;
        if yes && changed != 1 {
            bail!("Das Produkt wartet nicht mehr auf diese Freigabe.");
        }
        tx.commit()?;
        Ok(data)
    }

    /// Der Abgleich liest den letzten gebuchten Umsatz und schreibt Buchung und neuen Stand atomar.
    pub fn engine_sync_gumroad(
        &self,
        sales: &BTreeMap<String, Value>,
        now: i64,
    ) -> Result<(usize, i64)> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let products = {
            let mut query = tx.prepare(
                "SELECT id, kind, status, data, created, updated FROM engine_items
                 WHERE kind = 'product' AND CASE WHEN json_valid(data) THEN json_extract(data, '$.gumroad_id') END IS NOT NULL",
            )?;
            let rows = query.query_map([], item)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let (mut published, mut booked) = (0, 0i64);
        for product in products {
            let mut data = product["data"].clone();
            let Some(sale) = data["gumroad_id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .and_then(|id| sales.get(id))
            else {
                continue;
            };
            let id = product["id"].as_i64().unwrap();
            let mut status = product["status"].as_str().unwrap();
            let publish = status == "freigegeben" && sale["published"] == true;
            let total = sale["sales_usd_cents"].as_i64().unwrap_or(0).max(0);
            let previous = data["gumroad_booked_cents"].as_i64().unwrap_or(0).max(0);
            if !publish && total <= previous {
                continue;
            }
            if publish {
                status = "veröffentlicht";
                data["url"] = json!(sale["short_url"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .or_else(|| data["gumroad_url"].as_str())
                    .unwrap_or(""));
                data["published_at"] = json!(now);
                data.as_object_mut().unwrap().remove("todo");
                published += 1;
            }
            if total > previous {
                let delta = total - previous;
                let name = data["name"].as_str().unwrap_or("");
                tx.execute(
                    "INSERT INTO engine_finance (time, kind, cents, currency, source, note, estimated, product)
                     VALUES (?1, 'einnahme', ?2, 'USD', ?3, 'Gumroad (automatisch)', 0, ?4)",
                    params![now, delta, format!("Verkauf: {name}"), id],
                )?;
                data["gumroad_booked_cents"] = json!(total);
                booked = booked
                    .checked_add(delta)
                    .ok_or_else(|| anyhow::anyhow!("Zu hoher Gesamtumsatz."))?;
            }
            tx.execute(
                "UPDATE engine_items SET status = ?1, data = ?2, updated = ?3 WHERE id = ?4",
                params![status, data.to_string(), now, id],
            )?;
        }
        tx.commit()?;
        Ok((published, booked))
    }

    /// Eine Veröffentlichung während des Uploads behält ihre URL und ihren Status.
    pub fn engine_attach_gumroad(
        &self,
        product: i64,
        gid: &str,
        url: &str,
        now: i64,
    ) -> Result<String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "UPDATE engine_items SET updated = ?4, data = json_set(
                 CASE WHEN status = 'freigegeben' THEN json_set(data, '$.todo', ?5) ELSE data END,
                 '$.gumroad_id', ?2, '$.gumroad_url', ?3)
             WHERE id = ?1 AND kind = 'product' AND COALESCE(json_extract(data, '$.gumroad_id'), '') = ''
             RETURNING COALESCE(json_extract(data, '$.name'), '')",
            params![product, gid, url, now, "Entwurf liegt auf Gumroad: dort prüfen und veröffentlichen. James erkennt das und holt die Verkäufe."],
            |row| row.get(0),
        ).optional()?.ok_or_else(|| anyhow::anyhow!("Produkt fehlt oder ist bereits mit Gumroad verbunden."))
    }

    pub fn engine_publish(&self, product: i64, url: &str, now: i64) -> Result<String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "UPDATE engine_items SET status = 'veröffentlicht', updated = ?1,
             data = json_remove(json_set(data, '$.url', ?2, '$.published_at', ?1), '$.todo')
             WHERE id = ?3 AND kind = 'product' AND status = 'freigegeben'
             RETURNING COALESCE(json_extract(data, '$.name'), '')",
            params![now, url, product],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            anyhow::anyhow!("Nur freigegebene Produkte können als veröffentlicht gelten.")
        })
    }

    pub fn engine_money_totals(&self) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut rows = conn.prepare(
            "SELECT kind, currency, estimated, SUM(cents) FROM engine_finance
             WHERE cents > 0 GROUP BY kind, currency, estimated",
        )?;
        let totals = rows.query_map([], |r| {
            Ok(json!({
                "kind": r.get::<_, String>(0)?, "currency": r.get::<_, String>(1)?,
                "estimated": r.get::<_, bool>(2)?, "cents": r.get::<_, i64>(3)?
            }))
        })?;
        Ok(totals.collect::<rusqlite::Result<Vec<_>>>()?)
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
    fn gumroad_retry_after_failed_write_books_each_delta_once() {
        let db = Db::memory().unwrap();
        let id = db.engine_put("product", "freigegeben", &json!({
            "gumroad_id": "old", "gumroad_booked_cents": 100, "gumroad_url": "https://gum.co/p"
        }), 1).unwrap();
        // Das verknüpfte Produkt liegt außerhalb der letzten 200 Einträge.
        for _ in 0..200 {
            db.engine_put("product", "entwurf", &json!({}), 2).unwrap();
        }
        let sales = BTreeMap::from([(
            "old".into(),
            json!({"published": true, "sales_usd_cents": 450}),
        )]);
        db.conn
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER abort_sync BEFORE UPDATE ON engine_items
             BEGIN SELECT RAISE(ABORT, 'test'); END;",
            )
            .unwrap();
        assert!(db.engine_sync_gumroad(&sales, 3).is_err());
        assert!(db.engine_money_list(1).unwrap().is_empty());
        assert_eq!(db.engine_get(id).unwrap().unwrap()["status"], "freigegeben");
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER abort_sync")
            .unwrap();
        std::thread::scope(|scope| {
            let a = scope.spawn(|| db.engine_sync_gumroad(&sales, 4).unwrap());
            let b = db.engine_sync_gumroad(&sales, 4).unwrap();
            let a = a.join().unwrap();
            assert_eq!((a.0 + b.0, a.1 + b.1), (1, 350));
        });
        assert_eq!(db.engine_money_list(10).unwrap().len(), 1);
        let item = db.engine_get(id).unwrap().unwrap();
        assert_eq!(item["data"]["url"], "https://gum.co/p");
        assert_eq!(item["data"]["gumroad_booked_cents"], 450);
    }

    #[test]
    fn invalid_approval_keeps_its_previous_state() {
        let db = Db::memory().unwrap();
        let id = db
            .engine_put("approval", "offen", &json!({"product": 404}), 1)
            .unwrap();
        assert!(db.engine_decide(id, true, 2).is_err());
        assert_eq!(db.engine_get(id).unwrap().unwrap()["status"], "offen");
        db.engine_decide(id, false, 3).unwrap();
        assert_eq!(db.engine_get(id).unwrap().unwrap()["status"], "nein");
    }

    #[test]
    fn attaching_a_draft_keeps_a_manual_publication() {
        let db = Db::memory().unwrap();
        let id = db
            .engine_put(
                "product",
                "freigegeben",
                &json!({"name": "Planer", "todo": "Hochladen"}),
                1,
            )
            .unwrap();
        db.engine_publish(id, "https://example.org/planer", 2)
            .unwrap();
        db.engine_attach_gumroad(id, "g1", "https://gum.co/g1", 3)
            .unwrap();
        let product = db.engine_get(id).unwrap().unwrap();
        assert_eq!(product["status"], "veröffentlicht");
        assert_eq!(product["data"]["url"], "https://example.org/planer");
        assert!(product["data"]["todo"].is_null());
        assert_eq!(product["data"]["gumroad_id"], "g1");
    }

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
