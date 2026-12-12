//! Lernkarten mit Wiederholungsplan (vereinfachtes SM-2), Tageszählung und Lernserie.
//! Gleiche Tabellen, Regeln und Grenzen wie im früheren C++-Kern (native/src/learn.cpp, native/src/db.cpp).

use super::{now, Db};
use anyhow::{bail, Result};
use chrono::{Duration, NaiveDate};
use rusqlite::{params, OptionalExtension, Row};
use serde_json::{json, Value};

pub const MAX_CARDS: i64 = 5000;
const SESSION_CARDS: i64 = 30;
/// Höchster Schwächewert einer Karte; jedes „Gewusst“ zieht einen Punkt ab.
const MAX_WEAK: i64 = 5;
const MIN_EASE: f64 = 1.3;
const MAX_INTERVAL: i64 = 3650;
const CARD_COLUMNS: &str = "id, deck, front, back, reps, lapses, due, interval_days, weak";

/// Ältere Datenbanken bekommen die Spalte für Schwächen. Wer eine Karte schon einmal nicht wusste, beginnt mit 1.
pub(crate) fn migrate(conn: &rusqlite::Connection) -> Result<()> {
    let has_weak: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('cards') WHERE name='weak')",
        [],
        |row| row.get(0),
    )?;
    if !has_weak {
        conn.execute_batch(
            "ALTER TABLE cards ADD COLUMN weak INTEGER NOT NULL DEFAULT 0;
             UPDATE cards SET weak = 1 WHERE lapses > 0;",
        )?;
    }
    Ok(())
}

/// Neuer Schwächewert nach einer Bewertung: „Nochmal“ erhöht, „Gut“ und „Leicht“ senken, „Schwer“ lässt ihn stehen.
pub fn weak_after(weak: i64, grade: Grade) -> i64 {
    match grade {
        Grade::Again => (weak + 1).min(MAX_WEAK),
        Grade::Hard => weak,
        Grade::Good | Grade::Easy => (weak - 1).max(0),
    }
}

/// Bewertung einer abgefragten Karte, von „wusste es nicht“ bis „sofort gewusst“.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    Again,
    Hard,
    Good,
    Easy,
}

impl Grade {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "again" => Some(Self::Again),
            "hard" => Some(Self::Hard),
            "good" => Some(Self::Good),
            "easy" => Some(Self::Easy),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Again => "nochmal",
            Self::Hard => "schwer",
            Self::Good => "gut",
            Self::Easy => "leicht",
        }
    }
}

/// Lernstand einer Karte. `due` und alle Tage sind Tagesnummern (Tage seit 1970-01-01).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardState {
    pub ease: f64,
    pub interval: i64,
    pub reps: i64,
    pub lapses: i64,
    pub due: i64,
}

impl Default for CardState {
    fn default() -> Self {
        Self {
            ease: 2.5,
            interval: 0,
            reps: 0,
            lapses: 0,
            due: 0,
        }
    }
}

/// Nächster Lernstand nach einer Bewertung am Tag `today`.
/// Nochmal: heute erneut, Abstand zurück auf null. Schwer: kleiner Schritt. Gut: 1, 3, dann Abstand × Leichtigkeit.
/// Leicht: größerer Schritt, die Karte wird leichter.
pub fn schedule(mut card: CardState, grade: Grade, today: i64) -> CardState {
    let grow = |card: &CardState, factor: f64| {
        (card.interval + 1).max((card.interval as f64 * factor).round() as i64)
    };
    match grade {
        Grade::Again => {
            card.lapses += 1;
            card.reps = 0;
            card.interval = 0;
            card.ease = MIN_EASE.max(card.ease - 0.2);
        }
        Grade::Hard => {
            card.interval = if card.reps == 0 { 1 } else { grow(&card, 1.2) };
            card.ease = MIN_EASE.max(card.ease - 0.15);
            card.reps += 1;
        }
        Grade::Good => {
            card.interval = match card.reps {
                0 => 1,
                1 if card.interval <= 1 => 3,
                _ => grow(&card, card.ease),
            };
            card.reps += 1;
        }
        Grade::Easy => {
            card.interval = if card.reps == 0 {
                4
            } else {
                grow(&card, card.ease * 1.3)
            };
            card.ease += 0.15;
            card.reps += 1;
        }
    }
    card.interval = card.interval.min(MAX_INTERVAL);
    card.due = today + card.interval;
    card
}

