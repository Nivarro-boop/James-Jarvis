#include "local_llm.hpp"

#include <algorithm>
#include <mutex>
#include <set>
#include <thread>

#include <windows.h>

#include "http.hpp"
#include "util.hpp"

namespace james {

namespace {

using namespace std::chrono_literals;
using json = nlohmann::json;

constexpr int kProbeMs = 1500;
constexpr auto kStartWait = 20s;

std::optional<std::filesystem::path> lmstudio_home() {
  auto home = env_path(L"USERPROFILE");
  if (!home) return std::nullopt;
  return *home / L".lmstudio";
}

std::optional<int> configured_port(const std::filesystem::path& home) {
  for (auto rel : {L"apps/bionic/.internal/http-server-config.json", L".internal/http-server-config.json"}) {
    try {
      if (auto port = parse_port(read_file(home / rel))) return port;
    } catch (...) {
    }
  }
  return std::nullopt;
}

/// nullopt = auf diesem Port antwortet nichts. Sonst Modellliste oder Fehlermeldung.
struct Probe {
  bool ok = false;
  std::vector<std::string> models;
  std::string error;
};

std::optional<Probe> probe(int port) {
  HttpResponse response;
  try {
    response = http({.url = "http://127.0.0.1:" + std::to_string(port) + "/v1/models", .timeout_ms = kProbeMs});
  } catch (const std::exception&) {
    return std::nullopt;
  }
  Probe result;
  if (!response.ok()) {
    result.error = "Modellserver meldet HTTP " + std::to_string(response.status) + ".";
    return result;
  }
  auto models = chat_models(json::parse(response.body, nullptr, false));
  if (!models) {
    result.error = "Modellserver lieferte keine gültige Modellliste.";
    return result;
  }
  result.ok = true;
  result.models = std::move(*models);
  return result;
}

std::optional<std::filesystem::path> lms_binary(const std::filesystem::path& home) {
  auto path = home / L"bin" / L"lms.exe";
  std::error_code ec;
  return std::filesystem::is_regular_file(path, ec) ? std::optional(path) : std::nullopt;
}

bool start_lmstudio(const std::filesystem::path& home) {
  auto lms = lms_binary(home);
  if (!lms) return false;
  return run_hidden(*lms, {L"server", L"start"}, {}, kStartWait).finished;
}

std::optional<std::pair<int, Probe>> wait_for(const std::vector<int>& ports) {
  auto deadline = std::chrono::steady_clock::now() + kStartWait;
  while (std::chrono::steady_clock::now() < deadline) {
    for (int port : ports)
      if (auto result = probe(port)) return std::pair{port, *result};
    std::this_thread::sleep_for(500ms);
  }
  return std::nullopt;
}

std::optional<std::filesystem::path> ollama_models_dir() {
  if (auto custom = env_path(L"OLLAMA_MODELS")) return *custom;
  auto home = env_path(L"USERPROFILE");
  if (!home) return std::nullopt;
  return *home / L".ollama" / L"models";
}

bool chat_model_name(const std::string& id) {
  return !id.empty() && id.size() <= 200 && !has_control(id) && to_lower_ascii(id).find("embed") == std::string::npos;
}

void sort_unique(std::vector<std::string>& ids) {
  std::sort(ids.begin(), ids.end());
  ids.erase(std::unique(ids.begin(), ids.end()), ids.end());
}

/// Ordner mit einer Modelldatei: GGUF (ohne Bildprojektor) oder MLX-Gewichte.
bool has_model_file(const std::filesystem::path& dir) {
  std::error_code ec;
  for (auto it = std::filesystem::recursive_directory_iterator(dir, ec); !ec && it != std::filesystem::recursive_directory_iterator();
       it.increment(ec)) {
    if (it.depth() > 2) {
      it.disable_recursion_pending();
      continue;
    }
    if (!it->is_regular_file(ec)) continue;
    auto name = to_lower_ascii(narrow(it->path().filename().wstring()));
    if (name.starts_with("mmproj")) continue;
    if (name.ends_with(".gguf") || name.ends_with(".safetensors")) return true;
  }
  return false;
}

std::vector<std::filesystem::path> subdirs(const std::filesystem::path& dir) {
  std::vector<std::filesystem::path> out;
  std::error_code ec;
  for (auto it = std::filesystem::directory_iterator(dir, ec); !ec && it != std::filesystem::directory_iterator(); it.increment(ec))
    if (it->is_directory(ec)) out.push_back(it->path());
  return out;
}

std::optional<std::filesystem::path> ollama_binary() {
  if (auto local = env_path(L"LOCALAPPDATA")) {
    auto path = *local / L"Programs" / L"Ollama" / L"ollama.exe";
    std::error_code ec;
    if (std::filesystem::is_regular_file(path, ec)) return path;
  }
  return find_on_path(L"ollama.exe");
}

/// Startet ein Programm ohne Fenster und ohne auf sein Ende zu warten.
bool start_detached(const std::filesystem::path& program, const std::wstring& args) {
  std::wstring command = quote_arg(program.wstring());
  if (!args.empty()) command += L" " + args;
  STARTUPINFOW si{};
  si.cb = sizeof(si);
  PROCESS_INFORMATION pi{};
  if (!CreateProcessW(program.c_str(), command.data(), nullptr, nullptr, FALSE,
                      CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP, nullptr, nullptr, &si, &pi))
    return false;
  CloseHandle(pi.hThread);
  CloseHandle(pi.hProcess);
  return true;
}

/// Bevorzugt die Ollama-App (Infobereich), sonst `ollama serve` im Hintergrund.
bool start_ollama() {
  if (auto local = env_path(L"LOCALAPPDATA")) {
    auto app = *local / L"Programs" / L"Ollama" / L"ollama app.exe";
    std::error_code ec;
    if (std::filesystem::is_regular_file(app, ec) && start_detached(app, L"")) return true;
  }
  auto ollama = ollama_binary();
  return ollama && start_detached(*ollama, L"serve");
}

}  // namespace

std::optional<int> parse_port(const std::string& text) {
  auto body = json::parse(text, nullptr, false);
  if (!body.is_object() || !body.contains("port") || !body["port"].is_number_unsigned()) return std::nullopt;
  auto port = body["port"].get<unsigned long long>();
  if (port == 0 || port > 65535) return std::nullopt;
  return static_cast<int>(port);
}

std::vector<int> candidate_ports(std::optional<int> configured, int saved) {
  std::vector<int> ports;
  std::vector<int> all;
  if (configured) all.push_back(*configured);
  all.insert(all.end(), {saved, 1234, 1235});
  for (int port : all)
    if (port > 0 && std::find(ports.begin(), ports.end(), port) == ports.end()) ports.push_back(port);
  return ports;
}

std::string ollama_context_name(const std::string& model) {
  if (is_context_variant(model)) return model;
  return model + (model.find(':') == std::string::npos ? ":latest-james" : "-james");
}

bool is_context_variant(const std::string& model) { return model.size() > 6 && model.ends_with("-james"); }

std::string ollama_context_model(const std::string& model, int port) {
  static std::mutex mutex;
  static std::set<std::string> ready;
  if (!valid_model_id(model) || is_context_variant(model)) return model;
  auto variant = ollama_context_name(model);
  {
    std::lock_guard lock(mutex);
    if (ready.contains(variant)) return variant;
  }
  try {
    auto response = http({.method = "POST",
                          .url = "http://127.0.0.1:" + std::to_string(port) + "/api/create",
                          .headers = {{"Content-Type", "application/json"}},
                          .body = json{{"model", variant}, {"from", model}, {"parameters", {{"num_ctx", kOllamaContext}}}, {"stream", false}}.dump(),
                          .timeout_ms = 60000});
    if (!response.ok()) return model;
  } catch (const std::exception&) {
    return model;
  }
  std::lock_guard lock(mutex);
  ready.insert(variant);
  return variant;
}

std::optional<std::vector<std::string>> chat_models(const json& body) {
  if (!body.is_object() || !body.contains("data") || !body["data"].is_array()) return std::nullopt;
  std::vector<std::string> ids;
  for (auto& row : body["data"]) {
    if (!row.is_object() || !row.contains("id") || !row["id"].is_string()) continue;
    auto id = row["id"].get<std::string>();
    // Eingebettete Modelle und James' eigene Varianten mit großem Kontext gehören nicht in die Auswahl.
    if (to_lower_ascii(id).find("embed") != std::string::npos || is_context_variant(id)) continue;
    if (trim(id).empty() || id.size() > 200 || has_control(id)) continue;
    ids.push_back(id);
  }
  std::sort(ids.begin(), ids.end());
  ids.erase(std::unique(ids.begin(), ids.end()), ids.end());
  return ids;
}

bool valid_model_id(const std::string& model) {
  if (model.empty() || model.size() > 120 || model[0] == '-') return false;
  return std::all_of(model.begin(), model.end(), [](char c) {
    return isalnum(static_cast<unsigned char>(c)) || std::string_view("/._:@-").find(c) != std::string_view::npos;
  });
}

std::vector<std::string> installed_lmstudio(const std::filesystem::path& home) {
  // Heruntergeladene Repos: models/<Herausgeber>/<Repo>/...gguf
  std::vector<std::string> repos;
  for (auto& user : subdirs(home / L"models"))
    for (auto& repo : subdirs(user))
      if (has_model_file(repo))
        repos.push_back(to_lower_ascii(narrow(user.filename().wstring()) + "/" + narrow(repo.filename().wstring())));
  // Katalogmodelle (z. B. qwen/qwen3.5-9b) verweisen in hub/models auf ihre Repos; diese Kennung nutzt auch der Server.
  std::vector<std::string> ids;
  std::vector<std::string> covered;
  for (auto& owner : subdirs(home / L"hub" / L"models"))
    for (auto& model : subdirs(owner)) {
      json manifest;
      try {
        manifest = json::parse(read_file(model / L"manifest.json"), nullptr, false);
      } catch (...) {
        continue;
      }
      if (!manifest.is_object() || !manifest.contains("dependencies") || !manifest["dependencies"].is_array()) continue;
      bool installed = false;
      for (auto& dep : manifest["dependencies"]) {
        if (!dep.is_object() || !dep.contains("sources") || !dep["sources"].is_array()) continue;
        for (auto& source : dep["sources"]) {
          if (!source.is_object() || !source.contains("user") || !source.contains("repo") || !source["user"].is_string() ||
              !source["repo"].is_string())
            continue;
          auto key = to_lower_ascii(source["user"].get<std::string>() + "/" + source["repo"].get<std::string>());
          if (std::find(repos.begin(), repos.end(), key) != repos.end()) {
            installed = true;
            covered.push_back(key);
          }
        }
      }
      if (installed) ids.push_back(narrow(owner.filename().wstring()) + "/" + narrow(model.filename().wstring()));
    }
  for (auto& repo : repos)
    if (std::find(covered.begin(), covered.end(), repo) == covered.end()) ids.push_back(repo);
  std::erase_if(ids, [](const std::string& id) { return !chat_model_name(id); });
  sort_unique(ids);
  return ids;
}

std::vector<std::string> installed_ollama(const std::filesystem::path& models_dir) {
  // manifests/<Registry>/<Namensraum>/<Modell>/<Tag>; Standard-Registry und "library" lässt Ollama im Namen weg.
  std::vector<std::string> ids;
  for (auto& host : subdirs(models_dir / L"manifests"))
    for (auto& space : subdirs(host))
      for (auto& model : subdirs(space)) {
        std::error_code ec;
        for (auto it = std::filesystem::directory_iterator(model, ec); !ec && it != std::filesystem::directory_iterator(); it.increment(ec)) {
          if (!it->is_regular_file(ec)) continue;
          auto registry = narrow(host.filename().wstring());
          auto ns = narrow(space.filename().wstring());
          std::string name = narrow(model.filename().wstring()) + ":" + narrow(it->path().filename().wstring());
          if (ns != "library") name = ns + "/" + name;
          if (registry != "registry.ollama.ai") name = registry + "/" + name;
          ids.push_back(name);
        }
      }
  std::erase_if(ids, [](const std::string& id) { return !chat_model_name(id); });
  sort_unique(ids);
  return ids;
}

bool wake_local(const std::string& provider, int port) {
  if (probe(port)) return true;
  if (provider == "ollama") return start_ollama() && wait_for({port}).has_value();
  if (provider != "lmstudio") return false;
  auto home = lmstudio_home();
  return home && start_lmstudio(*home) && wait_for({port}).has_value();
}

LocalModels discover(const std::string& provider, int saved_port) {
  std::optional<std::pair<int, Probe>> found;
  if (provider == "ollama") {
    if (auto result = probe(kOllamaPort)) found = std::pair{kOllamaPort, *result};
    if (!found) {
      // Ohne Server: installierte Modelle von der Festplatte zeigen, Ollama startet beim ersten Chat.
      if (auto dir = ollama_models_dir())
        if (auto models = installed_ollama(*dir); !models.empty()) return {kOllamaPort, models, false};
      if (!start_ollama())
        throw Error("Ollama wurde auf diesem PC nicht gefunden. Bitte Ollama von ollama.com installieren.");
      found = wait_for({kOllamaPort});
    }
    if (!found) throw Error("Ollama antwortet nicht. Bitte Ollama öffnen und erneut versuchen.");
  } else if (provider == "lmstudio") {
    auto home = lmstudio_home();
    auto ports = candidate_ports(home ? configured_port(*home) : std::nullopt, saved_port);
    for (int port : ports)
      if (auto result = probe(port)) {
        found = std::pair{port, *result};
        break;
      }
    if (!found && home)
      if (auto models = installed_lmstudio(*home); !models.empty()) return {ports.front(), models, false};
    if (!found) {
      if (!home || !start_lmstudio(*home))
        throw Error("LM Studio wurde auf diesem PC nicht gefunden. Bitte LM Studio installieren und einmal öffnen.");
      found = wait_for(ports);
    }
    if (!found) throw Error("LM Studio antwortet nicht. Bitte LM Studio öffnen und erneut versuchen.");
  } else {
    throw Error("Ungültiger lokaler Anbieter.");
  }
  if (!found->second.ok) throw Error(found->second.error);
  return {found->first, found->second.models};
}

std::optional<double> PullProgress::line(std::string_view text) {
  auto item = json::parse(text, nullptr, false);
  if (!item.is_object()) return std::nullopt;
  if (auto error = item.find("error"); error != item.end() && error->is_string())
    throw Error("Ollama konnte das Modell nicht laden: " + error->get<std::string>());
  if (item.value("status", "") == "success") {
    success_ = true;
    shown_ = 1;
    return 1.0;
  }
  auto digest = item.find("digest");
  auto total = item.find("total");
  if (digest == item.end() || !digest->is_string() || total == item.end() || !total->is_number()) return std::nullopt;
  auto key = digest->get<std::string>();
  auto found = std::ranges::find(layers_, key, &std::pair<std::string, Layer>::first);
  auto& layer = found != layers_.end() ? found->second : layers_.emplace_back(key, Layer{}).second;
  layer.total = std::max(0.0, total->get<double>());
  if (auto done = item.find("completed"); done != item.end() && done->is_number())
    layer.completed = std::clamp(done->get<double>(), 0.0, layer.total);
  double sum = 0, size = 0;
  for (auto& [name, part] : layers_) {
    sum += part.completed;
    size += part.total;
  }
  // Erst ab einer großen Datei aussagekräftig; danach nie rückwärts, auch wenn weitere Dateien dazukommen.
  if (size < 100.0 * 1024 * 1024) return std::nullopt;
  shown_ = std::max(shown_, std::min(sum / size, 0.999));
  return shown_;
}

namespace {

/// Lädt über die Schnittstelle des laufenden Ollama-Servers, damit der Fortschritt sichtbar ist.
void pull_ollama(const std::string& model, const std::function<void(double)>& progress) {
  PullProgress pull;
  std::string pending;
  auto feed = [&](std::string_view line) {
    if (auto part = pull.line(line); part && progress) progress(*part);
  };
  HttpRequest request{.method = "POST",
                      .url = "http://127.0.0.1:" + std::to_string(kOllamaPort) + "/api/pull",
                      .headers = {{"Content-Type", "application/json"}},
                      .body = json{{"model", model}, {"stream", true}}.dump(),
                      // Beim Prüfen großer Dateien schweigt Ollama einige Zeit.
                      .timeout_ms = 10 * 60 * 1000,
                      .max_bytes = 64 * 1024 * 1024,
                      .on_data = [&](std::string_view bytes) {
                        pending.append(bytes);
                        for (auto end = pending.find('\n'); end != std::string::npos; end = pending.find('\n')) {
                          auto line = pending.substr(0, end);
                          pending.erase(0, end + 1);
                          feed(line);
                        }
                      }};
  auto response = http(request);
  if (!pending.empty()) feed(pending);
  if (!response.ok()) {
    auto body = json::parse(response.body, nullptr, false);
    auto message = body.is_object() && body.contains("error") && body["error"].is_string() ? body["error"].get<std::string>()
                                                                                         : "HTTP " + std::to_string(response.status);
    throw Error("Ollama konnte das Modell nicht laden: " + message);
  }
  if (!pull.succeeded())
    throw Error("Das Modell " + model + " konnte nicht geladen werden. Bitte Internetverbindung und freien Speicher prüfen.");
}

}  // namespace

void download_model(const std::string& provider, const std::string& model, const std::function<void(double)>& progress) {
  if (!valid_model_id(model)) throw Error("Ungültiger Modellname.");
  std::filesystem::path program;
  std::vector<std::wstring> args;
  if (provider == "lmstudio") {
    auto home = lmstudio_home();
    auto lms = home ? lms_binary(*home) : std::nullopt;
    if (!lms) throw Error("LM Studio wurde auf diesem PC nicht gefunden.");
    program = *lms;
    args = {L"get", widen(model), L"--yes"};
  } else if (provider == "ollama") {
    // Der Download läuft im Ollama-Server; der muss dafür laufen.
    if (!wake_local("ollama", kOllamaPort))
      throw Error(ollama_binary() ? "Ollama konnte nicht gestartet werden. Bitte Ollama öffnen."
                                  : "Ollama wurde auf diesem PC nicht gefunden.");
    return pull_ollama(model, progress);
  } else {
    throw Error("Ungültiger lokaler Anbieter.");
  }
  auto result = run_hidden(program, args, {}, std::chrono::hours(1));
  if (!result.started) throw Error("Der Download konnte nicht gestartet werden.");
  if (!result.finished) throw Error("Der Download dauert zu lange.");
  if (result.exit_code != 0)
    throw Error("Das Modell " + model + " konnte nicht geladen werden. Bitte Internetverbindung und freien Speicher prüfen.");
}

}  // namespace james
