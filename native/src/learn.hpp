// Lernen: Lernkarten mit Wiederholungsplan (vereinfachtes SM-2), Tageszählung und Lernserie.
#pragma once

#include <nlohmann/json.hpp>
#include <optional>
#include <string>

namespace james {

using json = nlohmann::json;
class Db;

/// Bewertung einer abgefragten Karte, von „wusste es nicht“ bis „sofort gewusst“.
enum class Grade { Again, Hard, Good, Easy };

/// "again", "hard", "good", "easy"; nullopt bei anderem Text.
std::optional<Grade> parse_grade(const std::string& text);
/// Deutsches Wort für die Bewertung, z. B. „gut“.
std::string grade_word(Grade grade);

/// Lernstand einer Karte. `due` und alle Tage sind fortlaufende Tagesnummern (Tage seit 1970-01-01).
struct CardState {
  double ease = 2.5;
  long long interval = 0;
  long long reps = 0;
  long long lapses = 0;
  long long due = 0;
};

constexpr double kMinEase = 1.3;
constexpr long long kMaxInterval = 3650;

/// Nächster Lernstand nach einer Bewertung am Tag `today`.
/// Nochmal: heute erneut, Abstand zurück auf null. Schwer: kleiner Schritt. Gut: 1, 3, dann Abstand × Leichtigkeit.
/// Leicht: größerer Schritt, die Karte wird leichter.
CardState schedule(CardState card, Grade grade, long long today);

/// Tagesnummer zu "YYYY-MM-DD"; nullopt bei ungültigem Datum.
std::optional<long long> day_number(const std::string& iso);
/// Heutiges Datum (Ortszeit) als Tagesnummer.
long long today_number();
/// "YYYY-MM-DD" zu einer Tagesnummer.
std::string day_text(long long day);
/// „heute“, „morgen“ oder „in 5 Tagen“.
std::string due_phrase(long long due, long long today);

/// Fällige Karten eines Stapels (leer = alle Stapel) samt Übersicht, wie sie das Lernkarten-Panel zeigt.
json flashcard_session(Db& db, const std::string& deck, long long today);

}  // namespace james
