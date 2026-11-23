#include "gumroad.hpp"

#include "http.hpp"
#include "util.hpp"

namespace james {

namespace {

const char* const kApi = "https://api.gumroad.com/v2";

HttpResponse call(const std::string& method, const std::string& path, const std::string& token,
                  std::vector<std::pair<std::string, std::string>> fields = {}) {
  fields.insert(fields.begin(), {"access_token", token});
  HttpRequest request{.method = method, .url = std::string(kApi) + path, .headers = {{"User-Agent", "James-Desktop"}}, .timeout_ms = 60000};
  if (method == "GET") {
    request.url += "?" + form_encode(fields);
  } else {
    request.headers.push_back({"Content-Type", "application/x-www-form-urlencoded"});
    request.body = form_encode(fields);
  }
  return http(request);
}

/// Textfeld oder leer, auch wenn Gumroad null schickt.
std::string text_of(const json& object, const char* key) {
  auto it = object.is_object() ? object.find(key) : object.end();
  return it != object.end() && it->is_string() ? it->get<std::string>() : "";
}

json checked(const HttpResponse& response) {
  auto body = json::parse(response.body, nullptr, false);
  gumroad_check(body, response.status);
  return body;
}

}  // namespace

std::string form_encode(const std::vector<std::pair<std::string, std::string>>& fields) {
  std::string out;
  for (const auto& [key, value] : fields) {
    if (!out.empty()) out += '&';
    // Eckige Klammern in Schlüsseln wie files[][url] versteht Gumroad auch unkodiert.
    std::string name;
    for (char c : key) name += (c == '[' || c == ']') ? std::string(1, c) : url_encode(std::string(1, c));
    out += name + "=" + url_encode(value);
  }
  return out;
}

std::string paragraphs_html(const std::string& text) {
  std::string out, paragraph;
  auto flush = [&] {
    auto t = trim(paragraph);
    paragraph.clear();
    if (t.empty()) return;
    std::string escaped;
    for (char c : t) {
      switch (c) {
        case '<': escaped += "&lt;"; break;
        case '>': escaped += "&gt;"; break;
        case '&': escaped += "&amp;"; break;
        case '"': escaped += "&quot;"; break;
        case '\n': escaped += "<br>"; break;
        default: escaped += c;
      }
    }
    out += "<p>" + escaped + "</p>";
  };
  for (size_t i = 0; i < text.size(); ++i) {
    if (text[i] == '\n' && i + 1 < text.size() && text[i + 1] == '\n') {
      flush();
      while (i + 1 < text.size() && text[i + 1] == '\n') ++i;
    } else if (text[i] != '\r') {
      paragraph += text[i];
    }
  }
  flush();
  return out;
}

void gumroad_check(const json& body, int status) {
  if (status == 401) throw Error("Gumroad hat den Zugangsschlüssel abgelehnt.");
  if (status == 429) throw Error("Gumroad bittet um eine Pause (zu viele Anfragen). Später erneut versuchen.");
  if (!body.is_object()) throw Error("Gumroad hat keine gültige Antwort geliefert (HTTP " + std::to_string(status) + ").");
  if (!body.value("success", false)) {
    auto message = text_of(body, "message");
    throw Error("Gumroad: " + (message.empty() ? "Anfrage fehlgeschlagen (HTTP " + std::to_string(status) + ")." : utf8_prefix(message, 300)));
  }
}

std::map<std::string, json> gumroad_sales_of(const json& body) {
  std::map<std::string, json> out;
  if (!body.is_object() || !body.contains("products") || !body["products"].is_array()) return out;
  for (const auto& p : body["products"]) {
    if (!p.is_object() || !p.contains("id") || !p["id"].is_string()) continue;
    auto number = [&](const char* key) { return p.contains(key) && p[key].is_number_integer() ? p[key].get<long long>() : 0LL; };
    out[p["id"].get<std::string>()] = {{"sales_count", number("sales_count")},
                                       {"sales_usd_cents", number("sales_usd_cents")},
                                       {"published", p.contains("published") && p["published"].is_boolean() && p["published"].get<bool>()},
                                       {"short_url", text_of(p, "short_url")}};
  }
  return out;
}

void gumroad_check_token(const std::string& token) { checked(call("GET", "/user", token)); }

std::string gumroad_upload(const std::string& token, const std::string& filename, const std::string& bytes) {
  auto presign = checked(call("POST", "/files/presign", token, {{"filename", filename}, {"file_size", std::to_string(bytes.size())}}));
  auto upload_id = text_of(presign, "upload_id");
  auto key = text_of(presign, "key");
  auto parts = presign.value("parts", json::array());
  if (upload_id.empty() || key.empty() || !parts.is_array() || parts.empty()) throw Error("Gumroad hat keinen Upload vorbereitet.");
  // Teile sind je 100 MB groß; Produkte der Money Engine bestehen aus einem Teil.
  constexpr size_t kPart = 100 * 1024 * 1024;
  std::vector<std::pair<std::string, std::string>> done;
  for (const auto& part : parts) {
    auto number = part.is_object() && part.contains("part_number") && part["part_number"].is_number_integer() ? part["part_number"].get<int>() : 0;
    auto url = text_of(part, "presigned_url");
    if (number < 1 || !url.starts_with("https://")) throw Error("Gumroad lieferte eine ungültige Upload-Adresse.");
    auto offset = static_cast<size_t>(number - 1) * kPart;
    if (offset > bytes.size()) break;
    auto response = http({.method = "PUT", .url = url, .body = bytes.substr(offset, kPart), .timeout_ms = 120000});
    auto etag = response.headers.contains("etag") ? response.headers.at("etag") : "";
    if (!response.ok() || etag.empty()) throw Error("Hochladen zu Gumroad fehlgeschlagen (HTTP " + std::to_string(response.status) + ").");
    done.emplace_back(std::to_string(number), etag);
  }
  std::vector<std::pair<std::string, std::string>> fields{{"upload_id", upload_id}, {"key", key}};
  for (const auto& [number, etag] : done) {
    fields.emplace_back("parts[][part_number]", number);
    fields.emplace_back("parts[][etag]", etag);
  }
  auto complete = checked(call("POST", "/files/complete", token, fields));
  auto file_url = text_of(complete, "file_url");
  if (!file_url.starts_with("https://")) throw Error("Gumroad hat den Upload nicht abgeschlossen.");
  return file_url;
}

json gumroad_create_draft(const std::string& token, const std::string& name, const std::string& description, long long price_cents,
                          const std::vector<std::string>& tags, const std::vector<std::string>& file_urls) {
  std::vector<std::pair<std::string, std::string>> fields{{"native_type", "digital"},
                                                          {"draft", "true"},
                                                          {"name", name},
                                                          {"description", paragraphs_html(description)},
                                                          {"price", std::to_string(price_cents)},
                                                          {"price_currency_type", "eur"}};
  for (const auto& tag : tags) fields.emplace_back("tags[]", tag);
  for (const auto& url : file_urls) fields.emplace_back("files[][url]", url);
  auto body = checked(call("POST", "/products", token, fields));
  auto product = body.value("product", json::object());
  if (!product.is_object() || !product.contains("id") || !product["id"].is_string()) throw Error("Gumroad hat kein Produkt angelegt.");
  return {{"id", product["id"]}, {"short_url", text_of(product, "short_url")}, {"published", product.contains("published") && product["published"].is_boolean() && product["published"].get<bool>()}};
}

std::map<std::string, json> gumroad_sales(const std::string& token) { return gumroad_sales_of(checked(call("GET", "/products", token))); }

}  // namespace james
