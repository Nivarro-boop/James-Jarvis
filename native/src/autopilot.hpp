// Autopilot: James sucht bezahlte GitHub-Aufträge, löst kleine davon allein und reicht sie als Pull Request ein.
// Fremder Code läuft nie auf diesem PC: James liest und ändert Dateien nur über die GitHub-API.
#pragma once

#include <atomic>
#include <filesystem>
#include <functional>
#include <map>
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

/// Erfolg früherer Einreichungen, je Projekt („owner/repo“, klein) und je Art der Aufgabe (docs, bug …).
struct Track {
  int sent = 0, accepted = 0, paid = 0, rejected = 0;
  /// Bewährt = angenommen oder bezahlt; Ablehnungen ziehen ab.
  int score() const { return paid * 5 + accepted * 3 - rejected * 2; }
};
struct Strategy {
  std::map<std::string, Track> repos, kinds;
};
/// Wertet die gespeicherten Ergebnisse aus (Feld "pay" und "kind").
Strategy learn_strategy(const json& results);
/// Bewährte Projekte zuerst; Projekte mit mindestens zwei Ablehnungen und keiner Annahme fallen weg.
std::vector<PaidIssue> rank_offers(std::vector<PaidIssue> offers, const Strategy& strategy);
/// Hinweis für die KI, welche Arten von Aufgaben bisher angenommen oder abgelehnt wurden. Leer ohne Erfahrung.
std::string strategy_hint(const Strategy& strategy);

/// Kurzer Text über den Zustand für das Modell und die Sprachausgabe.
std::string autopilot_summary(const json& status);

/// Betrag aus einer Prämie wie „$42.50“, „500 USDC“, „€30“ oder „1.5k USD“: (Cent, Währung USD/EUR/GBP/CHF). nullopt = unklar.
std::optional<std::pair<long long, std::string>> parse_money(const std::string& reward);
/// Kasse: Einnahmen je Währung, geschätzte KI-Kosten (USD-Cent) und der Topf für neue Läufe:
/// `percent` % der USD-Einnahmen minus KI-Kosten. {"income": {"USD": …}, "costs_usd": …, "pool_usd": …}
json ledger_summary(const json& entries, int percent);
/// Startet James aus dem Topf einen neuen Lauf? Nur eingeschaltet, mit Einnahmen, positivem Topf und höchstens einmal in 20 Stunden.
bool should_self_fund(const json& summary, bool enabled, long long last_start, long long now);
/// Geschätzte KI-Kosten in USD-Cent: Zeichen / 4 = Tokens, mal Preis je Million Tokens; aufgerundet.
long long estimate_cost_cents(long long characters, double price_per_million);

/// `https://github.com/owner/repo/pull/7` → IssueRef mit der PR-Nummer. nullopt bei allem anderen.
std::optional<IssueRef> parse_pull_url(const std::string& url);
/// Stand des Geldes für einen eingereichten Auftrag: „offen“ (PR wartet), „angenommen“ (zusammengeführt),
/// „bezahlt“ (Algora meldet im Issue eine Auszahlung an `login`) oder „abgelehnt“ (ohne Zusammenführung geschlossen).
std::string payment_stage(const json& pull, const json& issue_comments, const std::string& login);
/// Text für „Wo ist mein Geld?“: Stand jedes eingereichten Auftrags und der nächste Schritt.
std::string money_summary(const json& status);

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
  /// `flat_rate` = Anbieter mit Pauschale (ChatGPT-Plan): keine KI-Kosten. `funded` = aus dem Topf gestartet.
  json start(long long seconds, std::shared_ptr<Provider> provider, std::string token, long long now, bool flat_rate = false, bool funded = false);
  json stop();
  json status();
  /// Fragt bei GitHub nach, ob eingereichte Pull Requests angenommen und bezahlt wurden (höchstens die 10 neuesten).
  /// Neu bezahlte Aufträge kommen als Einnahme in die Kasse.
  json check_payments(const std::string& token);
  /// Selbstfinanzierte Läufe ein/aus, Anteil der Einnahmen für neue Läufe und KI-Preis je Million Tokens (USD).
  json configure(bool self_funded, int percent, double price_per_million);
  /// Soll jetzt ein Lauf aus dem Topf starten?
  bool wants_funded_run(long long now);
  /// Zeitpunkt der letzten Prüfung des Geld-Stands (für die regelmäßige Prüfung im Hintergrund).
  long long last_check();

 private:
  struct Result {
    std::string title, url, reward, status, detail, pr;
    /// Geld-Stand eingereichter Aufträge: offen, angenommen, bezahlt oder abgelehnt; leer = noch nicht geprüft.
    std::string pay;
    /// Art der Aufgabe laut KI: docs, typo, bug, test, translation oder other.
    std::string kind;
  };
  json results_locked(size_t newest);
  struct Entry {
    long long time = 0, cents = 0;
    /// einnahme oder kosten
    std::string kind, currency, text, ref;
  };
  json ledger_locked();
  std::vector<Entry> ledger_;
  bool self_funded_ = false;
  int reinvest_percent_ = 50;
  double price_per_million_ = 5.0;
  bool flat_rate_ = false;
  long long last_funded_start_ = 0, last_check_ = 0;
  void run(std::stop_token stop, std::shared_ptr<Provider> provider, std::string token);
  void add_entry_locked(Entry entry);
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
