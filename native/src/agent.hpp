// Gesprächsverlauf, KI-Anbieter und die Antwort-Schleife: Modell fragen, Werkzeuge ausführen, Oberfläche informieren.
#pragma once

#include <atomic>
#include <chrono>
#include <condition_variable>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <nlohmann/json.hpp>
#include <optional>
#include <string>
#include <vector>

namespace james {

using json = nlohmann::json;

struct ToolCall {
  std::string id, name;
  json arguments;
};

/// Eine Nachricht im Verlauf. role: user | assistant | tool
struct Msg {
  std::string role, content;
  std::optional<std::string> tool_call_id;
  std::optional<std::vector<ToolCall>> tool_calls;
  std::optional<json> provider_data;
  /// Bild zu einem Werkzeugergebnis (JPEG, Base64), etwa ein Bildschirmfoto. Nur in der laufenden Antwortrunde;
  /// compact_tool_results entfernt es vor der nächsten Nutzerfrage.
  std::optional<std::string> image;

  static Msg user(std::string text) { return {"user", std::move(text), {}, {}, {}}; }
  static Msg assistant(std::string text) { return {"assistant", std::move(text), {}, {}, {}}; }
  static Msg tool_result(std::string id, std::string text) { return {"tool", std::move(text), std::move(id), {}, {}}; }
};

struct ToolSpec {
  std::string name, description;
  json parameters;
};

struct Chunk {
  enum class Kind { Text, Call, ProviderData, Done } kind;
  std::string text;
  ToolCall call;
  json data;
};

struct Turn {
  const std::string& system;
  const std::vector<Msg>& messages;
  const std::vector<ToolSpec>& tools;
};

using Sink = std::function<void(Chunk)>;

class Provider {
 public:
  virtual ~Provider() = default;
  virtual std::string id() const = 0;
  /// Ruft das Modell und meldet jedes Stück über `sink`. Wirft bei Fehlern.
  virtual void run(const Turn& turn, const Sink& sink) = 0;
};

/// Argumente eines Funktionsaufrufs. Leer = {}; kaputtes JSON bleibt als Text sichtbar.
json parse_arguments(const std::string& raw);

/// Ereignisse an die Oberfläche (Feld "type" wie in der Tauri-Version).
using Emitter = std::function<void(const json&)>;

/// Freigaben mit lokal erzeugten Kennungen, jede genau einmal verwendbar.
class PendingConfirmations {
 public:
  bool ask(const std::string& title, const std::string& detail, const Emitter& emit, std::chrono::milliseconds lifetime);
  void deny_all();
  /// Wirft `Error`, wenn die Freigabe abgelaufen oder schon beantwortet ist.
  void resolve(const std::string& id, bool approved);
  size_t open_count();

 private:
  struct Entry {
    std::chrono::steady_clock::time_point expires;
    std::optional<bool> answer;
  };
  std::mutex mutex_;
  std::condition_variable changed_;
  std::map<std::string, std::shared_ptr<Entry>> entries_;
};

using Confirmer = std::function<bool(const std::string& title, const std::string& detail)>;

extern const char* const kCancelled;

/// Antwort-Abbruch durch den Nutzer.
struct Cancelled : std::runtime_error {
  Cancelled() : std::runtime_error(kCancelled) {}
};

void trim_history(std::vector<Msg>& history, size_t max_bytes);
/// Kürzt Werkzeugergebnisse im Verlauf auf `max_bytes`. Für Ergebnisse früherer Nutzeraufträge.
void compact_tool_results(std::vector<Msg>& history, size_t max_bytes);
constexpr size_t kOldToolResultBytes = 1500;
std::string clip(std::string text, size_t max_bytes);
bool recover_failed_turn(std::vector<Msg>& history, size_t initial_len);
bool is_transient(const std::exception& error);

struct ToolCtx;
class Registry;

/// Führt eine ganze Antwortrunde aus, auch mit mehreren Werkzeugaufrufen.
void run_turn(const std::shared_ptr<Provider>& provider, const Registry& registry, ToolCtx& ctx, const Emitter& emit, const Confirmer& confirm,
              const std::string& system, std::vector<Msg>& history, unsigned long long turn,
              const std::atomic<bool>* cancel = nullptr);

/// Werkzeug, mit dem der Hauptagent Hilfsagenten startet.
inline constexpr const char* kDelegateTool = "delegate_tasks";
constexpr size_t kMaxSubagents = 5;

struct SubTask {
  std::string title, instructions;
};

struct SubResult {
  std::string title, text;
  bool ok = false;
};

/// Erledigt Teilaufgaben gleichzeitig mit je einem Hilfsagenten. Jeder hat einen eigenen, leeren Verlauf,
/// `system` als Anweisung und dieselben Werkzeuge außer delegate_tasks. Freigaben laufen über `confirm`
/// mit „Teilaufgabe N“ im Titel. Der Fortschritt erscheint live als Panel "agents".
std::vector<SubResult> run_subagents(const std::shared_ptr<Provider>& provider, const Registry& registry, const ToolCtx& ctx,
                                     const Emitter& emit, const Confirmer& confirm, const std::string& system,
                                     const std::vector<SubTask>& tasks, const std::atomic<bool>* cancel = nullptr);

/// Ruft den Anbieter in einem eigenen Thread, damit ein Stopp sofort wirkt.
void run_cancellable(const std::shared_ptr<Provider>& provider, const Turn& turn, const Sink& sink, const std::atomic<bool>* cancel);

}  // namespace james
