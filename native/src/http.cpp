#include "http.hpp"

#include <windows.h>
#include <winhttp.h>

#include <memory>
#include <mutex>
#include <utility>
#include <vector>

namespace james {

namespace {

struct Handle {
  HINTERNET value = nullptr;
  explicit Handle(HINTERNET h = nullptr) : value(h) {}
  ~Handle() {
    if (value) WinHttpCloseHandle(value);
  }
  Handle(const Handle&) = delete;
  Handle& operator=(const Handle&) = delete;
  explicit operator bool() const { return value != nullptr; }
};

HINTERNET session() {
  static std::once_flag once;
  static HINTERNET handle = nullptr;
  std::call_once(once, [] {
    handle = WinHttpOpen(L"James/0.1 (lokaler Assistent)", WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_NO_PROXY_NAME,
                         WINHTTP_NO_PROXY_BYPASS, 0);
    if (handle) {
      DWORD protocols = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
      WinHttpSetOption(handle, WINHTTP_OPTION_SECURE_PROTOCOLS, &protocols, sizeof protocols);
      DWORD decompression = WINHTTP_DECOMPRESSION_FLAG_ALL;
      WinHttpSetOption(handle, WINHTTP_OPTION_DECOMPRESSION, &decompression, sizeof decompression);
    }
  });
  if (!handle) throw NetError("Das Netzwerk konnte nicht vorbereitet werden.", false, false);
  return handle;
}

[[noreturn]] void fail(DWORD code) {
  switch (code) {
    case ERROR_WINHTTP_TIMEOUT:
      throw NetError("Zeitüberschreitung beim Warten auf den Server.", true, false);
    case ERROR_WINHTTP_CANNOT_CONNECT:
    case ERROR_WINHTTP_CONNECTION_ERROR:
      throw NetError("Der Server ist nicht erreichbar.", true, true);
    case ERROR_WINHTTP_NAME_NOT_RESOLVED:
      throw NetError("Der Server wurde nicht gefunden. Bitte die Internetverbindung prüfen.", false, true);
    case ERROR_WINHTTP_SECURE_FAILURE:
      throw NetError("Die sichere Verbindung zum Server ist fehlgeschlagen.", false, false);
    default:
      throw NetError("Netzwerkfehler " + std::to_string(code) + ".", false, false);
  }
}

}  // namespace

std::string query_string(const std::vector<std::pair<std::string, std::string>>& pairs) {
  std::string out;
  for (auto& [key, value] : pairs) {
    out += out.empty() ? '?' : '&';
    out += url_encode(key) + "=" + url_encode(value);
  }
  return out;
}

HttpResponse http(const HttpRequest& request) {
  std::wstring url = widen(request.url);
  URL_COMPONENTS parts{};
  parts.dwStructSize = sizeof parts;
  wchar_t host[256], path[4096];
  parts.lpszHostName = host;
  parts.dwHostNameLength = 256;
  parts.lpszUrlPath = path;
  parts.dwUrlPathLength = 4096;
  parts.dwExtraInfoLength = static_cast<DWORD>(-1);
  if (!WinHttpCrackUrl(url.c_str(), 0, 0, &parts)) throw Error("Ungültige Adresse.");
  std::wstring host_name(parts.lpszHostName, parts.dwHostNameLength);
  bool secure = parts.nScheme == INTERNET_SCHEME_HTTPS;
  bool loopback = host_name == L"127.0.0.1" || host_name == L"localhost" || host_name == L"[::1]";
  if (!secure && !loopback) throw Error("Nur HTTPS-Verbindungen sind erlaubt.");
  if (parts.lpszUserName || parts.lpszPassword) throw Error("Adressen mit Zugangsdaten sind nicht erlaubt.");
  std::wstring object(parts.lpszUrlPath, parts.dwUrlPathLength);
  if (parts.lpszExtraInfo) object.append(parts.lpszExtraInfo, parts.dwExtraInfoLength);
  if (object.empty()) object = L"/";

  Handle connection(WinHttpConnect(session(), host_name.c_str(), parts.nPort, 0));
  if (!connection) fail(GetLastError());
  Handle handle(WinHttpOpenRequest(connection.value, widen(request.method).c_str(), object.c_str(), nullptr,
                                   WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES,
                                   secure ? WINHTTP_FLAG_SECURE : 0));
  if (!handle) fail(GetLastError());
  int connect_ms = request.timeout_ms < 15000 ? request.timeout_ms : 15000;
  WinHttpSetTimeouts(handle.value, connect_ms, connect_ms, request.timeout_ms, request.timeout_ms);
  // Weiterleitungen nie automatisch folgen: ein Ziel könnte ins eigene Netz zeigen.
  DWORD redirect = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
  WinHttpSetOption(handle.value, WINHTTP_OPTION_REDIRECT_POLICY, &redirect, sizeof redirect);
  if (loopback) {
    // Lokale Modellserver nie über einen Proxy ansprechen.
    WINHTTP_PROXY_INFO direct{WINHTTP_ACCESS_TYPE_NO_PROXY, nullptr, nullptr};
    WinHttpSetOption(handle.value, WINHTTP_OPTION_PROXY, &direct, sizeof direct);
  }

  std::wstring headers;
  for (auto& [key, value] : request.headers) {
    if (has_control(key) || has_control(value)) throw Error("Ungültiger Header.");
    headers += widen(key) + L": " + widen(value) + L"\r\n";
  }
  BOOL sent = WinHttpSendRequest(handle.value, headers.empty() ? WINHTTP_NO_ADDITIONAL_HEADERS : headers.c_str(),
                                 headers.empty() ? 0 : static_cast<DWORD>(-1L),
                                 request.body.empty() ? WINHTTP_NO_REQUEST_DATA : const_cast<char*>(request.body.data()),
                                 static_cast<DWORD>(request.body.size()), static_cast<DWORD>(request.body.size()), 0);
  if (!sent || !WinHttpReceiveResponse(handle.value, nullptr)) fail(GetLastError());

  HttpResponse response;
  DWORD status = 0, size = sizeof status;
  WinHttpQueryHeaders(handle.value, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_HEADER_NAME_BY_INDEX,
                      &status, &size, WINHTTP_NO_HEADER_INDEX);
  response.status = static_cast<int>(status);
  auto header = [&](DWORD query) {
    DWORD bytes = 0;
    WinHttpQueryHeaders(handle.value, query, WINHTTP_HEADER_NAME_BY_INDEX, WINHTTP_NO_OUTPUT_BUFFER, &bytes, WINHTTP_NO_HEADER_INDEX);
    if (GetLastError() != ERROR_INSUFFICIENT_BUFFER || bytes == 0 || bytes > 16384) return std::string();
    std::wstring value(bytes / sizeof(wchar_t), L'\0');
    if (!WinHttpQueryHeaders(handle.value, query, WINHTTP_HEADER_NAME_BY_INDEX, value.data(), &bytes, WINHTTP_NO_HEADER_INDEX))
      return std::string();
    value.resize(bytes / sizeof(wchar_t));
    return narrow(value);
  };
  for (auto& raw : [&] {
         std::vector<std::string> lines;
         auto all = header(WINHTTP_QUERY_RAW_HEADERS_CRLF);
         for (size_t start = 0; start < all.size();) {
           auto end = all.find("\r\n", start);
           if (end == std::string::npos) end = all.size();
           lines.push_back(all.substr(start, end - start));
           start = end + 2;
         }
         return lines;
       }()) {
    auto colon = raw.find(':');
    if (colon == std::string::npos || colon == 0) continue;
    response.headers[to_lower_ascii(trim(raw.substr(0, colon)))] = trim(raw.substr(colon + 1));
  }
  response.location = header(WINHTTP_QUERY_LOCATION);
  response.content_type = to_lower_ascii(header(WINHTTP_QUERY_CONTENT_TYPE));
  bool streaming = request.on_data && response.ok();
  size_t total = 0;
  std::string chunk;
  for (;;) {
    DWORD available = 0;
    if (!WinHttpQueryDataAvailable(handle.value, &available)) fail(GetLastError());
    if (available == 0) break;
    if (total + available > request.max_bytes) throw Error("Die Antwort des Servers ist zu groß.");
    auto& target = streaming ? chunk : response.body;
    size_t offset = streaming ? 0 : target.size();
    target.resize(offset + available);
    DWORD read = 0;
    if (!WinHttpReadData(handle.value, target.data() + offset, available, &read)) fail(GetLastError());
    target.resize(offset + read);
    total += read;
    if (streaming && read > 0) request.on_data(chunk);
  }
  return response;
}

void SseParser::feed(std::string_view bytes) {
  pending_.append(bytes);
  size_t start = 0;
  for (auto end = pending_.find('\n', start); end != std::string::npos; end = pending_.find('\n', start)) {
    line(pending_.substr(start, end - start));
    start = end + 1;
  }
  pending_.erase(0, start);
}

void SseParser::finish() {
  if (!pending_.empty()) line(std::exchange(pending_, std::string()));
  line(std::string());
}

void SseParser::line(std::string text) {
  if (!text.empty() && text.back() == '\r') text.pop_back();
  if (text.empty()) {
    if (has_data_) {
      auto event = std::exchange(data_, std::string());
      has_data_ = false;
      on_event_(event);
    }
    return;
  }
  if (!text.starts_with("data:")) return;
  auto value = text.substr(5);
  if (value.starts_with(' ')) value.erase(0, 1);
  if (has_data_) data_ += '\n';
  data_ += value;
  has_data_ = true;
}

}  // namespace james
