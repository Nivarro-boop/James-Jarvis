// Lokale Daten in SQLite (jarvis.db): Notizen, Aufgaben, Gedächtnis, Gespräche.
// Gleiches Schema wie die Tauri-Version, damit vorhandene Daten weiter gelten.
#pragma once

#include <filesystem>
#include <mutex>
#include <nlohmann/json.hpp>
#include <optional>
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

 private:
  void exec(const char* sql);
  sqlite3* db_ = nullptr;
  std::mutex mutex_;
};

}  // namespace james
