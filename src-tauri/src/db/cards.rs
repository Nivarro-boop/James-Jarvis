//! Lernkarten mit Wiederholungsplan (vereinfachtes SM-2), Tageszählung und Lernserie.
//! Gleiche Tabellen, Regeln und Grenzen wie im früheren C++-Kern (native/src/learn.cpp, native/src/db.cpp).

use super::{now, Db};
use anyhow::{bail, Result};
use chrono::{Duration, NaiveDate};
use rusqlite::{params, OptionalExtension, Row};
use serde_json::{json, Value};

pub const MAX_CARDS: i64 = 5000;
const SESSION_CARDS: i64 = 30;
const MIN_EASE: f64 = 1.3;
const MAX_INTERVAL: i64 = 3650;
const CARD_COLUMNS: &str = "id, deck, front, back, reps, lapses, due, interval_days";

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
                1 => 3,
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
        "fresh": reps == 0 && lapses == 0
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
                "SELECT ease, interval_days, reps, lapses, due FROM cards WHERE id = ?1",
                [id],
                |r| {
                    Ok(CardState {
                        ease: r.get(0)?,
                        interval: r.get(1)?,
                        reps: r.get(2)?,
                        lapses: r.get(3)?,
                        due: r.get(4)?,
                    })
                },
            )
            .optional()?;
        let Some(state) = state else { return Ok(None) };
        let next = schedule(state, grade, today);
        tx.execute(
            "UPDATE cards SET ease = ?2, interval_days = ?3, reps = ?4, lapses = ?5, due = ?6 WHERE id = ?1",
            params![id, next.ease, next.interval, next.reps, next.lapses, next.due],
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
            "SELECT deck, COUNT(*), SUM(due <= ?1), SUM(reps = 0 AND lapses = 0) FROM cards GROUP BY deck \
             ORDER BY SUM(due <= ?1) DESC, deck",
        )?;
        let list = rows
            .query_map([today], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (deck, count, open, fresh) in list {
            decks.push(json!({ "deck": deck, "total": count, "due": open, "fresh": fresh }));
            total += count;
            due += open;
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
            "decks": decks, "total": total, "due": due,
            "reviewed_today": reviewed, "correct_today": correct, "streak": streak
        }))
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
