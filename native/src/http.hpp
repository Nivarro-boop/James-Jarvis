// HTTP über WinHTTP (in Windows eingebaut). Nur HTTPS ins Internet, HTTP nur zu 127.0.0.1.
#pragma once

#include <functional>
#include <map>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "util.hpp"

namespace james {

struct HttpRequest {
  std::string method = "GET";
  std::string url;
  std::vector<std::pair<std::string, std::string>> headers;
  std::string body;
  int timeout_ms = 120000;
  size_t max_bytes = 2 * 1024 * 1024;
  /// Bei erfolgreicher Antwort (2xx) erhält diese Funktion den Inhalt stückweise, sobald er eintrifft;
  /// `body` bleibt dann leer. Fehlerantworten landen weiter vollständig in `body`.
  std::function<void(std::string_view)> on_data;
};

struct HttpResponse {
  int status = 0;
  std::string body;
  /// Ziel einer Weiterleitung und Inhaltstyp (klein geschrieben); leer, wenn nicht gesendet.
  std::string location, content_type;
  /// Alle Header, Namen klein geschrieben.
  std::map<std::string, std::string> headers;
  bool ok() const { return status >= 200 && status < 300; }
};

/// Netzwerkfehler. `transient` = Verbindung oder Zeitüberschreitung; ein neuer Versuch kann helfen.
struct NetError : Error {
  bool transient;
  bool connect;
  NetError(const std::string& message, bool transient_, bool connect_)
      : Error(message), transient(transient_), connect(connect_) {}
};

HttpResponse http(const HttpRequest& request);

/// Zerlegt einen Server-Sent-Events-Strom in Ereignisse; meldet die `data`-Zeilen jedes Ereignisses.
class SseParser {
 public:
  explicit SseParser(std::function<void(const std::string&)> on_event) : on_event_(std::move(on_event)) {}
  void feed(std::string_view bytes);
  /// Meldet ein letztes Ereignis ohne abschließende Leerzeile.
  void finish();

 private:
  void line(std::string text);
  std::function<void(const std::string&)> on_event_;
  std::string pending_, data_;
  bool has_data_ = false;
};

/// `?a=b&c=d` aus Paaren, Werte URL-kodiert.
std::string query_string(const std::vector<std::pair<std::string, std::string>>& pairs);

}  // namespace james