fn epoch() -> NaiveDate {
    NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()
}

pub fn day_number(date: NaiveDate) -> i64 {
    (date - epoch()).num_days()
}

pub fn today_number() -> i64 {
    day_number(chrono::Local::now().date_naive())
}

pub fn day_text(day: i64) -> String {
    (epoch() + Duration::days(day))
        .format("%Y-%m-%d")
        .to_string()
}

/// „heute“, „morgen“ oder „in 5 Tagen“.
pub fn due_phrase(due: i64, today: i64) -> String {
    match due - today {
        days if days <= 0 => "heute".into(),
        1 => "morgen".into(),
        days => format!("in {days} Tagen"),
    }
}

fn card_json(row: &Row, today: i64) -> rusqlite::Result<Value> {
    let (reps, lapses, due): (i64, i64, i64) = (row.get(4)?, row.get(5)?, row.get(6)?);
    Ok(json!({
        "id": row.get::<_, i64>(0)?,
        "deck": row.get::<_, String>(1)?,
        "front": row.get::<_, String>(2)?,
        "back": row.get::<_, String>(3)?,
        "reps": reps,
        "interval": row.get::<_, i64>(7)?,
        "due": day_text(due),
        "overdue": today - due,
        "fresh": reps == 0 && lapses == 0,
        "weak": row.get::<_, i64>(8)?
    }))
}

