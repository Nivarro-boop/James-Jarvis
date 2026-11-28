use super::Db;
use anyhow::{ensure, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct PaidIssue {
    pub title: String,
    pub url: String,
    pub reward: String,
    /// Herkunft: „GitHub“, „Opire“ oder „Superteam Earn“.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Kurzer Hinweis, etwa „Wettbewerb · 120 Einreichungen · bis 13.12.“.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

#[derive(Debug, Serialize)]
pub struct ResearchStatus {
    pub state: &'static str,
    pub generation: Option<i64>,
    pub started: Option<i64>,
    pub deadline: Option<i64>,
    pub checked: Option<i64>,
    pub hits: Vec<PaidIssue>,
    pub legacy_report: String,
    pub issue: String,
}

impl Db {
    pub fn research_command(
        &self,
        action: &str,
        duration: Option<i64>,
        now: i64,
        web: bool,
    ) -> Result<ResearchStatus> {
        let conn = self.conn.lock().unwrap();
        match action {
            "start" => {
                ensure!(web, "Aktiviere die Websuche in den Einstellungen.");
                let seconds = duration.filter(|d| *d > 0).ok_or_else(|| {
                    anyhow::anyhow!("Wie lange soll die Suche laufen? Gib eine positive Dauer an.")
                })?;
                let end = now
                    .checked_add(seconds)
                    .filter(|t| chrono::DateTime::from_timestamp(*t, 0).is_some())
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "Die Endzeit liegt außerhalb des unterstützten Zeitbereichs."
                        )
                    })?;
                let changed = conn.execute(
                    "INSERT INTO earning_run(id,started,deadline) VALUES(1,?1,?2)
                     ON CONFLICT(id) DO UPDATE SET started=excluded.started,deadline=excluded.deadline,
                     stopped=0,checked=0,report='',issue='',generation=generation+1
                     WHERE stopped=1 OR deadline<=?1",
                    params![now, end],
                )?;
                if changed > 0 {
                    self.research_changed.notify_one();
                }
            }
            "stop" => {
                conn.execute(
                    "UPDATE earning_run SET stopped=1 WHERE deadline>?1 AND stopped=0",
                    [now],
                )?;
                self.research_changed.notify_one();
            }
            "status" => {}
            _ => anyhow::bail!("Unbekannte Rechercheaktion."),
        }
        let status = conn
            .query_row(
                "SELECT started,deadline,stopped,checked,report,issue,generation FROM earning_run WHERE id=1",
                [],
                |row| {
                    let deadline = row.get(1)?;
                    let checked: i64 = row.get(3)?;
                    let report: String = row.get(4)?;
                    let state = if row.get::<_, bool>(2)? {
                        "stopped"
                    } else if deadline <= now {
                        "finished"
                    } else if web {
                        "running"
                    } else {
                        "paused"
                    };
                    let (hits, legacy_report) = match serde_json::from_str(&report) {
                        Ok(hits) => (hits, String::new()),
                        Err(_) => (Vec::new(), report),
                    };
                    Ok(ResearchStatus {
                        state,
                        generation: Some(row.get(6)?),
                        started: Some(row.get(0)?),
                        deadline: Some(deadline),
                        checked: (checked > 0).then_some(checked),
                        hits,
                        legacy_report,
                        issue: row.get(5)?,
                    })
                },
            )
            .optional()?;
        Ok(status.unwrap_or(ResearchStatus {
            state: "idle",
            generation: None,
            started: None,
            deadline: None,
            checked: None,
            hits: Vec::new(),
            legacy_report: String::new(),
            issue: String::new(),
        }))
    }

    /// A generation identifies this run even if it was stopped and restarted in the same second.
    pub fn due_research(&self, now: i64) -> Result<Option<(i64, i64)>> {
        Ok(self
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT generation,deadline FROM earning_run WHERE stopped=0 AND deadline>?1
             AND (checked=0 OR checked<=?1-900)",
                [now],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub fn finish_research(
        &self,
        generation: i64,
        now: i64,
        hits: Option<&[PaidIssue]>,
        issue: &str,
    ) -> Result<()> {
        let report = hits.map(serde_json::to_string).transpose()?;
        self.conn.lock().unwrap().execute(
            "UPDATE earning_run SET checked=?1,report=COALESCE(?2,report),issue=?3
             WHERE generation=?4 AND stopped=0 AND deadline>?1",
            params![now, report, issue, generation],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumes_legacy_run_and_keeps_plain_text_report() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(super::super::SCHEMA).unwrap();
        conn.execute(
            "INSERT INTO earning_run(id,started,deadline,checked,report)
            VALUES(1,10000,31600,10900,'Früherer Treffer')",
            [],
        )
        .unwrap();
        let db = Db::init(conn).unwrap();
        let status = db.research_command("status", None, 20000, true).unwrap();
        assert_eq!(status.deadline, Some(31600));
        assert_eq!(status.legacy_report, "Früherer Treffer");
        assert_eq!(db.due_research(20000).unwrap(), Some((1, 31600)));
    }
}
