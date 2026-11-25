// Jarvis Money Engine: ein kleines Online-Geschäft mit digitalen Produkten, so selbstständig wie erlaubt.
// Module: Opportunity Scanner und Market Research (MarketResearchAgent), Product Creator (ProductDevelopmentAgent),
// Marketing, Sales Manager, Customer Support, Revenue Tracker (FinanceAgent) und der BusinessOrchestrator.
// Veröffentlichen, Verträge und Zahlungen macht immer ein Mensch nach einer Freigabe; siehe docs/MONEY-ENGINE.md.
#pragma once

#include <atomic>
#include <filesystem>
#include <functional>
#include <map>
#include <optional>
#include <mutex>
#include <string>
#include <utility>
#include <vector>

#include "agent.hpp"
#include "autopilot.hpp"
#include "db.hpp"

namespace james {

inline constexpr size_t kEngineMaxFiles = 6;
inline constexpr size_t kEngineMaxFileBytes = 200000;

/// KI für die Engine: `ask` ohne Werkzeuge (Texte, JSON), `research` mit Websuche. Beide werfen bei Fehler oder Stopp.
struct EngineAI {
  AskModel ask;
  AskModel research;
  /// Zeichen aller Anfragen und Antworten dieses Zyklus (für die Kostenschätzung).
  std::function<long long()> characters = [] { return 0LL; };
  /// KI-Preis je Million Tokens in USD; 0 = Pauschale oder lokal.
  double price_per_million = 0;
};

/// Kleinbuchstaben, Ziffern und Bindestriche; höchstens 40 Zeichen. Leer = „produkt“.
std::string engine_slug(const std::string& text);
/// Produktdateien aus der KI-Antwort: höchstens 6, Endungen .md .csv .html .txt, je höchstens 200 KB, sichere Namen. Wirft `Error`.
std::vector<std::pair<std::string, std::string>> parse_product_files(const json& answer);
/// Bewertung einer Marktrecherche: Nachfrage und Konkurrenz 1–5 (5 = wenig Konkurrenz), Belege mit Links.
/// „go“ nur bei Nachfrage ≥ 3, Konkurrenz ≥ 3 und mindestens einem Beleg. Liefert die gesäuberten Felder.
json judge_research(const json& answer);
/// Echte Einnahmen und Ausgaben je Währung, Gewinn, und getrennt die geschätzten KI-Kosten.
json engine_finance(const json& entries);
/// Fortschrittsbericht aus dem Zustand, ohne KI und ohne erfundene Zahlen.
std::string engine_report(const json& status);
/// Lernhinweis für den Scanner: Nischen mit Verkäufen und veröffentlichte Produkte ohne Verkauf.
std::string engine_lessons(const json& products, const json& money);

class MoneyEngine {
 public:
  struct Hooks {
    std::function<void(const std::string& title, const std::string& text)> notify = [](const std::string&, const std::string&) {};
    std::function<void(const json& status)> changed = [](const json&) {};
  };
  /// `folder` = Ordner für Produktdateien.
  MoneyEngine(Db& db, std::filesystem::path folder, Hooks hooks);

  /// Alles fürs Dashboard: Pipeline, Freigaben, Produkte, Ideen, Finanzen, Protokoll, Bericht.
  json status();
  /// Ein Durchlauf des Orchestrators: höchstens ein Schritt je Modul. Läuft synchron; Fehler einzelner Module werden protokolliert.
  json run_cycle(const EngineAI& ai, long long now, const std::atomic<bool>* cancel);
  /// Freigabe beantworten. Bei „Ja“ zum Veröffentlichen wird das Produkt „freigegeben“; hochladen muss der Mensch.
  json decide(long long approval, bool yes, long long now);
  /// Produkt, auf das sich eine Freigabe bezieht; 0, wenn es keine solche Freigabe gibt.
  long long approval_product(long long approval);
  /// Der Mensch hat das Produkt veröffentlicht (Adresse der Verkaufsseite).
  json mark_published(long long product, const std::string& url, long long now);
  /// Echte Buchungen, vom Menschen eingetragen.
  json record_sale(long long product, long long cents, const std::string& currency, const std::string& note, long long now);
  json record_expense(long long cents, const std::string& currency, const std::string& note, long long now);
  /// Antwortentwurf auf eine Kundenfrage zu einem Produkt; senden muss der Mensch.
  std::string support_reply(const EngineAI& ai, long long product, const std::string& question);
  json set_daily(bool daily, long long now);
  /// Was für einen Gumroad-Entwurf gebraucht wird: name, description, price_cents, tags, files (Pfade). nullopt = nicht freigegeben.
  std::optional<json> gumroad_job(long long product);
  /// Merkt sich den angelegten Gumroad-Entwurf am Produkt.
  json attach_gumroad(long long product, const json& draft, long long now);
  /// Gleicht mit Gumroad ab: Veröffentlichte Entwürfe gelten als veröffentlicht, neue Verkäufe (USD) kommen als echte Einnahme.
  json sync_gumroad(const std::map<std::string, json>& sales, long long now);
  /// Fehler eines Moduls oder einer Anbindung ins Protokoll schreiben.
  void note(long long now, const std::string& module, const std::string& level, const std::string& text) { log(now, module, level, text); }
  /// Soll heute ein Zyklus von selbst laufen? (eingeschaltet, letzter Zyklus über 20 Stunden her)
  bool wants_daily_cycle(long long now);
  void set_running(bool running, const std::string& step = "");
  std::filesystem::path folder() const { return folder_; }

 private:
  void log(long long now, const std::string& module, const std::string& level, const std::string& text);
  void step(const std::string& text);
  json config();
  bool scan(const EngineAI& ai, long long now);
  bool research(const EngineAI& ai, long long now);
  bool create(const EngineAI& ai, long long now);
  bool review(const EngineAI& ai, long long now);
  bool market(const EngineAI& ai, long long now);
  void write_files(const std::filesystem::path& dir, const std::vector<std::pair<std::string, std::string>>& files);

  Db& db_;
  std::filesystem::path folder_;
  Hooks hooks_;
  std::mutex mutex_;
  bool running_ = false;
  std::string step_;
};

}  // namespace james
