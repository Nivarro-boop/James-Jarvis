// Zustand von James und alle Befehle, die die Oberfläche aufrufen kann.
#pragma once

#include <atomic>
#include <condition_variable>
#include <deque>
#include <filesystem>
#include <functional>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <thread>
#include <vector>

#include "agent.hpp"
#include "autopilot.hpp"
#include "gumroad.hpp"
#include "money_engine.hpp"
#include "db.hpp"
#include "mcp.hpp"
#include "providers.hpp"
#include "secrets.hpp"
#include "tools.hpp"
#include "voice_server.hpp"

namespace james {

/// Fenster- und Systemfunktionen, die main.cpp bereitstellt.
struct Desktop {
  /// Wirft `Error`, wenn die Tastenkombination ungültig oder belegt ist.
  std::function<void(const std::string& hotkey)> set_hotkey = [](const std::string&) {};
  std::function<void(bool)> set_autostart = [](bool) {};
  /// Windows-Benachrichtigung über das Symbol im Infobereich.
  std::function<void(const std::string& title, const std::string& text)> notify = [](const std::string&, const std::string&) {};
};

/// Zählt, was lokale KI-Modelle gerechnet haben. Eine abgebrochene Antwort kann nach dem Ende
/// der App fertig werden; dann wird nichts mehr gespeichert.
struct UsageMeter {
  std::mutex mutex;
  Db* db = nullptr;
  Emitter emit;
  json last;
  void record(const LocalUsage& usage);
  json summary();
  void reset();
  void close();

 private:
  json summary_locked();
};

class App {
 public:
  /// `dir` = Datenordner; leer = nur im Speicher (Tests).
  explicit App(const std::filesystem::path& dir, Emitter emit, Desktop desktop = {});
  ~App();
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
  std::shared_ptr<UsageMeter> usage_ = std::make_shared<UsageMeter>();
  std::shared_ptr<McpHub> connectors_ = std::make_shared<McpHub>();
  Registry registry_ = Registry::standard().with_connectors(connectors_);
  std::vector<Msg> history_;
  std::optional<long long> conversation_;
  std::atomic<unsigned long long> turn_{0};
  std::atomic<bool> busy_{false};
  std::atomic<bool> cancel_{false};
  PendingConfirmations pending_;
  VoiceServer voice_;
  std::vector<std::string> warnings_;
  std::atomic<bool> transcribing_{false};
  /// Sätze einer Antwort werden nacheinander vertont, nie gleichzeitig.
  std::mutex speaking_;
  /// Anmeldung, Erneuerung und Abmeldung von ChatGPT nie gleichzeitig.
  std::mutex chatgpt_lock_;
  std::mutex google_lock_;
  /// Nächster Stand der Verbindungen für den Hintergrund; nur der neueste zählt.
  std::mutex refresh_mutex_;
  std::condition_variable_any refresh_wake_;
  std::optional<json> refresh_next_;
  /// Sucht im Hintergrund nach bezahlten Aufträgen, solange eine Suche läuft. Zuletzt, damit es zuerst endet.
  std::unique_ptr<Autopilot> autopilot_;
  /// Jarvis Money Engine; ein Zyklus läuft im eigenen Thread und lässt sich stoppen.
  std::unique_ptr<MoneyEngine> engine_;
  std::atomic<bool> engine_cancel_{false};
  /// Ein Zyklus ist gestartet und sein Thread noch nicht fertig.
  std::atomic<bool> engine_busy_{false};
  /// Routine-Thread und Befehle schreiben beide; daher atomar.
  std::atomic<long long> last_gumroad_sync_{0};
  /// Legt nach einer Freigabe den Gumroad-Entwurf an (wenn verbunden); Fehler landen im Protokoll.
  void gumroad_draft(long long product);
  json engine_command(const json& args);
  EngineAI engine_ai(const json& current, std::shared_ptr<std::atomic<long long>> characters);
  /// Startet, zeigt oder stoppt den Autopiloten. Wirft `Error` mit Meldung für die Oberfläche.
  json autopilot_command(const std::string& action, std::optional<long long> seconds, bool funded = false);
  /// Im Hintergrund: Geld-Stand regelmäßig prüfen und aus dem Topf finanzierte Läufe starten.
  void autopilot_tick();
  /// Lernschleife nach Hermes Agent: Nach passenden Antworten prüft James im Hintergrund, ob er sich etwas merken
  /// oder eine Fähigkeit anlegen soll. Läuft nur, solange der Nutzer nicht fragt.
  struct LearnJob {
    std::shared_ptr<Provider> provider;
    std::string transcript;
  };
  std::mutex learn_mutex_;
  std::condition_variable_any learn_wake_;
  std::deque<LearnJob> learn_queue_;
  int turns_since_learn_ = 0;
  std::atomic<bool> learn_cancel_{false};
  void maybe_learn(const json& current, const std::shared_ptr<Provider>& provider, const std::vector<Msg>& local, size_t initial,
                   const std::string& text);
  void learn_loop(std::stop_token stop);
  void routine_loop(std::stop_token stop);
  void run_routine(long long id, const std::string& prompt, const std::string& at, int days, const std::atomic<bool>& cancel);
  json routines_list();
  std::jthread research_worker_;
  std::jthread reminder_worker_;
  std::jthread learn_worker_;
  std::jthread engine_worker_;
  std::jthread routine_worker_;
  /// Verbindet eingerichtete Apps im Hintergrund neu, ohne Speichern oder Start aufzuhalten.
  std::jthread connector_refresh_;
  void refresh_connectors_later(json connectors);
  void connector_loop(std::stop_token stop);
  void research_loop(std::stop_token stop);
  void reminder_loop(std::stop_token stop);
};

/// `today` = Datum (TT.MM.JJJJ). Ohne Uhrzeit, damit der Prompt einen ganzen Tag gleich bleibt.
std::string system_prompt_text(const std::string& name, const std::string& today);
/// Kurzer Prompt für Hilfsagenten: eine Teilaufgabe, keine Rückfragen, knappes Ergebnis.
std::string subagent_prompt_text(const std::string& today);
std::string memory_prompt(const std::vector<std::pair<long long, std::string>>& facts);

}  // namespace james