impl Db {
    /// Legt Karten an, fällig ab `today`. Eine schon vorhandene Vorderseite im selben Stapel wird übersprungen.
    pub fn add_cards(&self, deck: &str, cards: &[(String, String)], today: i64) -> Result<usize> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let existing: i64 = tx.query_row("SELECT COUNT(*) FROM cards", [], |r| r.get(0))?;
        let created = now();
        let mut added = 0i64;
        for (front, back) in cards {
            let known: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM cards WHERE deck = ?1 AND lower(front) = lower(?2))",
                params![deck, front],
                |r| r.get(0),
            )?;
            if known {
                continue;
            }
            if existing + added >= MAX_CARDS {
                bail!("Es gibt schon {MAX_CARDS} Lernkarten. Bitte zuerst einen Stapel löschen.");
            }
            tx.execute(
                "INSERT INTO cards (deck, front, back, due, created) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![deck, front, back, today, created],
            )?;
            added += 1;
        }
        tx.commit()?;
        Ok(added as usize)
    }

    pub fn due_cards(&self, today: i64, deck: &str, limit: i64) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut rows = conn.prepare(&format!(
            "SELECT {CARD_COLUMNS} FROM cards WHERE due <= ?1 AND (?2 = '' OR deck = ?2) ORDER BY due, id LIMIT ?3"
        ))?;
        let list = rows
            .query_map(params![today, deck, limit], |r| card_json(r, today))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }

    /// Bewertet eine Karte; None, wenn es sie nicht gibt. Das Ergebnis enthält „next“ (z. B. „in 3 Tagen“).
    pub fn grade_card(&self, id: i64, grade: Grade, today: i64) -> Result<Option<Value>> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let state = tx
            .query_row(
                "SELECT ease, interval_days, reps, lapses, due, weak FROM cards WHERE id = ?1",
                [id],
                |r| {
                    Ok((
                        CardState {
                            ease: r.get(0)?,
                            interval: r.get(1)?,
                            reps: r.get(2)?,
                            lapses: r.get(3)?,
                            due: r.get(4)?,
                        },
                        r.get::<_, i64>(5)?,
                    ))
                },
            )
            .optional()?;
        let Some((state, weak)) = state else {
            return Ok(None);
        };
        let next = schedule(state, grade, today);
        tx.execute(
            "UPDATE cards SET ease = ?2, interval_days = ?3, reps = ?4, lapses = ?5, due = ?6, weak = ?7 WHERE id = ?1",
            params![
                id,
                next.ease,
                next.interval,
                next.reps,
                next.lapses,
                next.due,
                weak_after(weak, grade)
            ],
        )?;
        tx.execute(
            "INSERT INTO study_days (day, reviews, correct) VALUES (?1, 1, ?2) \
             ON CONFLICT(day) DO UPDATE SET reviews = reviews + 1, correct = correct + ?2",
            params![today, if grade == Grade::Again { 0 } else { 1 }],
        )?;
        let mut card = tx.query_row(
            &format!("SELECT {CARD_COLUMNS} FROM cards WHERE id = ?1"),
            [id],
            |r| card_json(r, today),
        )?;
        tx.commit()?;
        card["next"] = json!(due_phrase(next.due, today));
        Ok(Some(card))
    }

    /// Stapel, Fälligkeiten, heute wiederholte Karten und Lernserie, wie das Lernkarten-Panel sie zeigt.
    pub fn study_stats(&self, today: i64) -> Result<Value> {
        let conn = self.conn.lock().unwrap();
        let mut decks = Vec::new();
        let (mut total, mut due) = (0i64, 0i64);
        let mut rows = conn.prepare(
            "SELECT deck, COUNT(*), SUM(due <= ?1), SUM(reps = 0 AND lapses = 0), SUM(weak > 0) FROM cards GROUP BY deck \
             ORDER BY SUM(due <= ?1) DESC, deck",
        )?;
        let list = rows
            .query_map([today], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut weak = 0i64;
        for (deck, count, open, fresh, shaky) in list {
            decks.push(
                json!({ "deck": deck, "total": count, "due": open, "fresh": fresh, "weak": shaky }),
            );
            total += count;
            due += open;
            weak += shaky;
        }
        let (reviewed, correct): (i64, i64) = conn
            .query_row(
                "SELECT reviews, correct FROM study_days WHERE day = ?1",
                [today],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or((0, 0));
        // Serie: aufeinanderfolgende Lerntage bis heute. Wer heute noch nicht gelernt hat, verliert die Serie erst morgen.
        let mut days = conn.prepare(
            "SELECT day FROM study_days WHERE reviews > 0 AND day <= ?1 ORDER BY day DESC",
        )?;
        let list = days
            .query_map([today], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (mut streak, mut expected) = (0i64, today);
        for day in list {
            if streak == 0 && day == today - 1 {
                expected = today - 1;
            }
            if day != expected {
                break;
            }
            streak += 1;
            expected -= 1;
        }
        Ok(json!({
            "decks": decks, "total": total, "due": due, "weak": weak,
            "reviewed_today": reviewed, "correct_today": correct, "streak": streak
        }))
    }

    /// Schwächen: Karten, die zuletzt nicht gewusst wurden, auch wenn sie noch nicht fällig sind. Die schwächsten zuerst.
    pub fn weak_cards(&self, today: i64, deck: &str, limit: i64) -> Result<Vec<Value>> {
        let conn = self.conn.lock().unwrap();
        let mut rows = conn.prepare(&format!(
            "SELECT {CARD_COLUMNS} FROM cards WHERE weak > 0 AND (?1 = '' OR deck = ?1) \
             ORDER BY weak DESC, ease, due, id LIMIT ?2"
        ))?;
        let list = rows
            .query_map(params![deck, limit], |r| card_json(r, today))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(list)
    }

    /// Falsche Antworten aus Quiz und Erklär-Modus als Lernkarten merken: neue Karten sind sofort fällig und
    /// zählen als Schwäche; eine schon vorhandene Karte wird schwächer und wieder fällig.
    /// Liefert (neu angelegt, schon vorhanden).
    pub fn add_mistakes(
        &self,
        deck: &str,
        cards: &[(String, String)],
        today: i64,
    ) -> Result<(usize, usize)> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let existing: i64 = tx.query_row("SELECT COUNT(*) FROM cards", [], |r| r.get(0))?;
        let created = now();
        let (mut added, mut known) = (0usize, 0usize);
        for (front, back) in cards {
            let updated = tx.execute(
                "UPDATE cards SET weak = MIN(weak + 1, ?3), due = MIN(due, ?4) \
                 WHERE deck = ?1 AND lower(front) = lower(?2)",
                params![deck, front, MAX_WEAK, today],
            )?;
            if updated > 0 {
                known += 1;
                continue;
            }
            if existing + added as i64 >= MAX_CARDS {
                bail!("Es gibt schon {MAX_CARDS} Lernkarten. Bitte zuerst einen Stapel löschen.");
            }
            tx.execute(
                "INSERT INTO cards (deck, front, back, due, created, weak) VALUES (?1, ?2, ?3, ?4, ?5, 1)",
                params![deck, front, back, today, created],
            )?;
            added += 1;
        }
        tx.commit()?;
        Ok((added, known))
    }

    pub fn delete_deck(&self, deck: &str) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute("DELETE FROM cards WHERE deck = ?1", [deck])?)
    }

    /// Fällige Karten eines Stapels (leer = alle Stapel) samt Übersicht, wie sie das Lernkarten-Panel zeigt.
    pub fn flashcard_session(&self, deck: &str, today: i64) -> Result<Value> {
        Ok(
            json!({ "deck": deck, "cards": self.due_cards(today, deck, SESSION_CARDS)?, "stats": self.study_stats(today)? }),
        )
    }

    /// Freie Runde ohne Bewertung, auch mit noch nicht fälligen Karten.
    pub fn practice_session(&self, deck: &str, today: i64) -> Result<Value> {
        let cards = {
            let conn = self.conn.lock().unwrap();
            let mut query = conn.prepare(&format!(
                "SELECT {CARD_COLUMNS} FROM cards WHERE (?1 = '' OR deck = ?1) ORDER BY random() LIMIT ?2"
            ))?;
            let rows = query.query_map(params![deck, SESSION_CARDS], |r| card_json(r, today))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        Ok(json!({
            "deck": deck, "mode": "practice", "cards": cards, "stats": self.study_stats(today)?
        }))
    }

    /// Wie [`Self::flashcard_session`], aber mit den Schwächen statt der fälligen Karten.
    pub fn weak_session(&self, deck: &str, today: i64) -> Result<Value> {
        Ok(json!({
            "deck": deck, "mode": "weak",
            "cards": self.weak_cards(today, deck, SESSION_CARDS)?, "stats": self.study_stats(today)?
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn practice_samples_a_deck_without_changing_reviews() {
        let db = Db::memory().unwrap();
        let today = today_number();
        let cards = (0..35)
            .map(|i| (i.to_string(), "Antwort".to_string()))
            .collect::<Vec<_>>();
        db.add_cards("A", &cards, today + 3).unwrap();
        db.add_cards("B", &cards, today).unwrap();
        let before = db.study_stats(today).unwrap();
        let session = db.practice_session("A", today).unwrap();
        assert_eq!(session["mode"], "practice");
        let sample = session["cards"].as_array().unwrap();
        assert_eq!(sample.len(), 30);
        assert!(sample
            .iter()
            .all(|c| c["deck"] == "A" && c["overdue"] == -3));
        assert_eq!(session["stats"], before);
        assert_eq!(db.practice_session("C", today).unwrap()["cards"], json!([]));
        assert_eq!(
            db.practice_session("", today).unwrap()["cards"]
                .as_array()
                .unwrap()
                .len(),
            30
        );
    }

    #[test]
    fn schedule_follows_simplified_sm2() {
        let today = 20_000;
        let first = schedule(CardState::default(), Grade::Good, today);
        assert_eq!((first.interval, first.reps, first.due), (1, 1, today + 1));
        let second = schedule(first, Grade::Good, today);
        assert_eq!(second.interval, 3);
        let third = schedule(second, Grade::Good, today);
        assert_eq!(third.interval, 8); // round(3 × 2.5)
        let again = schedule(third, Grade::Again, today);
        assert_eq!(
            (again.interval, again.reps, again.lapses, again.due),
            (0, 0, 1, today)
        );
        assert!((again.ease - 2.3).abs() < 1e-9);
        let easy = schedule(CardState::default(), Grade::Easy, today);
        assert_eq!(easy.interval, 4);
        // Nach einem leichten Einstieg darf „Gut“ den Abstand nicht von 4 auf 3 verkürzen.
        assert_eq!(schedule(easy, Grade::Good, easy.due).interval, 11);
        let mut hard = CardState {
            ease: 1.35,
            ..CardState::default()
        };
        hard = schedule(hard, Grade::Hard, today);
        assert_eq!((hard.interval, hard.ease), (1, MIN_EASE));
        let long = schedule(
            CardState {
                interval: 3000,
                reps: 9,
                ..CardState::default()
            },
            Grade::Easy,
            today,
        );
        assert_eq!(long.interval, MAX_INTERVAL);
        assert_eq!(
            day_text(day_number(NaiveDate::from_ymd_opt(2026, 11, 25).unwrap())),
            "2026-11-25"
        );
        assert_eq!(due_phrase(today + 5, today), "in 5 Tagen");
    }

    #[test]
    fn cards_skip_duplicates_and_count_streaks() {
        let db = Db::memory().unwrap();
        let today = today_number();
        let cards = vec![
            ("Hund".to_string(), "perro".to_string()),
            ("hund".to_string(), "doppelt".to_string()),
        ];
        assert_eq!(db.add_cards("Spanisch", &cards, today).unwrap(), 1);
        let due = db.due_cards(today, "", 30).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0]["fresh"], true);
        let graded = db
            .grade_card(due[0]["id"].as_i64().unwrap(), Grade::Good, today)
            .unwrap()
            .unwrap();
        assert_eq!(graded["next"], "morgen");
        assert!(db.grade_card(999, Grade::Good, today).unwrap().is_none());
        let stats = db.study_stats(today).unwrap();
        assert_eq!(
            (
                stats["total"].as_i64(),
                stats["due"].as_i64(),
                stats["reviewed_today"].as_i64(),
                stats["streak"].as_i64()
            ),
            (Some(1), Some(0), Some(1), Some(1))
        );
        // Gestern gelernt, heute noch nicht: Serie bleibt.
        let tomorrow = today + 1;
        assert_eq!(db.study_stats(tomorrow).unwrap()["streak"], 1);
        assert_eq!(db.study_stats(tomorrow + 1).unwrap()["streak"], 0);
        assert_eq!(db.delete_deck("Spanisch").unwrap(), 1);
    }

    #[test]
    fn mistakes_become_weak_cards_until_they_are_known() {
        let db = Db::memory().unwrap();
        let today = today_number();
        let quiz = vec![("Hauptstadt der Schweiz?".to_string(), "Bern".to_string())];
        assert_eq!(db.add_mistakes("Geografie", &quiz, today).unwrap(), (1, 0));
        assert_eq!(db.add_mistakes("Geografie", &quiz, today).unwrap(), (0, 1));
        let weak = db.weak_cards(today, "", 30).unwrap();
        assert_eq!((weak.len(), weak[0]["weak"].as_i64()), (1, Some(2)));
        assert_eq!(db.study_stats(today).unwrap()["weak"], 1);
        let id = weak[0]["id"].as_i64().unwrap();
        db.grade_card(id, Grade::Good, today).unwrap();
        assert_eq!(db.weak_cards(today, "", 30).unwrap()[0]["weak"], 1);
        db.grade_card(id, Grade::Easy, today).unwrap();
        assert!(db.weak_cards(today, "Geografie", 30).unwrap().is_empty());
        // Wieder nicht gewusst: zurück in den Schwächen, auch ohne Fälligkeit.
        db.grade_card(id, Grade::Again, today).unwrap();
        let session = db.weak_session("Geografie", today + 30).unwrap();
        assert_eq!(session["mode"], "weak");
        assert_eq!(session["cards"].as_array().unwrap().len(), 1);
        assert_eq!(weak_after(MAX_WEAK, Grade::Again), MAX_WEAK);
        assert_eq!(weak_after(2, Grade::Hard), 2);
        assert_eq!(weak_after(0, Grade::Good), 0);
    }

    #[test]
    fn old_databases_get_the_weak_column() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE cards (id INTEGER PRIMARY KEY, deck TEXT NOT NULL, front TEXT NOT NULL, back TEXT NOT NULL, \
             ease REAL NOT NULL DEFAULT 2.5, interval_days INTEGER NOT NULL DEFAULT 0, reps INTEGER NOT NULL DEFAULT 0, \
             lapses INTEGER NOT NULL DEFAULT 0, due INTEGER NOT NULL, created TEXT NOT NULL);
             INSERT INTO cards (deck, front, back, due, created, lapses) VALUES ('a', 'x', 'y', 0, '', 2), ('a', 'z', 'w', 0, '', 0);",
        )
        .unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let weak: i64 = conn
            .query_row("SELECT SUM(weak) FROM cards", [], |r| r.get(0))
            .unwrap();
        assert_eq!(weak, 1);
    }
}
