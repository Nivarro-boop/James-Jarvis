// HTTP über WinHTTP (in Windows eingebaut). Nur HTTPS ins Internet, HTTP nur zu 127.0.0.1.
#pragma once

#include <map>
#include <string>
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

/// `?a=b&c=d` aus Paaren, Werte URL-kodiert.
std::string query_string(const std::vector<std::pair<std::string, std::string>>& pairs);

}  // namespace james
