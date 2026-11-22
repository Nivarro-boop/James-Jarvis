#include "local_llm.hpp"

#include <algorithm>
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

std::optional<std::vector<std::string>> chat_models(const json& body) {
  if (!body.is_object() || !body.contains("data") || !body["data"].is_array()) return std::nullopt;
  std::vector<std::string> ids;
  for (auto& row : body["data"]) {
    if (!row.is_object() || !row.contains("id") || !row["id"].is_string()) continue;
    auto id = row["id"].get<std::string>();
    if (to_lower_ascii(id).find("embed") != std::string::npos) continue;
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

void download_model(const std::string& provider, const std::string& model) {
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
    auto ollama = ollama_binary();
    if (!ollama) throw Error("Ollama wurde auf diesem PC nicht gefunden.");
    program = *ollama;
    args = {L"pull", widen(model)};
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
