//! Aufträge und ihre ausgeführten Schritte (inkl. externer Aktionen) in SQLite.

use super::Db;
use crate::agent::endurance::Checkpoint;
use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS jobs (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    prompt TEXT NOT NULL,
    attachments_json TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL,
    current_step TEXT NOT NULL DEFAULT '',
    last_error TEXT NOT NULL DEFAULT '',
    retry_of INTEGER,
    created INTEGER NOT NULL,
    updated INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS jobs_by_updated ON jobs (updated DESC, id DESC);
CREATE TABLE IF NOT EXISTS job_endurance (
    job_id INTEGER PRIMARY KEY,
    checkpoint TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS job_steps (
    id INTEGER PRIMARY KEY,
    job_id INTEGER NOT NULL,
    step_key TEXT NOT NULL,
    tool_name TEXT NOT NULL DEFAULT '',
    label TEXT NOT NULL,
    args_json TEXT NOT NULL DEFAULT '{}',
    status TEXT NOT NULL,
    external_kind TEXT NOT NULL DEFAULT '',
    external_status TEXT NOT NULL DEFAULT '',
    external_ref TEXT NOT NULL DEFAULT '',
    detail TEXT NOT NULL DEFAULT '',
    created INTEGER NOT NULL,
    updated INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS job_steps_by_job ON job_steps (job_id, id);
";

pub const MAX_STORED_JOBS: i64 = 50;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JobRow {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub prompt: String,
    pub attachments_json: String,
    pub status: String,
    pub current_step: String,
    pub last_error: String,
    pub retry_of: Option<i64>,
    pub created: i64,
    pub updated: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JobStepRow {
    pub id: i64,
    pub job_id: i64,
    pub step_key: String,
    pub tool_name: String,
    pub label: String,
    pub args_json: String,
    pub status: String,
    pub external_kind: String,
    pub external_status: String,
    pub external_ref: String,
    pub detail: String,
    pub created: i64,
    pub updated: i64,
}

impl Db {
    /// Nach einem unerwarteten Beenden bleiben keine Aufträge endlos auf „laufend“ oder „wartend“.
    pub fn recover_interrupted_jobs(&self, now: i64) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        for tool in crate::jobs::LOCAL_WRITE_TOOLS {
            tx.execute(
                "UPDATE job_steps
                 SET external_kind = 'local',
                     external_status = CASE status WHEN 'done' THEN 'succeeded'
                         WHEN 'denied' THEN 'confirmed_not_done' ELSE 'unknown' END
                 WHERE external_kind = '' AND tool_name = ?1
                 AND (status IN ('done', 'denied', 'running')
                     OR EXISTS (SELECT 1 FROM jobs WHERE jobs.id = job_steps.job_id AND jobs.status = 'failed'))",
                [tool],
            )?;
        }
        tx.execute(
            "UPDATE job_steps
             SET status = 'error',
                 external_status = CASE WHEN external_kind != '' THEN 'unknown' ELSE external_status END,
                 detail = CASE WHEN detail = '' THEN 'Durch App-Neustart unterbrochen.' ELSE detail END,
                 updated = ?1
             WHERE status = 'running'",
            params![now],
        )?;
        tx.execute(
            "UPDATE jobs
             SET status = 'failed',
                 current_step = 'Unterbrochen',
                 last_error = CASE WHEN last_error = '' THEN 'Die App wurde beendet, während der Auftrag lief.' ELSE last_error END,
                 updated = ?1
             WHERE status IN ('running', 'waiting')",
            params![now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn checkpoint(&self, job_id: i64) -> Result<Option<Checkpoint>> {
        let conn = self.conn.lock().unwrap();
        let data: Option<String> = conn
            .query_row(
                "SELECT checkpoint FROM job_endurance WHERE job_id = ?1",
                [job_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(data.as_deref().map(serde_json::from_str).transpose()?)
    }

    pub fn save_checkpoint(&self, job_id: i64, checkpoint: &Checkpoint) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE job_endurance SET checkpoint = ?1 WHERE job_id = ?2",
            params![serde_json::to_string(checkpoint)?, job_id],
        )?;
        anyhow::ensure!(
            changed == 1,
            "Zwischenstand konnte nicht gespeichert werden."
        );
        Ok(())
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn create_job(
        &self,
        kind: &str,
        title: &str,
        prompt: &str,
        attachments_json: &str,
        current_step: &str,
        retry_of: Option<i64>,
        now: i64,
    ) -> Result<i64> {
        self.create_job_with_checkpoint(
            kind,
            title,
            prompt,
            attachments_json,
            current_step,
            retry_of,
            now,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_job_with_checkpoint(
        &self,
        kind: &str,
        title: &str,
        prompt: &str,
        attachments_json: &str,
        current_step: &str,
        retry_of: Option<i64>,
        now: i64,
        checkpoint: Option<&Checkpoint>,
    ) -> Result<i64> {
        anyhow::ensure!(
            (kind == "endurance") == checkpoint.is_some(),
            "Ungültiger Ausdauer-Auftrag."
        );
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO jobs (kind, title, prompt, attachments_json, status, current_step, last_error, retry_of, created, updated)
             VALUES (?1, ?2, ?3, ?4, 'running', ?5, '', ?6, ?7, ?7)",
            params![kind, title, prompt, attachments_json, current_step, retry_of, now],
        )?;
        let id = tx.last_insert_rowid();
        if let Some(state) = checkpoint {
            tx.execute(
                "INSERT INTO job_endurance (job_id, checkpoint) VALUES (?1, ?2)",
                params![id, serde_json::to_string(state)?],
            )?;
        }
        if let Some(previous_id) = retry_of {
            let changed = tx.execute(
                "UPDATE jobs SET status = 'retried' WHERE id = ?1 AND status = 'failed'
                 AND NOT EXISTS (SELECT 1 FROM job_steps WHERE job_id = ?1 AND external_status = 'unknown')",
                [previous_id],
            )?;
            if changed == 0 {
                anyhow::bail!("Dieser Auftrag kann nicht mehr wiederholt werden.");
            }
            // Nur die letzten Leseergebnisse und tatsächliche Ablehnungen übernehmen.
            // Keine offenen Freigaben, laufenden Schritte oder früheren Zustimmungen kopieren.
            if checkpoint.is_some() {
                tx.execute(
                    "INSERT INTO job_steps (job_id, step_key, tool_name, label, args_json, status,
                                             external_kind, external_status, external_ref, detail, created, updated)
                     SELECT ?1, 'context-' || id, tool_name, label, args_json, status,
                            external_kind, external_status, external_ref, detail, created, updated
                     FROM job_steps WHERE job_id = ?2 AND (
                         (status = 'denied' AND detail = 'Freigabe abgelehnt oder abgelaufen.') OR
                         id IN (SELECT id FROM job_steps WHERE job_id = ?2 AND status = 'done'
                             AND external_kind = '' ORDER BY id DESC LIMIT 16))
                     ORDER BY id", params![id, previous_id],
                )?;
            }
            tx.execute(
                "INSERT INTO job_steps (job_id, step_key, tool_name, label, args_json, status,
                                         external_kind, external_status, external_ref, detail, created, updated)
                 SELECT ?1, 'inherited-' || id, tool_name, label, args_json, 'skipped',
                        external_kind, external_status, external_ref, detail, created, updated
                 FROM job_steps WHERE job_id = ?2
                 AND external_status IN ('succeeded', 'confirmed_done', 'user_skip')",
                params![id, previous_id],
            )?;
        }
        // Älteste Aufträge aufräumen, damit die Tabelle kompakt bleibt.
        let mut stmt = tx.prepare(
            "SELECT id FROM jobs WHERE id != ?2 AND status NOT IN ('running', 'waiting')
             AND NOT EXISTS (SELECT 1 FROM job_steps WHERE job_id = jobs.id AND external_status = 'unknown')
             ORDER BY CASE WHEN kind = 'endurance' AND status = 'failed' THEN 0 ELSE 1 END,
                      updated DESC, id DESC LIMIT -1 OFFSET ?1",
        )?;
        let obsolete = stmt
            .query_map([MAX_STORED_JOBS - 1, id], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        for old_id in obsolete {
            tx.execute("DELETE FROM job_steps WHERE job_id = ?1", [old_id])?;
            tx.execute("DELETE FROM job_endurance WHERE job_id = ?1", [old_id])?;
            tx.execute("DELETE FROM jobs WHERE id = ?1", [old_id])?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn update_job_state(
        &self,
        job_id: i64,
        status: &str,
        current_step: &str,
        last_error: &str,
        now: i64,
    ) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE jobs SET status = ?1, current_step = ?2, last_error = ?3, updated = ?4 WHERE id = ?5",
            params![status, current_step, last_error, now, job_id],
        )?;
        if status == "failed" {
            tx.execute(
                "UPDATE job_steps SET status = 'error', detail = 'Ausführung unterbrochen.', updated = ?1
                 WHERE job_id = ?2 AND status = 'running'",
                params![now, job_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_job_step_label(
        &self,
        job_id: i64,
        status: &str,
        current_step: &str,
        now: i64,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE jobs SET status = ?1, current_step = ?2, updated = ?3 WHERE id = ?4",
            params![status, current_step, now, job_id],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_job_step(
        &self,
        job_id: i64,
        step_key: &str,
        tool_name: &str,
        label: &str,
        args_json: &str,
        status: &str,
        external_kind: &str,
        external_status: &str,
        external_ref: &str,
        detail: &str,
        now: i64,
    ) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM job_steps WHERE job_id = ?1 AND step_key = ?2",
                params![job_id, step_key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            conn.execute(
                "UPDATE job_steps
                 SET status = ?1, external_status = CASE WHEN ?2 != '' THEN ?2 ELSE external_status END,
                     external_ref = CASE WHEN ?3 != '' THEN ?3 ELSE external_ref END,
                     detail = ?4, updated = ?5
                 WHERE id = ?6",
                params![status, external_status, external_ref, detail, now, id],
            )?;
            Ok(id)
        } else {
            conn.execute(
                "INSERT INTO job_steps
                 (job_id, step_key, tool_name, label, args_json, status, external_kind, external_status, external_ref, detail, created, updated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
                params![
                    job_id,
                    step_key,
                    tool_name,
                    label,
                    args_json,
                    status,
                    external_kind,
                    external_status,
                    external_ref,
                    detail,
                    now
                ],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }

    pub fn update_job_step_external(
        &self,
        step: &JobStepRow,
        external_status: &str,
        external_ref: &str,
        detail: &str,
        now: i64,
    ) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute(
            "UPDATE job_steps
             SET external_status = ?1,
                 external_ref = CASE WHEN ?1 = 'unknown' OR ?2 != '' THEN ?2 ELSE external_ref END,
                 detail = ?3,
                 updated = ?4
             WHERE id = ?5 AND job_id = ?6 AND status != 'running' AND external_status = 'unknown'
             AND (?1 != 'unknown' OR updated <= ?4)
             AND EXISTS (SELECT 1 FROM jobs WHERE jobs.id = job_steps.job_id AND jobs.status = 'failed')",
            params![external_status, external_ref, detail, now, step.id, step.job_id],
        )?;
        Ok(changed > 0)
    }

    pub fn get_job(&self, job_id: i64) -> Result<Option<JobRow>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .query_row(
                "SELECT id, kind, title, prompt, attachments_json, status, current_step, last_error, retry_of, created, updated
                 FROM jobs WHERE id = ?1",
                [job_id],
                |r| {
                    Ok(JobRow {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        title: r.get(2)?,
                        prompt: r.get(3)?,
                        attachments_json: r.get(4)?,
                        status: r.get(5)?,
                        current_step: r.get(6)?,
                        last_error: r.get(7)?,
                        retry_of: r.get(8)?,
                        created: r.get(9)?,
                        updated: r.get(10)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn list_jobs(&self, limit: usize) -> Result<Vec<JobRow>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, kind, title, prompt, attachments_json, status, current_step, last_error, retry_of, created, updated
             FROM jobs
             ORDER BY CASE WHEN status IN ('running', 'waiting') THEN 0
                           WHEN EXISTS (SELECT 1 FROM job_steps WHERE job_id = jobs.id AND external_status = 'unknown') THEN 1
                           WHEN kind = 'endurance' AND status = 'failed' THEN 2
                           ELSE 3 END,
                      updated DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([limit as i64], |r| {
                Ok(JobRow {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    title: r.get(2)?,
                    prompt: r.get(3)?,
                    attachments_json: r.get(4)?,
                    status: r.get(5)?,
                    current_step: r.get(6)?,
                    last_error: r.get(7)?,
                    retry_of: r.get(8)?,
                    created: r.get(9)?,
                    updated: r.get(10)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn job_steps(&self, job_id: i64) -> Result<Vec<JobStepRow>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, job_id, step_key, tool_name, label, args_json, status, external_kind, external_status, external_ref, detail, created, updated
             FROM job_steps WHERE job_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map([job_id], |r| {
                Ok(JobStepRow {
                    id: r.get(0)?,
                    job_id: r.get(1)?,
                    step_key: r.get(2)?,
                    tool_name: r.get(3)?,
                    label: r.get(4)?,
                    args_json: r.get(5)?,
                    status: r.get(6)?,
                    external_kind: r.get(7)?,
                    external_status: r.get(8)?,
                    external_ref: r.get(9)?,
                    detail: r.get(10)?,
                    created: r.get(11)?,
                    updated: r.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use crate::db::Db;

    #[test]
    fn interrupted_jobs_and_external_steps_recover_to_uncertain_on_restart() {
        let db = Db::memory().unwrap();
        let job_id = db
            .create_job(
                "chat",
                "Mail senden",
                "Sende Mail an Max",
                "[]",
                "E-Mail senden",
                None,
                100,
            )
            .unwrap();
        db.record_job_step(
            job_id,
            "call-1",
            "send_gmail",
            "E-Mail senden",
            r#"{"to":"max@example.com","subject":"Angebot"}"#,
            "running",
            "email",
            "unknown",
            "",
            "",
            101,
        )
        .unwrap();
        db.recover_interrupted_jobs(200).unwrap();
        let job = db.get_job(job_id).unwrap().unwrap();
        assert_eq!(job.status, "failed");
        assert!(!job.last_error.is_empty());
        let steps = db.job_steps(job_id).unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].status, "error");
        assert_eq!(steps[0].external_status, "unknown");
    }

    #[test]
    fn late_status_probe_cannot_update_another_jobs_step_or_replace_newer_evidence() {
        let db = Db::memory().unwrap();
        let job = db
            .create_job("chat", "Datei", "Datei bearbeiten", "[]", "", None, 100)
            .unwrap();
        db.record_job_step(
            job,
            "write",
            "write_text_file",
            "Datei ändern",
            "{}",
            "error",
            "file",
            "unknown",
            "",
            "Unterbrochen",
            101,
        )
        .unwrap();
        db.update_job_state(job, "failed", "", "", 102).unwrap();
        let step = db.job_steps(job).unwrap().remove(0);
        assert!(db
            .update_job_step_external(&step, "unknown", "Datei", "Neuer Hinweis", 104)
            .unwrap());
        assert!(!db
            .update_job_step_external(&step, "unknown", "", "Alter Hinweis", 103)
            .unwrap());
        let mut unrelated = step.clone();
        unrelated.job_id += 1;
        assert!(!db
            .update_job_step_external(&unrelated, "user_skip", "", "", 105)
            .unwrap());
        let current = db.job_steps(job).unwrap().remove(0);
        assert_eq!(current.detail, "Neuer Hinweis");
        assert_eq!(current.external_status, "unknown");
        assert!(db
            .update_job_step_external(&current, "unknown", "", "Datei nicht gefunden", 106)
            .unwrap());
        assert!(db.job_steps(job).unwrap()[0].external_ref.is_empty());
    }

    #[test]
    fn completed_local_writes_from_existing_jobs_are_inherited_on_retry() {
        let db = Db::memory().unwrap();
        let job = db
            .create_job("chat", "Notiz", "Notiz speichern", "[]", "", None, 100)
            .unwrap();
        db.record_job_step(
            job,
            "note",
            "add_note",
            "Notiz",
            r#"{"text":"  Eintrag  "}"#,
            "done",
            "",
            "",
            "",
            "Gespeichert",
            101,
        )
        .unwrap();
        db.update_job_state(job, "failed", "", "", 102).unwrap();
        db.recover_interrupted_jobs(103).unwrap();
        let plan = crate::jobs::prepare_retry(&db, job).unwrap();
        assert!(plan.skip_actions.contains(&crate::jobs::action_fingerprint(
            "add_note",
            &serde_json::json!({"text":"Eintrag"}),
        )));
        let retry = db
            .create_job("chat", "Notiz", "Notiz speichern", "[]", "", Some(job), 104)
            .unwrap();
        let inherited = db.job_steps(retry).unwrap().remove(0);
        assert_eq!(inherited.external_kind, "local");
        assert_eq!(inherited.external_status, "succeeded");
        assert_eq!(inherited.status, "skipped");
    }
}

#[cfg(test)]
mod endurance_tests {
    use super::*;
    use crate::agent::endurance::Limits;
    use crate::jobs::{action_fingerprint, prepare_retry};

    #[test]
    fn restart_preserves_progress_denials_and_duplicate_protection_across_resumes() {
        let db = Db::memory().unwrap();
        let limits = Limits {
            minutes: 30,
            tokens: 250_000,
        };
        let mut state = Checkpoint::new(limits, "local".into());
        let mut id = db
            .create_job_with_checkpoint(
                "endurance",
                "Recherche",
                "Frage",
                "[]",
                "Start",
                None,
                1,
                Some(&state),
            )
            .unwrap();
        state.plan = "Vergleichen und prüfen".into();
        db.save_checkpoint(id, &state).unwrap();
        db.record_job_step(
            id,
            "a",
            "calc",
            "Berechnet",
            "{}",
            "done",
            "",
            "",
            "",
            "12 + 4 = 16",
            2,
        )
        .unwrap();
        db.record_job_step(
            id,
            "b",
            "send_gmail",
            "E-Mail",
            "{}",
            "denied",
            "email",
            "confirmed_not_done",
            "",
            "Freigabe abgelehnt oder abgelaufen.",
            3,
        )
        .unwrap();
        db.record_job_step(
            id,
            "c",
            "add_note",
            "Notiz",
            r#"{"text":"Ergebnis"}"#,
            "done",
            "local",
            "succeeded",
            "",
            "Erledigt",
            4,
        )
        .unwrap();
        for now in [5, 10] {
            db.recover_interrupted_jobs(now).unwrap();
            let plan = prepare_retry(&db, id).unwrap();
            assert!(plan.retry_prompt.contains("12 + 4 = 16"));
            assert!(plan.prior_denials.contains("send_gmail"));
            assert!(plan.skip_actions.contains(&action_fingerprint(
                "add_note",
                &serde_json::json!({"text":"Ergebnis"})
            )));
            let saved = plan.endurance.unwrap();
            assert_eq!(saved.plan, state.plan);
            let previous = id;
            id = db
                .create_job_with_checkpoint(
                    "endurance",
                    "Recherche",
                    "Frage",
                    "[]",
                    "neu",
                    Some(previous),
                    now + 1,
                    Some(&saved),
                )
                .unwrap();
            assert!(prepare_retry(&db, previous).is_err());
        }
        db.record_job_step(
            id,
            "d",
            "send_gmail",
            "E-Mail",
            "{}",
            "running",
            "email",
            "unknown",
            "",
            "",
            20,
        )
        .unwrap();
        db.recover_interrupted_jobs(21).unwrap();
        assert!(prepare_retry(&db, id).is_err());
    }
}
