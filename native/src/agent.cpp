#include "agent.hpp"

#include <set>
#include <thread>
#include <utility>

#include "http.hpp"
#include "security.hpp"
#include "tools.hpp"
#include "util.hpp"

namespace james {

const char* const kCancelled = "Antwort abgebrochen.";

namespace {

constexpr int kMaxSteps = 6;
constexpr int kMaxRetries = 2;

size_t message_bytes(const Msg& m) {
  size_t total = m.content.size();
  if (m.tool_calls)
    for (auto& c : *m.tool_calls) total += c.name.size() + c.arguments.dump().size();
  if (m.provider_data) total += m.provider_data->dump().size();
  return total;
}

json activity(const ToolCall& call, const std::string& label, const char* status, std::optional<std::string> detail) {
  return {{"type", "activity"}, {"id", call.id},   {"tool", call.name},
          {"label", label},     {"status", status}, {"detail", detail ? json(*detail) : json(nullptr)}};
}

}  // namespace

json parse_arguments(const std::string& raw) {
  if (trim(raw).empty()) return json::object();
  auto parsed = json::parse(raw, nullptr, false);
  return parsed.is_discarded() ? json(raw) : parsed;
}

// ---------- Freigaben ----------

bool PendingConfirmations::ask(const std::string& title, const std::string& detail, const Emitter& emit,
                               std::chrono::milliseconds lifetime) {
  auto id = uuid4();
  auto entry = std::make_shared<Entry>();
  entry->expires = std::chrono::steady_clock::now() + lifetime;
  {
    std::lock_guard lock(mutex_);
    entries_[id] = entry;
  }
  emit({{"type", "confirm"}, {"id", id}, {"title", title}, {"detail", detail}});
  bool approved = false;
  {
    std::unique_lock lock(mutex_);
    changed_.wait_until(lock, entry->expires, [&] { return entry->answer.has_value(); });
    approved = entry->answer.value_or(false);
    entries_.erase(id);
  }
  emit({{"type", "confirm_resolved"}, {"id", id}});
  return approved;
}

void PendingConfirmations::deny_all() {
  std::lock_guard lock(mutex_);
  for (auto& [id, entry] : entries_)
    if (!entry->answer) entry->answer = false;
  changed_.notify_all();
}

void PendingConfirmations::resolve(const std::string& id, bool approved) {
  std::lock_guard lock(mutex_);
  auto it = entries_.find(id);
  if (it == entries_.end() || it->second->answer) throw Error("Freigabe ist abgelaufen oder bereits beantwortet.");
  if (std::chrono::steady_clock::now() >= it->second->expires) {
    it->second->answer = false;
    changed_.notify_all();
    throw Error("Freigabe ist abgelaufen.");
  }
  it->second->answer = approved;
  changed_.notify_all();
}

size_t PendingConfirmations::open_count() {
  std::lock_guard lock(mutex_);
  return entries_.size();
}

// ---------- Verlauf ----------

void trim_history(std::vector<Msg>& history, size_t max_bytes) {
  size_t total = 0;
  for (auto& m : history) total += message_bytes(m);
  while (total > max_bytes) {
    // Nur vor einer Nutzernachricht schneiden, damit ein Werkzeugaufruf sein Ergebnis behält.
    size_t next = 0;
    for (size_t i = 1; i < history.size(); ++i)
      if (history[i].role == "user") {
        next = i;
        break;
      }
    if (next == 0) break;
    for (size_t i = 0; i < next; ++i) total -= message_bytes(history[i]);
    history.erase(history.begin(), history.begin() + static_cast<long long>(next));
  }
}

std::string clip(std::string text, size_t max_bytes) {
  if (text.size() <= max_bytes) return text;
  size_t end = max_bytes;
  while (end > 0 && (static_cast<unsigned char>(text[end]) & 0xC0) == 0x80) --end;
  text.resize(end);
  return text + "\n[Ergebnis gekürzt]";
}

bool recover_failed_turn(std::vector<Msg>& history, size_t initial_len) {
  std::optional<size_t> last_call;
  for (size_t i = history.size(); i-- > initial_len;)
    if (history[i].tool_calls && !history[i].tool_calls->empty()) {
      last_call = i;
      break;
    }
  if (last_call) {
    auto calls = *history[*last_call].tool_calls;
    std::set<std::string> finished;
    for (size_t i = *last_call + 1; i < history.size(); ++i)
      if (history[i].tool_call_id) finished.insert(*history[i].tool_call_id);
    for (auto& call : calls)
      if (!finished.count(call.id))
        history.push_back(Msg::tool_result(call.id, "Werkzeugausführung unterbrochen. Der Status ist unklar; vor einer Wiederholung prüfen."));
  }
  bool had_tools = last_call.has_value();
  for (size_t i = initial_len; i < history.size() && !had_tools; ++i) had_tools = history[i].role == "tool";
  if (had_tools)
    history.push_back(Msg::assistant(
        "Die Antwort wurde nach Werkzeugaufrufen unterbrochen. Prüfe die Ergebnisse der bereits versuchten Aktionen; führe sie "
        "nicht automatisch erneut aus."));
  else
    history.resize(initial_len);
  return had_tools;
}

bool is_transient(const std::exception& error) {
  if (auto net = dynamic_cast<const NetError*>(&error)) return net->transient;
  std::string text = error.what();
  for (auto code : {"(500 ", "(502 ", "(503 ", "(504 ", "(529 "})
    if (text.find(code) != std::string::npos) return true;
  return false;
}

// ---------- Abbruch ----------

void run_cancellable(const std::shared_ptr<Provider>& provider, const Turn& turn, const Sink& sink, const std::atomic<bool>* cancel) {
  if (!cancel) return provider->run(turn, sink);
  // Der Anbieter läuft in einem eigenen Thread mit eigenen Kopien. Nach einem Stopp darf er
  // im Hintergrund zu Ende laufen; seine Ergebnisse werden verworfen.
  struct Shared {
    std::mutex mutex;
    std::condition_variable done_cv;
    bool done = false;
    /// Nach einem Stopp bricht das nächste Stück den Download des Anbieters ab.
    std::atomic<bool> stopped{false};
    std::exception_ptr error;
    std::vector<Chunk> chunks;
    std::string system;
    std::vector<Msg> messages;
    std::vector<ToolSpec> tools;
  };
  auto shared = std::make_shared<Shared>();
  shared->system = turn.system;
  shared->messages = turn.messages;
  shared->tools = turn.tools;
  std::thread([shared, provider] {
    try {
      Turn copy{shared->system, shared->messages, shared->tools};
      provider->run(copy, [&](Chunk chunk) {
        if (shared->stopped) throw Cancelled();
        std::lock_guard lock(shared->mutex);
        shared->chunks.push_back(std::move(chunk));
        shared->done_cv.notify_all();
      });
    } catch (...) {
      std::lock_guard lock(shared->mutex);
      shared->error = std::current_exception();
    }
    std::lock_guard lock(shared->mutex);
    shared->done = true;
    shared->done_cv.notify_all();
  }).detach();
  struct Stop {
    Shared& shared;
    ~Stop() { shared.stopped = true; }
  } stop{*shared};
  std::unique_lock lock(shared->mutex);
  for (;;) {
    if (cancel->load()) throw Cancelled();
    // Text erscheint, sobald er eintrifft, nicht erst am Ende der Antwort.
    if (!shared->chunks.empty()) {
      auto chunks = std::exchange(shared->chunks, {});
      lock.unlock();
      for (auto& chunk : chunks) {
        if (cancel->load()) throw Cancelled();
        sink(std::move(chunk));
      }
      lock.lock();
      continue;
    }
    if (shared->done) break;
    shared->done_cv.wait_for(lock, std::chrono::milliseconds(100));
  }
  if (shared->error) std::rethrow_exception(shared->error);
}

// ---------- Antwortrunde ----------

void run_turn(const std::shared_ptr<Provider>& provider, const Registry& registry, ToolCtx& ctx, const Emitter& emit, const Confirmer& confirm,
              const std::string& system, std::vector<Msg>& history, unsigned long long turn, const std::atomic<bool>* cancel) {
  size_t remaining_calls = kMaxToolCalls;
  std::set<std::string> denied_tools;
  for (int step = 0; step < kMaxSteps; ++step) {
    emit({{"type", "state"}, {"state", "thinking"}});
    std::string buffer;
    std::vector<ToolCall> calls;
    std::optional<json> provider_data;
    auto specs = registry.specs_for(ctx.permissions);
    for (int attempt = 0;; ++attempt) {
      try {
        Turn data{system, history, specs};
        run_cancellable(provider, data, [&](Chunk chunk) {
          switch (chunk.kind) {
            case Chunk::Kind::Text:
              buffer += chunk.text;
              emit({{"type", "assistant_delta"}, {"turn", turn}, {"text", chunk.text}});
              break;
            case Chunk::Kind::Call: calls.push_back(std::move(chunk.call)); break;
            case Chunk::Kind::ProviderData: provider_data = std::move(chunk.data); break;
            case Chunk::Kind::Done: break;
          }
        }, cancel);
        break;
      } catch (const Cancelled&) {
        throw;
      } catch (const std::exception& error) {
        // Nur wiederholen, solange nichts angekommen ist: kein Text doppelt, kein Aufruf doppelt.
        if (attempt < kMaxRetries && buffer.empty() && calls.empty() && is_transient(error)) {
          provider_data.reset();
          std::this_thread::sleep_for(std::chrono::milliseconds(700 * (attempt + 1)));
          continue;
        }
        throw;
      }
    }

    // Den ganzen Stapel prüfen, bevor etwas läuft, auch auf wiederverwendete Kennungen.
    std::set<std::string> ids;
    for (auto& m : history)
      if (m.tool_calls)
        for (auto& c : *m.tool_calls) ids.insert(c.id);
    bool bad = calls.size() > remaining_calls;
    for (auto& c : calls) bad = bad || c.id.empty() || c.id.size() > 256 || !ids.insert(c.id).second;
    if (bad) throw Error("Werkzeugaufrufe wegen überschrittener Grenze oder wiederverwendeter Kennung abgelehnt.");
    remaining_calls -= calls.size();
    if (calls.empty() && trim(buffer).empty()) throw Error("Das Modell lieferte keine Antwort. Bitte erneut versuchen.");

    Msg assistant = Msg::assistant(buffer);
    assistant.provider_data = provider_data;
    if (!calls.empty()) assistant.tool_calls = calls;
    history.push_back(assistant);

    if (calls.empty()) {
      emit({{"type", "speak"}, {"turn", turn}, {"text", buffer}});
      emit({{"type", "assistant_done"}, {"turn", turn}, {"text", buffer}});
      return;
    }

    for (auto& call : calls) {
      auto tool = registry.get(call.name);
      if (!tool) {
        history.push_back(Msg::tool_result(call.id, "Unbekanntes Tool: " + call.name));
        continue;
      }
      try {
        if (!tool_allowed(ctx.permissions, call.name)) throw Error("Werkzeug ist in den Sicherheitseinstellungen gesperrt.");
        validate_arguments(call.arguments, tool->parameters);
      } catch (const std::exception& error) {
        emit(activity(call, call.name, "denied", std::string(error.what())));
        history.push_back(Msg::tool_result(call.id, error.what()));
        continue;
      }
      auto label = utf8_prefix(tool->label(call.arguments), 180);
      emit(activity(call, label, "running", std::nullopt));

      if (tool->confirm) {
        if (denied_tools.count(call.name)) {
          emit(activity(call, label, "denied", std::string("In diesem Nutzerauftrag bereits abgelehnt.")));
          history.push_back(Msg::tool_result(call.id, "Freigabe bereits abgelehnt. Warte auf einen neuen Nutzerauftrag."));
          continue;
        }
        std::string arguments = call.name == "add_task_list" ? call.arguments.value("lines", "") : call.arguments.dump(2);
        std::string detail = "Werkzeug: " + call.name + "\nKI-Anbieter dieser Unterhaltung: " + ctx.provider_name +
                             "\nErgebnisse fließen in diese Unterhaltung ein.\n\n" + arguments;
        if (!confirm(label, detail)) {
          denied_tools.insert(call.name);
          emit(activity(call, label, "denied", std::nullopt));
          history.push_back(Msg::tool_result(call.id, "Abgelehnt oder Freigabe abgelaufen. Nicht ohne neuen Nutzerauftrag erneut anfordern."));
          continue;
        }
      }

      try {
        auto outcome = tool->run(call.arguments, ctx);
        if (outcome.panel)
          emit({{"type", "panel"}, {"id", uuid4()}, {"kind", outcome.panel->kind}, {"title", outcome.panel->title}, {"data", outcome.panel->data}});
        auto summary = clip(outcome.summary, kMaxToolResultBytes);
        emit(activity(call, label, "done", summary));
        history.push_back(Msg::tool_result(call.id, summary));
      } catch (const std::exception& error) {
        emit(activity(call, label, "error", std::string(error.what())));
        history.push_back(Msg::tool_result(call.id, std::string("Fehler: ") + error.what()));
      }
    }
  }
  std::string message = "Zu viele Schritte – abgebrochen. Bereits versuchte Aktionen bitte in der Aktivität prüfen.";
  history.push_back(Msg::assistant(message));
  emit({{"type", "error"}, {"message", message}});
  emit({{"type", "assistant_done"}, {"turn", turn}, {"text", message}});
}

}  // namespace james
