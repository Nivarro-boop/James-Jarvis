// Autopilot: James sucht bezahlte GitHub-Aufträge, löst kleine davon allein und reicht sie als Pull Request ein.
// Fremder Code läuft nie auf diesem PC: James liest und ändert Dateien nur über die GitHub-API.
#pragma once

#include <atomic>
#include <filesystem>
#include <functional>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <thread>
#include <vector>

#include "agent.hpp"
#include "business.hpp"

namespace james {

/// Grenzen eines Laufs. Sie schützen das GitHub-Konto des Nutzers und die Projekte vor Massen-Einreichungen.
inline constexpr int kAutopilotMaxSubmissions = 3;
inline constexpr int kAutopilotMaxCandidates = 12;
inline constexpr size_t kAutopilotMaxFiles = 3;
inline constexpr size_t kAutopilotMaxEdits = 12;
inline constexpr size_t kAutopilotMaxFileBytes = 60000;
inline constexpr long long kAutopilotMinSeconds = 60;
inline constexpr long long kAutopilotMaxSeconds = 8 * 3600;

struct IssueRef {
  std::string owner, repo;
  long long number = 0;
};

/// `https://github.com/owner/repo/issues/123` → IssueRef. nullopt bei allem anderen.
std::optional<IssueRef> parse_issue_url(const std::string& url);

/// Das erste vollständige JSON-Objekt in einer Modellantwort (auch in ```json-Blöcken). Wirft `Error`.
json extract_json(const std::string& text);

struct Edit {
  std::string path, find, replace;
};

/// Liest die Änderungen aus der Modellantwort. Nur Dateien aus `allowed`, keine Workflows, höchstens
/// kAutopilotMaxEdits Stellen. Wirft `Error`, wenn etwas davon verletzt ist.
std::vector<Edit> parse_edits(const json& plan, const std::set<std::string>& allowed);

/// Wendet die Änderungen einer Datei an. Jeder Suchtext muss genau einmal vorkommen. Wirft `Error`.
std::string apply_edits(std::string content, const std::vector<Edit>& edits);

/// Pfad sicher für die GitHub-API: Segmente kodiert, Schrägstriche bleiben.
std::string encode_repo_path(const std::string& path);

/// Text des Pull Requests: Zusammenfassung, Issue-Verweis, Algora-Anspruch und KI-Hinweis.
std::string pr_body(const IssueRef& issue, const std::string& summary);

/// Kurzer Text über den Zustand für das Modell und die Sprachausgabe.
std::string autopilot_summary(const json& status);

/// Hat schon jemand angekündigt, an dem Issue zu arbeiten (/attempt, /claim, „working on“)?
bool someone_working(const json& comments);

/// Modellaufruf: Systemanweisung und Auftrag → Antworttext. Wirft bei Fehlern oder Stopp.
using AskModel = std::function<std::string(const std::string& system, const std::string& prompt)>;

class Autopilot {
 public:
  struct Hooks {
    /// Benachrichtigung am Ende eines Laufs.
    std::function<void(const std::string& title, const std::string& text)> notify = [](const std::string&, const std::string&) {};
    /// Meldet jede Änderung des Zustands an die Oberfläche.
    std::function<void(const json& status)> changed = [](const json&) {};
  };

  /// `store` = Datei für frühere Ergebnisse; leer = nur im Speicher.
  Autopilot(std::filesystem::path store, Hooks hooks);
  ~Autopilot();

  /// Startet einen Lauf. Wirft `Error`, wenn schon einer läuft oder die Dauer ungültig ist.
  json start(long long seconds, std::shared_ptr<Provider> provider, std::string token, long long now);
  json stop();
  json status();

 private:
  struct Result {
    std::string title, url, reward, status, detail, pr;
  };
  void run(std::stop_token stop, std::shared_ptr<Provider> provider, std::string token);
  void work_on(const PaidIssue& offer, const AskModel& ask, const std::string& token, std::stop_token stop);
  void submit(const IssueRef& ref, const json& repo, const std::string& token, const std::string& title, const std::string& summary,
              const std::vector<std::pair<std::string, std::string>>& files, Result& result);
  void step(const std::string& text);
  void record(Result result);
  void persist_locked();
  json status_locked();

  std::filesystem::path store_;
  Hooks hooks_;
  std::mutex mutex_;
  std::string state_ = "idle";
  long long started_ = 0, deadline_ = 0;
  std::string step_;
  int submitted_ = 0;
  std::vector<Result> results_;
  std::set<std::string> done_urls_;
  std::string login_;
  std::jthread worker_;
};

}  // namespace james
