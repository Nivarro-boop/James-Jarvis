// Lokale Daten in SQLite (jarvis.db): Notizen, Aufgaben, Gedächtnis, Gespräche.
// Gleiches Schema wie die Tauri-Version, damit vorhandene Daten weiter gelten.
#pragma once

#include <chrono>
#include <condition_variable>
#include <filesystem>
#include <mutex>
#include <nlohmann/json.hpp>
#include <optional>
#include <stop_token>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

#include "learn.hpp"

struct sqlite3;

namespace james {

using json = nlohmann::json;

enum class Table { Notes, Tasks, Memory };

constexpr int kMaxConversations = 200;
constexpr size_t kMaxCards = 5000;

/// Neue Lernkarte: Frage vorne, Antwort hinten.
struct NewCard {
  std::string front, back;
};

/// Titel eines Gesprächs: der Anfang der ersten Frage, einzeilig und kurz.
std::string conversation_title(const std::string& text);

class Db {
 public:
  /// Leerer Pfad = Datenbank nur im Speicher (Tests).
  explicit Db(const std::filesystem::path& path = {});
  ~Db();
  Db(const Db&) = delete;
  Db& operator=(const Db&) = delete;

  long long add_text(Table table, const std::string& text);
  bool remove(Table table, long long id);
  json list_notes();
  size_t add_task_list(const std::string& lines);
  json list_tasks();
  bool set_task_done(long long id, bool done);
  std::vector<std::pair<long long, std::string>> list_memory();
  json memory_entries();
  long long save_exchange(std::optional<long long> conversation, const std::string& question, const std::string& answer);
  json list_conversations();
  std::vector<std::pair<std::string, std::string>> conversation_messages(long long id);
  bool delete_conversation(long long id);
  long long add_income(double amount, const std::string& source, const std::string& date, const std::string& note);
  /// Einnahmen ab `since` (YYYY-MM-DD), neueste zuerst, höchstens 500.
  json list_income(const std::string& since);

  /// Verbrauch lokaler KI-Modelle: eine Anfrage am Tag `day` (YYYY-MM-DD) dazuzählen.
  /// `gpu_mj` = gemessene Energie der Grafikkarte in Millijoule, nullopt ohne Messung.
  void add_local_usage(const std::string& day, long long prompt_tokens, long long completion_tokens, long long ms, bool estimated,
                       std::optional<long long> gpu_mj = std::nullopt);
  /// Summen für heute, den laufenden Monat und insgesamt (Anfragen, Tokens, Rechenzeit in ms,
  /// gemessene Energie `gpu_mj` und die Rechenzeit `gpu_ms` der gemessenen Anfragen).
  json local_usage(const std::string& today);
  void reset_local_usage();

  /// Legt Karten im Stapel `deck` an, fällig ab `today`. Eine schon vorhandene Vorderseite im selben Stapel
  /// wird übersprungen. Liefert die Zahl der neuen Karten.
  size_t add_cards(const std::string& deck, const std::vector<NewCard>& cards, long long today);
  /// Fällige Karten (bis `today`), länger fällige zuerst; leerer Stapel = alle Stapel.
  json due_cards(long long today, const std::string& deck, size_t limit);
  /// Bewertet eine Karte und plant die nächste Wiederholung; nullopt = Karte nicht gefunden.
  std::optional<json> grade_card(long long id, Grade grade, long long today);
  /// Stapel mit Karten- und Fälligkeitszahlen, heute wiederholte Karten und die Lernserie in Tagen.
  json study_stats(long long today);
  /// Löscht einen Stapel samt Karten; liefert die Zahl gelöschter Karten.
  size_t delete_deck(const std::string& deck);

  /// Erinnerung zum Zeitpunkt `due` (Unix-Sekunden). Liefert die Nummer.
  long long add_reminder(const std::string& text, long long due);
  /// Offene Erinnerungen, früheste zuerst, höchstens 100.
  json list_reminders();
  /// Fällige, noch nicht gemeldete Erinnerungen (id, text, due); markiert sie zugleich als gemeldet.
  std::vector<std::tuple<long long, std::string, long long>> take_due_reminders(long long now);
  bool cancel_reminder(long long id);

