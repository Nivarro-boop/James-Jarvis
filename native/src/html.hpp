// HTML zu Text und Treffer der DuckDuckGo-Suche.
#pragma once

#include <optional>
#include <string>
#include <vector>

namespace james {

struct SearchHit {
  std::string title, url, snippet;
};

std::string decode_entities(const std::string& text);
std::string html_to_text(const std::string& html);
std::string percent_decode(const std::string& text);
/// Ziel eines DuckDuckGo-Links; nur http(s).
std::optional<std::string> unwrap_redirect(const std::string& href);
std::vector<SearchHit> parse_search(const std::string& html, size_t limit);
/// Prüft eine Adresse, die James im Browser öffnen darf: http(s), Server, keine Zugangsdaten.
bool safe_browser_url(const std::string& url);

/// So viele Zeichen Seitentext gehen höchstens an das Modell.
constexpr size_t kMaxPageChars = 12000;
/// true = Adresse im eigenen Rechner oder Netz. nullopt = keine IP-Adresse.
std::optional<bool> is_blocked_ip(const std::string& text);
/// Adresse zum Lesen im Hintergrund: nur https, kein Port, keine Zugangsdaten, nicht das eigene Netz. Wirft `Error`.
std::string check_fetch_url(const std::string& raw);
/// Servername einer Adresse (klein, ohne Port); leer, wenn ungültig.
std::string url_host(const std::string& url);
/// Ziel einer Weiterleitung relativ zur bisherigen Adresse.
std::string resolve_url(const std::string& base, const std::string& location);
std::optional<std::string> page_title(const std::string& html);
/// Kürzt auf höchstens `max` Zeichen und merkt das an.
std::string clip_chars(const std::string& text, size_t max);
/// Entfernt HTML-Markierungen aus kurzen Ausschnitten (Wikipedia-Suche).
std::string plain_snippet(const std::string& html);

}  // namespace james
