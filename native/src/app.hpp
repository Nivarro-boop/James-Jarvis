// Zustand von James und alle Befehle, die die Oberfläche aufrufen kann.
#pragma once

#include <atomic>
#include <filesystem>
#include <functional>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <vector>

#include "agent.hpp"
#include "db.hpp"
#include "secrets.hpp"
#include "tools.hpp"
#include "voice_server.hpp"

namespace james {

/// Fenster- und Systemfunktionen, die main.cpp bereitstellt.
struct Desktop {
  /// Wirft `Error`, wenn die Tastenkombination ungültig oder belegt ist.
  std::function<void(const std::string& hotkey)> set_hotkey = [](const std::string&) {};
  std::function<void(bool)> set_autostart = [](bool) {};
};

class App {
 public:
  /// `dir` = Datenordner; leer = nur im Speicher (Tests).
  explicit App(const std::filesystem::path& dir, Emitter emit, Desktop desktop = {});
  /// Führt einen Befehl aus und liefert sein Ergebnis. Wirft `Error` mit Meldung für die Oberfläche.
  json invoke(const std::string& command, const json& args);
  json settings();
  /// Wartet, bis eine laufende Antwort fertig ist (Tests, Beenden).
  void wait_idle();

 private:
  json bootstrap();
  void save(json settings);
  void send(const std::string& text);
  std::shared_ptr<Provider> pick_provider(const json& settings);
  std::string system_prompt(const json& settings);
  void check_api_key(const std::string& provider, const std::string& value);
  /// Sperrt Befehle, die nicht während einer Antwort laufen dürfen.
  struct Busy;

  std::filesystem::path settings_path_;
  Emitter emit_;
  Desktop desktop_;
  std::mutex mutex_;
  json settings_;
  std::unique_ptr<Secrets> secrets_;
  std::unique_ptr<Db> db_;
  Registry registry_ = Registry::standard();
  std::vector<Msg> history_;
  std::optional<long long> conversation_;
  std::atomic<unsigned long long> turn_{0};
  std::atomic<bool> busy_{false};
  std::atomic<bool> cancel_{false};
  PendingConfirmations pending_;
  VoiceServer voice_;
  std::vector<std::string> warnings_;
};

std::string system_prompt_text(const std::string& name, const std::string& now);
std::string memory_prompt(const std::vector<std::pair<long long, std::string>>& facts);

}  // namespace james
