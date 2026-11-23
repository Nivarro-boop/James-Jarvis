// Bezahlte Aufträge: Auswahl im Zeitbudget, Prämiensuche auf GitHub, Demo-Modus und feste Sprachbefehle.
#pragma once

#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "agent.hpp"

namespace james {

struct PaidIssue {
  std::string title, url, reward;
  /// Herkunft: leer = GitHub-Suche, sonst z. B. „Opire“ oder „Superteam Earn“.
  std::string source;
  /// Kurzer Hinweis, etwa „Wettbewerb · 120 Einreichungen · bis 13.12.“.
  std::string note;
};

/// Wählt aus bis zu 16 Aufträgen den höchsten Überschuss im Zeitbudget; bei Gleichstand die kürzere Zeit.
/// Wirft `Error` bei ungültiger Anfrage.
json plan_paid_work(const json& request);
/// Offene GitHub-Aufträge mit genannter Prämie aus einer Antwort der GitHub-Suche.
std::vector<PaidIssue> paid_offers(const json& response);
/// Offene Prämien aus der öffentlichen Liste von Opire (nur GitHub-Issues, niemand beansprucht oder versucht sie).
std::vector<PaidIssue> opire_offers(const json& response);
/// Offene Superteam-Earn-Prämien (Schreiben, Video, Entwicklung; Auszahlung in Krypto an Gewinner) vor `now_iso` (UTC, ISO 8601).
std::vector<PaidIssue> superteam_offers(const json& response, const std::string& now_iso);
/// Weitere Quellen außer GitHub-Suche (Netzwerk): Superteam Earn. Fehler einer Quelle werden übersprungen.
std::vector<PaidIssue> search_other_offers(int timeout_ms);
/// Fragt die GitHub-Suche ab (Netzwerk).
std::vector<PaidIssue> search_paid_issues(int timeout_ms);
/// Text für eine Recherche-Übersicht, wie das Modell und die Sprachausgabe sie bekommen.
std::string research_summary(const json& status);

/// Dauer in Sekunden aus gesprochener Sprache („1h30min“, „eine halbe Stunde“). nullopt = keine gültige Dauer.
std::optional<long long> spoken_duration(const std::string& text);

/// Feste, eindeutige Sprachbefehle mit lokaler Aktion; alles andere geht an das Modell.
std::shared_ptr<Provider> direct_command(const std::string& text);
/// Demo ohne KI: reagiert auf Stichwörter mit Werkzeugaufrufen, sonst mit festem Text.
std::shared_ptr<Provider> demo_provider();

}  // namespace james
