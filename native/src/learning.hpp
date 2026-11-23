// Selbstlernen nach dem Vorbild von Hermes Agent: Fähigkeiten aus Erfahrung, regelmäßige Selbstprüfung
// („Gehört das ins Gedächtnis oder wird es eine Fähigkeit?“), Suche in alten Gesprächen und Routinen.
#pragma once

#include <string>
#include <utility>
#include <vector>

#include "agent.hpp"
#include "db.hpp"

namespace james {

inline constexpr size_t kSkillNameMax = 60;
inline constexpr size_t kSkillWhenMax = 240;
inline constexpr size_t kSkillStepsMax = 2500;
inline constexpr size_t kSkillsPromptBudget = 3000;
/// Spätestens nach so vielen Nutzerfragen prüft James, ob er etwas lernen sollte.
inline constexpr int kLearnEveryTurns = 6;

/// Geprüfte Fähigkeit: Name, wann sie passt, und die Schritte.
struct SkillDraft {
  std::string name, use_when, steps;
};

/// Säubert eine Fähigkeit aus Werkzeug oder Selbstprüfung. Wirft `Error` bei leeren, zu langen oder geheimen Inhalten.
SkillDraft clean_skill(const json& raw);
/// Enthält der Text vermutlich ein Passwort, einen Schlüssel oder Zahlungsdaten?
bool looks_secret(const std::string& text);
/// Übersicht der Fähigkeiten für den Systemprompt: nur Name und Einsatzzweck; die Schritte lädt use_skill.
std::string skills_prompt(const json& skills);

/// Suchwörter: höchstens 5, je mindestens 3 Zeichen, ohne Füllwörter.
std::vector<std::string> search_words(const std::string& query);
/// Ausschnitt rund um das erste gefundene Wort, an UTF-8-Grenzen geschnitten.
std::string snippet(const std::string& text, const std::vector<std::string>& words, size_t radius);

/// Tage einer Routine: „täglich“, „werktags“, „wochenende“ oder „mo,mi,fr“. Bitmaske Mo=1 … So=64. Wirft `Error`.
int parse_days(const std::string& text);
std::string days_text(int mask);
/// Nächster Lauf (Unix-Sekunden, Ortszeit) strikt nach `after`. Wirft `Error` bei ungültiger Uhrzeit oder Maske.
long long next_routine_run(const std::string& at, int days, long long after);

/// Lohnt sich eine Selbstprüfung? Nach Aufgaben mit mehreren Werkzeugen, nach Korrekturen oder regelmäßig.
bool should_reflect(size_t tool_calls, int turns_since, const std::string& user_text);
/// Kompakter Verlauf ab `from` für die Selbstprüfung: Fragen, Werkzeuge mit Kurzergebnis, Antworten.
std::string learning_transcript(const std::vector<Msg>& messages, size_t from, size_t max_bytes);
/// Auftrag an das Modell für die Selbstprüfung.
std::string reflection_prompt(const std::string& transcript, const json& skills, const std::vector<std::pair<long long, std::string>>& memory);

struct Learned {
  std::vector<std::string> facts;
  std::vector<SkillDraft> skills;
};
/// Liest die Antwort der Selbstprüfung: höchstens 3 Fakten und 2 Fähigkeiten, Geheimes und Ungültiges fällt weg.
Learned parse_reflection(const json& answer);
/// Speichert Gelerntes: neue Fakten (ohne Doppelte, höchstens 150 insgesamt) und Fähigkeiten. Liefert, was neu ist:
/// {"facts": [...], "skills": [{"name", "created"}]}.
json apply_learning(Db& db, const Learned& learned);

}  // namespace james