  /// Gelernte Fähigkeit anlegen oder unter gleichem Namen (ohne Groß/klein) verbessern. Liefert (Nummer, neu angelegt).
  std::pair<long long, bool> upsert_skill(const std::string& name, const std::string& use_when, const std::string& steps,
                                          const std::string& source);
  /// Alle Fähigkeiten, meistgenutzte zuerst: id, name, use_when, steps, uses, source, updated.
  json list_skills();
  /// Lädt eine Fähigkeit nach Namen und zählt die Nutzung; nullopt = unbekannt.
  std::optional<json> use_skill(const std::string& name);
  bool delete_skill(long long id);

  /// Sucht in gespeicherten Gesprächen nach allen Wörtern; neueste Treffer zuerst.
  json search_messages(const std::vector<std::string>& words, size_t limit);

  /// Routine: `prompt` läuft zur Uhrzeit `at` (HH:MM) an den Tagen `days` (Bitmaske Mo=1 … So=64), zuerst um `next_run`.
  long long add_routine(const std::string& prompt, const std::string& at, int days, long long next_run);
  json list_routines();
  bool delete_routine(long long id);
  /// Fällige Routinen (id, prompt, at, days); der Aufrufer setzt danach mit `routine_done` den nächsten Lauf.
  std::vector<std::tuple<long long, std::string, std::string, int>> due_routines(long long now);
  void routine_done(long long id, long long ran, long long next_run, const std::string& result);

  /// Money Engine: Ideen, Produkte, Freigaben, Berichte und Einstellungen als JSON je Art (`kind`) mit Status.
  long long engine_put(const std::string& kind, const std::string& status, const json& data, long long now);
  /// Neuer Status und optional neue Daten; false = unbekannt.
  bool engine_update(long long id, const std::string& status, const std::optional<json>& data, long long now);
  /// {id, kind, status, data, created, updated}; nullopt = unbekannt.
  std::optional<json> engine_get(long long id);
  /// Neueste zuerst, höchstens `limit`.
  json engine_items(const std::string& kind, size_t limit);
  /// Protokoll der Module; ältere Einträge über 2000 werden gelöscht.
  void engine_log(long long time, const std::string& module, const std::string& level, const std::string& text);
  json engine_logs(size_t limit);
  /// Buchung: kind einnahme oder ausgabe, `estimated` = Schätzung (KI-Kosten), `product` = zugehöriges Produkt oder 0.
  long long engine_money(long long time, const std::string& kind, long long cents, const std::string& currency, const std::string& source,
                         const std::string& note, bool estimated, long long product);
  json engine_money_list(size_t limit);

  /// Auftragssuche: start, status oder stop. `web` = Websuche erlaubt. Liefert den Status als JSON.
  json research_command(const std::string& action, std::optional<long long> duration, long long now, bool web);
  /// Fällige Suche: (Generation, Ende). Eine Generation kennzeichnet einen Lauf, auch nach Stopp und Neustart.
  std::optional<std::pair<long long, long long>> due_research(long long now);
  /// Speichert das Ergebnis; `hits` = nullopt behält die letzten Treffer.
  void finish_research(long long generation, long long now, const std::optional<json>& hits, const std::string& issue);
  /// Wartet höchstens `timeout`, bis sich die Auftragssuche ändert oder `stop` angefordert wird.
  void wait_research(std::stop_token stop, std::chrono::milliseconds timeout);

 private:
  void exec(const char* sql);
  sqlite3* db_ = nullptr;
  std::mutex mutex_;
  std::mutex research_mutex_;
  std::condition_variable_any research_changed_;
  unsigned long long research_version_ = 0;
  void notify_research();
};

}  // namespace james
