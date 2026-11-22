#include "db.hpp"

#include <sqlite3.h>

#include <sstream>

#include "util.hpp"

namespace james {

namespace {

const char* kSchema = R"(
CREATE TABLE IF NOT EXISTS notes  (id INTEGER PRIMARY KEY, text TEXT NOT NULL, created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS tasks  (id INTEGER PRIMARY KEY, text TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0, created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS memory (id INTEGER PRIMARY KEY, fact TEXT NOT NULL, created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS conversations (id INTEGER PRIMARY KEY, title TEXT NOT NULL, created TEXT NOT NULL, updated TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS messages (id INTEGER PRIMARY KEY, conversation_id INTEGER NOT NULL, role TEXT NOT NULL, text TEXT NOT NULL, created TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS messages_by_conversation ON messages (conversation_id, id);
CREATE TABLE IF NOT EXISTS earning_run (id INTEGER PRIMARY KEY CHECK(id=1), started INTEGER NOT NULL, deadline INTEGER NOT NULL, stopped INTEGER NOT NULL DEFAULT 0, checked INTEGER NOT NULL DEFAULT 0, report TEXT NOT NULL DEFAULT '', issue TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS income (id INTEGER PRIMARY KEY, amount REAL NOT NULL, source TEXT NOT NULL, date TEXT NOT NULL, note TEXT NOT NULL DEFAULT '');
)";

// Nachrichten-IDs ordnen auch Gespräche innerhalb derselben angezeigten Minute.
const char* kConversationOrder =
    "(SELECT MAX(id) FROM messages WHERE conversation_id = conversations.id) DESC, id DESC";

std::string now() { return local_time("%Y-%m-%d %H:%M"); }

/// Vorbereitete Anweisung mit automatischer Freigabe.
class Stmt {
 public:
  Stmt(sqlite3* db, const std::string& sql) : db_(db) {
    if (sqlite3_prepare_v2(db, sql.c_str(), -1, &stmt_, nullptr) != SQLITE_OK) fail();
  }
  ~Stmt() { sqlite3_finalize(stmt_); }
  Stmt& bind(int index, long long value) {
    sqlite3_bind_int64(stmt_, index, value);
    return *this;
  }
  Stmt& bind(int index, const std::string& value) {
    sqlite3_bind_text(stmt_, index, value.data(), static_cast<int>(value.size()), SQLITE_TRANSIENT);
    return *this;
  }
  /// true = eine Zeile liegt vor.
  bool step() {
    int rc = sqlite3_step(stmt_);
    if (rc == SQLITE_ROW) return true;
    if (rc == SQLITE_DONE) return false;
    fail();
  }
  long long integer(int column) { return sqlite3_column_int64(stmt_, column); }
  std::string text(int column) {
    auto* data = reinterpret_cast<const char*>(sqlite3_column_text(stmt_, column));
    return data ? std::string(data, sqlite3_column_bytes(stmt_, column)) : std::string();
  }

 private:
  [[noreturn]] void fail() { throw Error(std::string("Datenbankfehler: ") + sqlite3_errmsg(db_)); }
  sqlite3* db_;
  sqlite3_stmt* stmt_ = nullptr;
};

const char* table_name(Table table) {
  switch (table) {
    case Table::Notes: return "notes";
    case Table::Tasks: return "tasks";
    default: return "memory";
  }
}

const char* table_column(Table table) { return table == Table::Memory ? "fact" : "text"; }

/// Transaktion, die ohne commit() zurückgerollt wird.
class Tx {
 public:
  explicit Tx(sqlite3* db) : db_(db) { sqlite3_exec(db_, "BEGIN IMMEDIATE", nullptr, nullptr, nullptr); }
  ~Tx() {
    if (!done_) sqlite3_exec(db_, "ROLLBACK", nullptr, nullptr, nullptr);
  }
  void commit() {
    if (sqlite3_exec(db_, "COMMIT", nullptr, nullptr, nullptr) != SQLITE_OK)
      throw Error(std::string("Datenbankfehler: ") + sqlite3_errmsg(db_));
    done_ = true;
  }

 private:
  sqlite3* db_;
  bool done_ = false;
};

void delete_conversation_rows(sqlite3* db, long long id, bool* deleted) {
  Stmt(db, "DELETE FROM messages WHERE conversation_id = ?1").bind(1, id).step();
  Stmt(db, "DELETE FROM conversations WHERE id = ?1").bind(1, id).step();
  if (deleted) *deleted = sqlite3_changes(db) > 0;
}

}  // namespace

std::string conversation_title(const std::string& text) {
  std::string line = collapse_spaces(text);
  if (utf8_length(line) <= 60) return line;
  return utf8_prefix(line, 59) + "…";
}

Db::Db(const std::filesystem::path& path) {
  std::string target = path.empty() ? ":memory:" : narrow(path.wstring());
  if (!path.empty()) std::filesystem::create_directories(path.parent_path());
  if (sqlite3_open_v2(target.c_str(), &db_, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX, nullptr) !=
      SQLITE_OK) {
    std::string message = db_ ? sqlite3_errmsg(db_) : "unbekannt";
    sqlite3_close(db_);
    throw Error("Die Datenbank konnte nicht geöffnet werden: " + message);
  }
  sqlite3_busy_timeout(db_, 5000);
  exec(kSchema);
  Stmt check(db_, "SELECT EXISTS(SELECT 1 FROM pragma_table_info('earning_run') WHERE name='generation')");
  check.step();
  if (!check.integer(0)) exec("ALTER TABLE earning_run ADD COLUMN generation INTEGER NOT NULL DEFAULT 1");
}

Db::~Db() { sqlite3_close(db_); }

void Db::exec(const char* sql) {
  char* error = nullptr;
  if (sqlite3_exec(db_, sql, nullptr, nullptr, &error) != SQLITE_OK) {
    std::string message = error ? error : "unbekannt";
    sqlite3_free(error);
    throw Error("Datenbankfehler: " + message);
  }
}

long long Db::add_text(Table table, const std::string& text) {
  std::lock_guard lock(mutex_);
  std::string sql = std::string("INSERT INTO ") + table_name(table) + " (" + table_column(table) + ", created) VALUES (?1, ?2)";
  Stmt(db_, sql).bind(1, text).bind(2, now()).step();
  return sqlite3_last_insert_rowid(db_);
}

bool Db::remove(Table table, long long id) {
  std::lock_guard lock(mutex_);
  Stmt(db_, std::string("DELETE FROM ") + table_name(table) + " WHERE id = ?1").bind(1, id).step();
  return sqlite3_changes(db_) > 0;
}

json Db::list_notes() {
  std::lock_guard lock(mutex_);
  Stmt stmt(db_, "SELECT id, text, created FROM notes ORDER BY id DESC LIMIT 200");
  json rows = json::array();
  while (stmt.step()) rows.push_back({{"id", stmt.integer(0)}, {"text", stmt.text(1)}, {"created", stmt.text(2)}});
  return rows;
}

size_t Db::add_task_list(const std::string& lines) {
  std::vector<std::string> tasks;
  std::istringstream stream(lines);
  std::string line;
  while (std::getline(stream, line)) {
    auto task = trim(line);
    if (!task.empty()) tasks.push_back(task);
  }
  bool valid = !tasks.empty() && tasks.size() <= 20;
  for (auto& task : tasks) valid = valid && utf8_length(task) <= 500;
  if (!valid) throw Error("Bitte 1 bis 20 Aufgaben mit höchstens 500 Zeichen je Aufgabe angeben.");
  std::lock_guard lock(mutex_);
  Tx tx(db_);
  auto created = now();
  // Die Aufgabenansicht sortiert neue Einträge nach absteigender ID.
  for (auto it = tasks.rbegin(); it != tasks.rend(); ++it)
    Stmt(db_, "INSERT INTO tasks(text,created) VALUES (?1,?2)").bind(1, *it).bind(2, created).step();
  tx.commit();
  return tasks.size();
}

json Db::list_tasks() {
  std::lock_guard lock(mutex_);
  Stmt stmt(db_, "SELECT id, text, done, created FROM tasks ORDER BY done ASC, id DESC LIMIT 200");
  json rows = json::array();
  while (stmt.step())
    rows.push_back({{"id", stmt.integer(0)}, {"text", stmt.text(1)}, {"done", stmt.integer(2) != 0}, {"created", stmt.text(3)}});
  return rows;
}

bool Db::set_task_done(long long id, bool done) {
  std::lock_guard lock(mutex_);
  Stmt(db_, "UPDATE tasks SET done = ?1 WHERE id = ?2").bind(1, done ? 1 : 0).bind(2, id).step();
  return sqlite3_changes(db_) > 0;
}

std::vector<std::pair<long long, std::string>> Db::list_memory() {
  std::lock_guard lock(mutex_);
  Stmt stmt(db_, "SELECT id, fact FROM memory ORDER BY id ASC");
  std::vector<std::pair<long long, std::string>> rows;
  while (stmt.step()) rows.emplace_back(stmt.integer(0), stmt.text(1));
  return rows;
}

json Db::memory_entries() {
  std::lock_guard lock(mutex_);
  Stmt stmt(db_, "SELECT id, fact, created FROM memory ORDER BY id ASC");
  json rows = json::array();
  while (stmt.step()) rows.push_back({{"id", stmt.integer(0)}, {"fact", stmt.text(1)}, {"created", stmt.text(2)}});
  return rows;
}

long long Db::save_exchange(std::optional<long long> conversation, const std::string& question, const std::string& answer) {
  std::lock_guard lock(mutex_);
  Tx tx(db_);
  auto stamp = now();
  long long id;
  if (conversation) {
    Stmt(db_, "UPDATE conversations SET updated = ?1 WHERE id = ?2").bind(1, stamp).bind(2, *conversation).step();
    if (sqlite3_changes(db_) != 1) throw Error("Dieses Gespräch gibt es nicht mehr.");
    id = *conversation;
  } else {
    Stmt(db_, "INSERT INTO conversations (title, created, updated) VALUES (?1, ?2, ?2)")
        .bind(1, conversation_title(question))
        .bind(2, stamp)
        .step();
    id = sqlite3_last_insert_rowid(db_);
  }
  Stmt(db_,
       "INSERT INTO messages (conversation_id, role, text, created) VALUES (?1, 'user', ?2, ?4), (?1, 'assistant', ?3, ?4)")
      .bind(1, id)
      .bind(2, question)
      .bind(3, answer)
      .bind(4, stamp)
      .step();
  if (!conversation) {
    std::vector<long long> obsolete;
    {
      Stmt stmt(db_, std::string("SELECT id FROM conversations ORDER BY ") + kConversationOrder + " LIMIT -1 OFFSET ?1");
      stmt.bind(1, kMaxConversations);
      while (stmt.step()) obsolete.push_back(stmt.integer(0));
    }
    for (auto old : obsolete) delete_conversation_rows(db_, old, nullptr);
  }
  tx.commit();
  return id;
}

json Db::list_conversations() {
  std::lock_guard lock(mutex_);
  Stmt stmt(db_, std::string("SELECT id, title, updated FROM conversations ORDER BY ") + kConversationOrder + " LIMIT ?1");
  stmt.bind(1, kMaxConversations);
  json rows = json::array();
  while (stmt.step()) rows.push_back({{"id", stmt.integer(0)}, {"title", stmt.text(1)}, {"updated", stmt.text(2)}});
  return rows;
}

std::vector<std::pair<std::string, std::string>> Db::conversation_messages(long long id) {
  std::lock_guard lock(mutex_);
  Stmt stmt(db_, "SELECT role, text FROM messages WHERE conversation_id = ?1 ORDER BY id ASC");
  stmt.bind(1, id);
  std::vector<std::pair<std::string, std::string>> rows;
  while (stmt.step()) rows.emplace_back(stmt.text(0), stmt.text(1));
  return rows;
}

bool Db::delete_conversation(long long id) {
  std::lock_guard lock(mutex_);
  Tx tx(db_);
  bool deleted = false;
  delete_conversation_rows(db_, id, &deleted);
  tx.commit();
  return deleted;
}

}  // namespace james
