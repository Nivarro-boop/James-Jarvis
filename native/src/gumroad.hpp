// Gumroad über die offizielle API (https://gumroad.com/api): Produkte als unveröffentlichten Entwurf anlegen,
// Dateien hochladen und Verkaufszahlen lesen. Veröffentlichen klickt der Mensch selbst in Gumroad.
#pragma once

#include <map>
#include <string>
#include <utility>
#include <vector>

#include <nlohmann/json.hpp>

namespace james {

using json = nlohmann::json;

/// `a=b&c=d`, Werte URL-kodiert; Schlüssel wie `tags[]` bleiben lesbar.
std::string form_encode(const std::vector<std::pair<std::string, std::string>>& fields);
/// Absätze als HTML, Sonderzeichen maskiert.
std::string paragraphs_html(const std::string& text);
/// Wirft `Error` mit der Meldung von Gumroad, wenn `success` fehlt oder falsch ist.
void gumroad_check(const json& body, int status);
/// Verkäufe je Gumroad-Produkt aus GET /v2/products: id → {sales_count, sales_usd_cents, published, short_url}.
std::map<std::string, json> gumroad_sales_of(const json& body);

/// Netzwerk: prüft den Zugangsschlüssel (GET /v2/user). Wirft `Error`.
void gumroad_check_token(const std::string& token);
/// Netzwerk: lädt eine Datei hoch (presign, PUT der Teile, complete) und liefert die file_url.
std::string gumroad_upload(const std::string& token, const std::string& filename, const std::string& bytes);
/// Netzwerk: legt ein unveröffentlichtes Produkt an. Liefert {id, short_url}.
json gumroad_create_draft(const std::string& token, const std::string& name, const std::string& description, long long price_cents,
                          const std::vector<std::string>& tags, const std::vector<std::string>& file_urls);
/// Netzwerk: alle eigenen Produkte mit Verkaufszahlen.
std::map<std::string, json> gumroad_sales(const std::string& token);

}  // namespace james
