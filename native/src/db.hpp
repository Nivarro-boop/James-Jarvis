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
#include <utility>
#include <vector>

struct sqlite3;

namespace james {

using json = nlohmann::json;

enum class Table { Notes, Tasks, Memory };

constexpr int kMaxConversations = 200;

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
