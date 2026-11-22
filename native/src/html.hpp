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

}  // namespace james
