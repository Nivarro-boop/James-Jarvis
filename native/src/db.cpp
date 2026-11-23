#include "db.hpp"

#include <sqlite3.h>

#include <algorithm>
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
CREATE TABLE IF NOT EXISTS local_usage (day TEXT PRIMARY KEY, requests INTEGER NOT NULL DEFAULT 0, prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0, ms INTEGER NOT NULL DEFAULT 0, estimated INTEGER NOT NULL DEFAULT 0, gpu_mj INTEGER NOT NULL DEFAULT 0, gpu_ms INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS cards (id INTEGER PRIMARY KEY, deck TEXT NOT NULL, front TEXT NOT NULL, back TEXT NOT NULL, ease REAL NOT NULL DEFAULT 2.5, interval_days INTEGER NOT NULL DEFAULT 0, reps INTEGER NOT NULL DEFAULT 0, lapses INTEGER NOT NULL DEFAULT 0, due INTEGER NOT NULL, created TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS cards_by_due ON cards (due, id);
CREATE TABLE IF NOT EXISTS reminders (id INTEGER PRIMARY KEY, text TEXT NOT NULL, due INTEGER NOT NULL, fired INTEGER NOT NULL DEFAULT 0, created TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS reminders_open ON reminders (fired, due);
CREATE TABLE IF NOT EXISTS skills (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, use_when TEXT NOT NULL, steps TEXT NOT NULL, uses INTEGER NOT NULL DEFAULT 0, source TEXT NOT NULL DEFAULT 'agent', created TEXT NOT NULL, updated TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS routines (id INTEGER PRIMARY KEY, prompt TEXT NOT NULL, at TEXT NOT NULL, days INTEGER NOT NULL, next_run INTEGER NOT NULL, last_run INTEGER NOT NULL DEFAULT 0, last_result TEXT NOT NULL DEFAULT '', created TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS engine_items (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, status TEXT NOT NULL, data TEXT NOT NULL, created INTEGER NOT NULL, updated INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS engine_items_kind ON engine_items (kind, id);
CREATE TABLE IF NOT EXISTS engine_log (id INTEGER PRIMARY KEY, time INTEGER NOT NULL, module TEXT NOT NULL, level TEXT NOT NULL, text TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS engine_finance (id INTEGER PRIMARY KEY, time INTEGER NOT NULL, kind TEXT NOT NULL, cents INTEGER NOT NULL, currency TEXT NOT NULL, source TEXT NOT NULL, note TEXT NOT NULL, estimated INTEGER NOT NULL DEFAULT 0, product INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS study_days (day INTEGER PRIMARY KEY, reviews INTEGER NOT NULL DEFAULT 0, correct INTEGER NOT NULL DEFAULT 0);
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
  Stmt& bind(int index, std::integral auto value) { return bind(index, static_cast<long long>(value)); }
  Stmt& bind(int index, double value) {
    sqlite3_bind_double(stmt_, index, value);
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
  double real(int column) { return sqlite3_column_double(stmt_, column); }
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
  // Frühe Verbrauchstabellen hatten noch keine gemessene Energie.
  for (auto column : {"gpu_mj", "gpu_ms"}) {
    Stmt has(db_, std::string("SELECT EXISTS(SELECT 1 FROM pragma_table_info('local_usage') WHERE name='") + column + "')");
    has.step();
    if (!has.integer(0)) exec((std::string("ALTER TABLE local_usage ADD COLUMN ") + column + " INTEGER NOT NULL DEFAULT 0").c_str());
  }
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

long long Db::add_income(double amount, const std::string& source, const std::string& date, const std::string& note) {
  std::lock_guard lock(mutex_);
  Stmt(db_, "INSERT INTO income (amount, source, date, note) VALUES (?1, ?2, ?3, ?4)")
      .bind(1, amount)
      .bind(2, source)
      .bind(3, date)
      .bind(4, note)
      .step();
  return sqlite3_last_insert_rowid(db_);
}

json Db::list_income(const std::string& since) {
  std::lock_guard lock(mutex_);
  Stmt stmt(db_, "SELECT id, amount, source, date, note FROM income WHERE date >= ?1 ORDER BY date DESC, id DESC LIMIT 500");
  stmt.bind(1, since);
  json rows = json::array();
  while (stmt.step())
    rows.push_back({{"id", stmt.integer(0)}, {"amount", stmt.real(1)}, {"source", stmt.text(2)}, {"date", stmt.text(3)}, {"note", stmt.text(4)}});
  return rows;
}

void Db::notify_research() {
  {
    std::lock_guard lock(research_mutex_);
    ++research_version_;
  }
  research_changed_.notify_all();
}

void Db::wait_research(std::stop_token stop, std::chrono::milliseconds timeout) {
  std::unique_lock lock(research_mutex_);
  auto seen = research_version_;
  research_changed_.wait_for(lock, stop, timeout, [&] { return research_version_ != seen; });
}

json Db::research_command(const std::string& action, std::optional<long long> duration, long long now, bool web) {
  bool changed = false;
  json status;
  {
    std::lock_guard lock(mutex_);
    if (action == "start") {
      if (!web) throw Error("Aktiviere die Websuche in den Einstellungen.");
      if (!duration || *duration <= 0) throw Error("Wie lange soll die Suche laufen? Gib eine positive Dauer an.");
      // Bis Jahr 9999, wie die Zeitrechnung der Oberfläche.
      if (*duration > 253402300799LL - now) throw Error("Die Endzeit liegt außerhalb des unterstützten Zeitbereichs.");
      Stmt(db_,
           "INSERT INTO earning_run(id,started,deadline) VALUES(1,?1,?2) "
           "ON CONFLICT(id) DO UPDATE SET started=excluded.started,deadline=excluded.deadline,"
           "stopped=0,checked=0,report='',issue='',generation=generation+1 WHERE stopped=1 OR deadline<=?1")
          .bind(1, now)
          .bind(2, now + *duration)
          .step();
      changed = sqlite3_changes(db_) > 0;
    } else if (action == "stop") {
      Stmt(db_, "UPDATE earning_run SET stopped=1 WHERE deadline>?1 AND stopped=0").bind(1, now).step();
      changed = true;
    } else if (action != "status") {
      throw Error("Unbekannte Rechercheaktion.");
    }
    Stmt stmt(db_, "SELECT started,deadline,stopped,checked,report,issue,generation FROM earning_run WHERE id=1");
    if (!stmt.step()) {
      status = {{"state", "idle"}, {"generation", nullptr}, {"started", nullptr}, {"deadline", nullptr}, {"checked", nullptr},
                {"hits", json::array()}, {"legacy_report", ""}, {"issue", ""}};
    } else {
      long long deadline = stmt.integer(1), checked = stmt.integer(3);
      auto report = stmt.text(4);
      auto hits = json::parse(report, nullptr, false);
      bool structured = hits.is_array();
      status = {{"state", stmt.integer(2) ? "stopped" : deadline <= now ? "finished" : web ? "running" : "paused"},
                {"generation", stmt.integer(6)},
                {"started", stmt.integer(0)},
                {"deadline", deadline},
                {"checked", checked > 0 ? json(checked) : json(nullptr)},
                {"hits", structured ? hits : json::array()},
                {"legacy_report", structured ? "" : report},
                {"issue", stmt.text(5)}};
    }
  }
  if (changed) notify_research();
  return status;
}

std::optional<std::pair<long long, long long>> Db::due_research(long long now) {
  std::lock_guard lock(mutex_);
  Stmt stmt(db_, "SELECT generation,deadline FROM earning_run WHERE stopped=0 AND deadline>?1 AND (checked=0 OR checked<=?1-900)");
  stmt.bind(1, now);
  if (!stmt.step()) return std::nullopt;
  return std::pair{stmt.integer(0), stmt.integer(1)};
}

void Db::finish_research(long long generation, long long now, const std::optional<json>& hits, const std::string& issue) {
  std::lock_guard lock(mutex_);
  if (hits) {
    Stmt(db_, "UPDATE earning_run SET checked=?1,report=?2,issue=?3 WHERE generation=?4 AND stopped=0 AND deadline>?1")
        .bind(1, now).bind(2, hits->dump()).bind(3, issue).bind(4, generation).step();
  } else {
    Stmt(db_, "UPDATE earning_run SET checked=?1,issue=?2 WHERE generation=?3 AND stopped=0 AND deadline>?1")
        .bind(1, now).bind(2, issue).bind(3, generation).step();
  }
}

void Db::add_local_usage(const std::string& day, long long prompt_tokens, long long completion_tokens, long long ms, bool estimated,
                         std::optional<long long> gpu_mj) {
  std::lock_guard lock(mutex_);
  ms = std::max(0LL, ms);
  // Gemessene Energie gehört zur Rechenzeit derselben Anfrage; ohne Messung zählt die Zeit nur für die Schätzung.
  long long measured_mj = gpu_mj ? std::max(0LL, *gpu_mj) : 0;
  long long measured_ms = gpu_mj ? ms : 0;
  Stmt(db_,
       "INSERT INTO local_usage (day, requests, prompt_tokens, completion_tokens, ms, estimated, gpu_mj, gpu_ms) "
       "VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, ?7) "
       "ON CONFLICT(day) DO UPDATE SET requests=requests+1, prompt_tokens=prompt_tokens+excluded.prompt_tokens, "
       "completion_tokens=completion_tokens+excluded.completion_tokens, ms=ms+excluded.ms, estimated=estimated+excluded.estimated, "
       "gpu_mj=gpu_mj+excluded.gpu_mj, gpu_ms=gpu_ms+excluded.gpu_ms")
      .bind(1, day).bind(2, std::max(0LL, prompt_tokens)).bind(3, std::max(0LL, completion_tokens)).bind(4, ms)
      .bind(5, estimated ? 1 : 0).bind(6, measured_mj).bind(7, measured_ms).step();
}

json Db::local_usage(const std::string& today) {
  std::lock_guard lock(mutex_);
  auto sum = [&](const std::string& since) {
    Stmt stmt(db_,
              "SELECT COALESCE(SUM(requests),0), COALESCE(SUM(prompt_tokens),0), COALESCE(SUM(completion_tokens),0), "
              "COALESCE(SUM(ms),0), COALESCE(SUM(estimated),0), MIN(day), COALESCE(SUM(gpu_mj),0), COALESCE(SUM(gpu_ms),0) "
              "FROM local_usage WHERE day >= ?1");
    stmt.bind(1, since);
    stmt.step();
    return json{{"requests", stmt.integer(0)}, {"prompt_tokens", stmt.integer(1)}, {"completion_tokens", stmt.integer(2)},
                {"ms", stmt.integer(3)},       {"estimated", stmt.integer(4)},     {"since", stmt.text(5)},
                {"gpu_mj", stmt.integer(6)},   {"gpu_ms", stmt.integer(7)}};
  };
  return {{"today", sum(today)}, {"month", sum(today.substr(0, 8) + "01")}, {"total", sum("")}};
}

void Db::reset_local_usage() {
  std::lock_guard lock(mutex_);
  exec("DELETE FROM local_usage");
}

namespace {

json card_json(Stmt& row, long long today) {
  auto reps = row.integer(4), lapses = row.integer(5), due = row.integer(6);
  return {{"id", row.integer(0)},       {"deck", row.text(1)},      {"front", row.text(2)},
          {"back", row.text(3)},        {"reps", reps},             {"interval", row.integer(7)},
          {"due", day_text(due)},       {"overdue", today - due},   {"fresh", reps == 0 && lapses == 0}};
}

const char* kCardColumns = "id, deck, front, back, reps, lapses, due, interval_days";

}  // namespace

size_t Db::add_cards(const std::string& deck, const std::vector<NewCard>& cards, long long today) {
  std::lock_guard lock(mutex_);
  Tx tx(db_);
  Stmt count(db_, "SELECT COUNT(*) FROM cards");
  count.step();
  auto existing = static_cast<size_t>(count.integer(0));
  size_t added = 0;
  auto created = now();
  for (auto& card : cards) {
    Stmt known(db_, "SELECT EXISTS(SELECT 1 FROM cards WHERE deck = ?1 AND lower(front) = lower(?2))");
    known.bind(1, deck).bind(2, card.front).step();
    if (known.integer(0)) continue;
    if (existing + added >= kMaxCards)
      throw Error("Es gibt schon " + std::to_string(kMaxCards) + " Lernkarten. Bitte zuerst einen Stapel löschen.");
    Stmt(db_, "INSERT INTO cards (deck, front, back, due, created) VALUES (?1, ?2, ?3, ?4, ?5)")
        .bind(1, deck).bind(2, card.front).bind(3, card.back).bind(4, today).bind(5, created).step();
    ++added;
  }
  tx.commit();
  return added;
}

json Db::due_cards(long long today, const std::string& deck, size_t limit) {
  std::lock_guard lock(mutex_);
  Stmt rows(db_, std::string("SELECT ") + kCardColumns +
                     " FROM cards WHERE due <= ?1 AND (?2 = '' OR deck = ?2) ORDER BY due, id LIMIT ?3");
  rows.bind(1, today).bind(2, deck).bind(3, static_cast<long long>(limit));
  json out = json::array();
  while (rows.step()) out.push_back(card_json(rows, today));
  return out;
}

std::optional<json> Db::grade_card(long long id, Grade grade, long long today) {
  std::lock_guard lock(mutex_);
  Tx tx(db_);
  Stmt row(db_, "SELECT ease, interval_days, reps, lapses, due FROM cards WHERE id = ?1");
  row.bind(1, id);
  if (!row.step()) return std::nullopt;
  CardState state{row.real(0), row.integer(1), row.integer(2), row.integer(3), row.integer(4)};
  auto next = schedule(state, grade, today);
  Stmt(db_, "UPDATE cards SET ease = ?2, interval_days = ?3, reps = ?4, lapses = ?5, due = ?6 WHERE id = ?1")
      .bind(1, id).bind(2, next.ease).bind(3, next.interval).bind(4, next.reps).bind(5, next.lapses).bind(6, next.due).step();
  Stmt(db_,
       "INSERT INTO study_days (day, reviews, correct) VALUES (?1, 1, ?2) "
       "ON CONFLICT(day) DO UPDATE SET reviews = reviews + 1, correct = correct + ?2")
      .bind(1, today).bind(2, grade == Grade::Again ? 0 : 1).step();
  Stmt card(db_, std::string("SELECT ") + kCardColumns + " FROM cards WHERE id = ?1");
  card.bind(1, id).step();
  auto out = card_json(card, today);
  tx.commit();
  out["next"] = due_phrase(next.due, today);
  return out;
}

json Db::study_stats(long long today) {
  std::lock_guard lock(mutex_);
  json decks = json::array();
  long long total = 0, due = 0;
  Stmt rows(db_,
            "SELECT deck, COUNT(*), SUM(due <= ?1), SUM(reps = 0 AND lapses = 0) FROM cards GROUP BY deck "
            "ORDER BY SUM(due <= ?1) DESC, deck");
  rows.bind(1, today);
  while (rows.step()) {
    decks.push_back({{"deck", rows.text(0)}, {"total", rows.integer(1)}, {"due", rows.integer(2)}, {"fresh", rows.integer(3)}});
    total += rows.integer(1);
    due += rows.integer(2);
  }
  Stmt day(db_, "SELECT reviews, correct FROM study_days WHERE day = ?1");
  day.bind(1, today);
  long long reviewed = 0, correct = 0;
  if (day.step()) reviewed = day.integer(0), correct = day.integer(1);
  // Serie: aufeinanderfolgende Lerntage bis heute. Wer heute noch nicht gelernt hat, verliert die Serie erst morgen.
  Stmt days(db_, "SELECT day FROM study_days WHERE reviews > 0 AND day <= ?1 ORDER BY day DESC");
  days.bind(1, today);
  long long streak = 0, expected = today;
  while (days.step()) {
    auto value = days.integer(0);
    if (streak == 0 && value == today - 1) expected = today - 1;
    if (value != expected) break;
    ++streak;
    --expected;
  }
  return {{"decks", decks}, {"total", total},       {"due", due},
          {"reviewed_today", reviewed}, {"correct_today", correct}, {"streak", streak}};
}

long long Db::add_reminder(const std::string& text, long long due) {
  std::lock_guard lock(mutex_);
  Stmt count(db_, "SELECT COUNT(*) FROM reminders WHERE fired = 0");
  count.step();
  if (count.integer(0) >= 100) throw Error("Es gibt schon 100 offene Erinnerungen.");
  Stmt(db_, "INSERT INTO reminders (text, due, created) VALUES (?1, ?2, ?3)").bind(1, text).bind(2, due).bind(3, now()).step();
  return sqlite3_last_insert_rowid(db_);
}

json Db::list_reminders() {
  std::lock_guard lock(mutex_);
  Stmt rows(db_, "SELECT id, text, due FROM reminders WHERE fired = 0 ORDER BY due, id LIMIT 100");
  json out = json::array();
  while (rows.step()) out.push_back({{"id", rows.integer(0)}, {"text", rows.text(1)}, {"due", rows.integer(2)}});
  return out;
}

std::vector<std::tuple<long long, std::string, long long>> Db::take_due_reminders(long long now) {
  std::lock_guard lock(mutex_);
  Tx tx(db_);
  std::vector<std::tuple<long long, std::string, long long>> out;
  {
    Stmt rows(db_, "SELECT id, text, due FROM reminders WHERE fired = 0 AND due <= ?1 ORDER BY due, id LIMIT 20");
    rows.bind(1, now);
    while (rows.step()) out.emplace_back(rows.integer(0), rows.text(1), rows.integer(2));
  }
  for (auto& [id, text, due] : out) Stmt(db_, "UPDATE reminders SET fired = 1 WHERE id = ?1").bind(1, id).step();
  tx.commit();
  return out;
}

std::pair<long long, bool> Db::upsert_skill(const std::string& name, const std::string& use_when, const std::string& steps,
                                            const std::string& source) {
  std::lock_guard lock(mutex_);
  {
    Stmt existing(db_, "SELECT id FROM skills WHERE name = ?1 COLLATE NOCASE");
    existing.bind(1, name);
    if (existing.step()) {
      auto id = existing.integer(0);
      Stmt(db_, "UPDATE skills SET name = ?1, use_when = ?2, steps = ?3, updated = ?4 WHERE id = ?5")
          .bind(1, name).bind(2, use_when).bind(3, steps).bind(4, now()).bind(5, id).step();
      return {id, false};
    }
  }
  Stmt count(db_, "SELECT COUNT(*) FROM skills");
  count.step();
  if (count.integer(0) >= 200) throw Error("Es gibt schon 200 Fähigkeiten. Bitte zuerst alte löschen.");
  Stmt(db_, "INSERT INTO skills (name, use_when, steps, source, created, updated) VALUES (?1, ?2, ?3, ?4, ?5, ?5)")
      .bind(1, name).bind(2, use_when).bind(3, steps).bind(4, source).bind(5, now()).step();
  return {sqlite3_last_insert_rowid(db_), true};
}

json Db::list_skills() {
  std::lock_guard lock(mutex_);
  Stmt rows(db_, "SELECT id, name, use_when, steps, uses, source, updated FROM skills ORDER BY uses DESC, updated DESC, id DESC LIMIT 200");
  json out = json::array();
  while (rows.step())
    out.push_back({{"id", rows.integer(0)}, {"name", rows.text(1)}, {"use_when", rows.text(2)}, {"steps", rows.text(3)},
                   {"uses", rows.integer(4)}, {"source", rows.text(5)}, {"updated", rows.text(6)}});
  return out;
}

std::optional<json> Db::use_skill(const std::string& name) {
  std::lock_guard lock(mutex_);
  Stmt row(db_, "SELECT id, name, use_when, steps, uses FROM skills WHERE name = ?1 COLLATE NOCASE");
  row.bind(1, name);
  if (!row.step()) return std::nullopt;
  json skill = {{"id", row.integer(0)}, {"name", row.text(1)}, {"use_when", row.text(2)}, {"steps", row.text(3)}, {"uses", row.integer(4) + 1}};
  Stmt(db_, "UPDATE skills SET uses = uses + 1 WHERE id = ?1").bind(1, skill["id"].get<long long>()).step();
  return skill;
}

bool Db::delete_skill(long long id) {
  std::lock_guard lock(mutex_);
  Stmt(db_, "DELETE FROM skills WHERE id = ?1").bind(1, id).step();
  return sqlite3_changes(db_) > 0;
}

json Db::search_messages(const std::vector<std::string>& words, size_t limit) {
  std::lock_guard lock(mutex_);
  json out = json::array();
  if (words.empty()) return out;
  std::string sql =
      "SELECT m.conversation_id, c.title, m.role, m.text, m.created FROM messages m JOIN conversations c ON c.id = m.conversation_id WHERE 1";
  for (size_t i = 0; i < words.size(); ++i) sql += " AND m.text LIKE ?" + std::to_string(i + 1) + " ESCAPE '!'";
  sql += " ORDER BY m.id DESC LIMIT ?" + std::to_string(words.size() + 1);
  Stmt rows(db_, sql);
  for (size_t i = 0; i < words.size(); ++i) {
    std::string escaped;
    for (char c : words[i]) {
      if (c == '%' || c == '_' || c == '!') escaped += '!';
      escaped += c;
    }
    rows.bind(static_cast<int>(i + 1), "%" + escaped + "%");
  }
  rows.bind(static_cast<int>(words.size() + 1), static_cast<long long>(limit));
  while (rows.step())
    out.push_back({{"conversation", rows.integer(0)}, {"title", rows.text(1)}, {"role", rows.text(2)}, {"text", rows.text(3)}, {"created", rows.text(4)}});
  return out;
}

long long Db::add_routine(const std::string& prompt, const std::string& at, int days, long long next_run) {
  std::lock_guard lock(mutex_);
  Stmt count(db_, "SELECT COUNT(*) FROM routines");
  count.step();
  if (count.integer(0) >= 20) throw Error("Es gibt schon 20 Routinen. Bitte zuerst eine löschen.");
  Stmt(db_, "INSERT INTO routines (prompt, at, days, next_run, created) VALUES (?1, ?2, ?3, ?4, ?5)")
      .bind(1, prompt).bind(2, at).bind(3, static_cast<long long>(days)).bind(4, next_run).bind(5, now()).step();
  return sqlite3_last_insert_rowid(db_);
}

json Db::list_routines() {
  std::lock_guard lock(mutex_);
  Stmt rows(db_, "SELECT id, prompt, at, days, next_run, last_run, last_result FROM routines ORDER BY at, id");
  json out = json::array();
  while (rows.step())
    out.push_back({{"id", rows.integer(0)}, {"prompt", rows.text(1)}, {"at", rows.text(2)}, {"days", rows.integer(3)},
                   {"next_run", rows.integer(4)}, {"last_run", rows.integer(5)}, {"last_result", rows.text(6)}});
  return out;
}

bool Db::delete_routine(long long id) {
  std::lock_guard lock(mutex_);
  Stmt(db_, "DELETE FROM routines WHERE id = ?1").bind(1, id).step();
  return sqlite3_changes(db_) > 0;
}

std::vector<std::tuple<long long, std::string, std::string, int>> Db::due_routines(long long now_unix) {
  std::lock_guard lock(mutex_);
  Stmt rows(db_, "SELECT id, prompt, at, days FROM routines WHERE next_run <= ?1 ORDER BY next_run, id LIMIT 5");
  rows.bind(1, now_unix);
  std::vector<std::tuple<long long, std::string, std::string, int>> out;
  while (rows.step()) out.emplace_back(rows.integer(0), rows.text(1), rows.text(2), static_cast<int>(rows.integer(3)));
  return out;
}

void Db::routine_done(long long id, long long ran, long long next_run, const std::string& result) {
  std::lock_guard lock(mutex_);
  Stmt(db_, "UPDATE routines SET last_run = ?1, next_run = ?2, last_result = ?3 WHERE id = ?4")
      .bind(1, ran).bind(2, next_run).bind(3, result).bind(4, id).step();
}

json Db::engine_items(const std::string& kind, size_t limit) {
  std::lock_guard lock(mutex_);
  Stmt rows(db_, "SELECT id, kind, status, data, created, updated FROM engine_items WHERE kind = ?1 ORDER BY id DESC LIMIT ?2");
  rows.bind(1, kind).bind(2, static_cast<long long>(limit));
  json out = json::array();
  while (rows.step()) {
    auto data = json::parse(rows.text(3), nullptr, false);
    out.push_back({{"id", rows.integer(0)}, {"kind", rows.text(1)}, {"status", rows.text(2)}, {"data", data.is_discarded() ? json::object() : data},
                   {"created", rows.integer(4)}, {"updated", rows.integer(5)}});
  }
  return out;
}

long long Db::engine_put(const std::string& kind, const std::string& status, const json& data, long long now_unix) {
  std::lock_guard lock(mutex_);
  Stmt(db_, "INSERT INTO engine_items (kind, status, data, created, updated) VALUES (?1, ?2, ?3, ?4, ?4)")
      .bind(1, kind).bind(2, status).bind(3, data.dump()).bind(4, now_unix).step();
  return sqlite3_last_insert_rowid(db_);
}

bool Db::engine_update(long long id, const std::string& status, const std::optional<json>& data, long long now_unix) {
  std::lock_guard lock(mutex_);
  if (data) Stmt(db_, "UPDATE engine_items SET status = ?1, data = ?2, updated = ?3 WHERE id = ?4").bind(1, status).bind(2, data->dump()).bind(3, now_unix).bind(4, id).step();
  else Stmt(db_, "UPDATE engine_items SET status = ?1, updated = ?2 WHERE id = ?3").bind(1, status).bind(2, now_unix).bind(3, id).step();
  return sqlite3_changes(db_) > 0;
}

std::optional<json> Db::engine_get(long long id) {
  std::lock_guard lock(mutex_);
  Stmt row(db_, "SELECT id, kind, status, data, created, updated FROM engine_items WHERE id = ?1");
  row.bind(1, id);
  if (!row.step()) return std::nullopt;
  auto data = json::parse(row.text(3), nullptr, false);
  return json{{"id", row.integer(0)}, {"kind", row.text(1)}, {"status", row.text(2)}, {"data", data.is_discarded() ? json::object() : data},
              {"created", row.integer(4)}, {"updated", row.integer(5)}};
}

void Db::engine_log(long long time, const std::string& module, const std::string& level, const std::string& text) {
  std::lock_guard lock(mutex_);
  Stmt(db_, "INSERT INTO engine_log (time, module, level, text) VALUES (?1, ?2, ?3, ?4)").bind(1, time).bind(2, module).bind(3, level).bind(4, text).step();
  Stmt(db_, "DELETE FROM engine_log WHERE id <= (SELECT MAX(id) FROM engine_log) - 2000").step();
}

json Db::engine_logs(size_t limit) {
  std::lock_guard lock(mutex_);
  Stmt rows(db_, "SELECT id, time, module, level, text FROM engine_log ORDER BY id DESC LIMIT ?1");
  rows.bind(1, static_cast<long long>(limit));
  json out = json::array();
  while (rows.step())
    out.push_back({{"id", rows.integer(0)}, {"time", rows.integer(1)}, {"module", rows.text(2)}, {"level", rows.text(3)}, {"text", rows.text(4)}});
  return out;
}

long long Db::engine_money(long long time, const std::string& kind, long long cents, const std::string& currency, const std::string& source,
                           const std::string& note, bool estimated, long long product) {
  std::lock_guard lock(mutex_);
  Stmt(db_, "INSERT INTO engine_finance (time, kind, cents, currency, source, note, estimated, product) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")
      .bind(1, time).bind(2, kind).bind(3, cents).bind(4, currency).bind(5, source).bind(6, note).bind(7, static_cast<long long>(estimated ? 1 : 0))
      .bind(8, product).step();
  return sqlite3_last_insert_rowid(db_);
}

json Db::engine_money_list(size_t limit) {
  std::lock_guard lock(mutex_);
  Stmt rows(db_, "SELECT id, time, kind, cents, currency, source, note, estimated, product FROM engine_finance ORDER BY id DESC LIMIT ?1");
  rows.bind(1, static_cast<long long>(limit));
  json out = json::array();
  while (rows.step())
    out.push_back({{"id", rows.integer(0)}, {"time", rows.integer(1)}, {"kind", rows.text(2)}, {"cents", rows.integer(3)}, {"currency", rows.text(4)},
                   {"source", rows.text(5)}, {"note", rows.text(6)}, {"estimated", rows.integer(7) != 0}, {"product", rows.integer(8)}});
  return out;
}

bool Db::cancel_reminder(long long id) {
  std::lock_guard lock(mutex_);
  Stmt(db_, "DELETE FROM reminders WHERE id = ?1 AND fired = 0").bind(1, id).step();
  return sqlite3_changes(db_) > 0;
}

size_t Db::delete_deck(const std::string& deck) {
  std::lock_guard lock(mutex_);
  Stmt(db_, "DELETE FROM cards WHERE deck = ?1").bind(1, deck).step();
  return static_cast<size_t>(sqlite3_changes(db_));
}

}  // namespace james
