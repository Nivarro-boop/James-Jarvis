#include "oauth.hpp"

#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <bcrypt.h>
#include <shellapi.h>

#include <algorithm>
#include <cstring>

#include "html.hpp"
#include "util.hpp"

namespace james {

namespace {

constexpr size_t kMaxRequestLine = 8192;
constexpr size_t kMaxRequestHead = 64 * 1024;

void ensure_winsock() {
  static WSADATA data;
  static int started = WSAStartup(MAKEWORD(2, 2), &data);
  if (started != 0) throw Error("Das Netzwerk konnte nicht vorbereitet werden.");
}

void reply(SOCKET socket, const char* status, const std::string& body) {
  auto response = std::string("HTTP/1.1 ") + status +
                  "\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: " + std::to_string(body.size()) +
                  "\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n" + body;
  send(socket, response.data(), static_cast<int>(response.size()), 0);
  shutdown(socket, SD_SEND);
}

/// Liest den ganzen Kopf der Anfrage: Schließt Windows einen Socket mit ungelesenen Daten, setzt es die
/// Verbindung zurück und der Browser zeigt einen Fehler statt der Antwort.
std::optional<std::string> read_line(SOCKET socket) {
  DWORD timeout = 5000;
  setsockopt(socket, SOL_SOCKET, SO_RCVTIMEO, reinterpret_cast<const char*>(&timeout), sizeof timeout);
  std::string bytes;
  char buffer[2048];
  for (;;) {
    int n = recv(socket, buffer, sizeof buffer, 0);
    if (n <= 0) break;
    bytes.append(buffer, static_cast<size_t>(n));
    if (bytes.find("\r\n\r\n") != std::string::npos || bytes.size() > kMaxRequestHead) break;
  }
  auto end = bytes.find("\r\n");
  if (end == std::string::npos || end > kMaxRequestLine) return std::nullopt;
  return bytes.substr(0, end);
}

}  // namespace

std::string random_token() {
  std::string bytes(32, '\0');
  if (BCryptGenRandom(nullptr, reinterpret_cast<PUCHAR>(bytes.data()), 32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) != 0)
    throw Error("Zufallszahlen sind nicht verfügbar.");
  return base64url_encode(bytes);
}

std::string sha256(const std::string& data) {
  std::string digest(32, '\0');
  if (BCryptHash(BCRYPT_SHA256_ALG_HANDLE, nullptr, 0, reinterpret_cast<PUCHAR>(const_cast<char*>(data.data())),
                 static_cast<ULONG>(data.size()), reinterpret_cast<PUCHAR>(digest.data()), 32) != 0)
    throw Error("SHA-256 ist nicht verfügbar.");
  return digest;
}

std::string base64url_encode(const std::string& data) {
  auto text = base64_encode(data);
  std::ranges::replace(text, '+', '-');
  std::ranges::replace(text, '/', '_');
  while (!text.empty() && text.back() == '=') text.pop_back();
  return text;
}

std::optional<std::string> base64url_decode(const std::string& text) {
  if (text.find_first_of("+/= \r\n") != std::string::npos) return std::nullopt;
  auto standard = text;
  std::ranges::replace(standard, '-', '+');
  std::ranges::replace(standard, '_', '/');
  if (standard.size() % 4 == 1) return std::nullopt;
  while (standard.size() % 4) standard += '=';
  return base64_decode(standard);
}

bool rsa_sha256_verify(const std::string& n_raw, const std::string& e_raw, const std::string& message, const std::string& signature) {
  auto n = n_raw.substr(std::min(n_raw.find_first_not_of('\0'), n_raw.size()));
  auto e = e_raw.substr(std::min(e_raw.find_first_not_of('\0'), e_raw.size()));
  size_t bits = n.size() * 8;
  if (bits < 2048 || bits > 8192 || e.empty() || e.size() > 8 || signature.size() != n.size()) return false;
  std::string blob(sizeof(BCRYPT_RSAKEY_BLOB), '\0');
  BCRYPT_RSAKEY_BLOB header{BCRYPT_RSAPUBLIC_MAGIC, static_cast<ULONG>(bits), static_cast<ULONG>(e.size()),
                            static_cast<ULONG>(n.size()), 0, 0};
  std::memcpy(blob.data(), &header, sizeof header);
  blob += e;
  blob += n;
  BCRYPT_ALG_HANDLE algorithm = nullptr;
  if (BCryptOpenAlgorithmProvider(&algorithm, BCRYPT_RSA_ALGORITHM, nullptr, 0) != 0) return false;
  BCRYPT_KEY_HANDLE key = nullptr;
  bool valid = false;
  if (BCryptImportKeyPair(algorithm, nullptr, BCRYPT_RSAPUBLIC_BLOB, &key, reinterpret_cast<PUCHAR>(blob.data()),
                          static_cast<ULONG>(blob.size()), 0) == 0) {
    auto digest = sha256(message);
    BCRYPT_PKCS1_PADDING_INFO padding{BCRYPT_SHA256_ALGORITHM};
    valid = BCryptVerifySignature(key, &padding, reinterpret_cast<PUCHAR>(digest.data()), 32,
                                  reinterpret_cast<PUCHAR>(const_cast<char*>(signature.data())), static_cast<ULONG>(signature.size()),
                                  BCRYPT_PAD_PKCS1) == 0;
    BCryptDestroyKey(key);
  }
  BCryptCloseAlgorithmProvider(algorithm, 0);
  return valid;
}

std::string form_body(const std::vector<std::pair<std::string, std::string>>& pairs) {
  std::string body;
  for (auto& [key, value] : pairs) {
    if (!body.empty()) body += '&';
    body += url_encode(key) + "=" + url_encode(value);
  }
  return body;
}

std::optional<std::map<std::string, std::string>> parse_callback(const std::string& line, const std::string& path,
                                                                  const std::string& state) {
  std::vector<std::string> fields;
  for (size_t start = 0; start < line.size();) {
    auto end = line.find(' ', start);
    if (end == std::string::npos) end = line.size();
    if (end > start) fields.push_back(line.substr(start, end - start));
    start = end + 1;
  }
  if (fields.size() != 3 || fields[0] != "GET" || fields[2] != "HTTP/1.1") return std::nullopt;
  auto& target = fields[1];
  if (!target.starts_with('/') || target.starts_with("//")) return std::nullopt;
  auto question = target.find('?');
  if (target.substr(0, std::min(question, target.find('#'))) != path) return std::nullopt;
  std::map<std::string, std::string> params;
  if (question != std::string::npos) {
    auto query = target.substr(question + 1);
    query = query.substr(0, query.find('#'));
    for (size_t start = 0; start <= query.size();) {
      auto end = query.find('&', start);
      if (end == std::string::npos) end = query.size();
      auto pair = query.substr(start, end - start);
      if (!pair.empty()) {
        auto equals = pair.find('=');
        auto plus_decode = [](std::string s) {
          std::ranges::replace(s, '+', ' ');
          return percent_decode(s);
        };
        auto key = plus_decode(pair.substr(0, equals));
        auto value = equals == std::string::npos ? std::string() : plus_decode(pair.substr(equals + 1));
        if (!params.emplace(key, value).second) return std::nullopt;
      }
      start = end + 1;
    }
  }
  auto found = params.find("state");
  if (found == params.end() || found->second != state) return std::nullopt;
  if (params.contains("code") && params.contains("error")) return std::nullopt;
  return params;
}

CallbackServer::CallbackServer() {
  ensure_winsock();
  SOCKET listener = ::socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
  if (listener == INVALID_SOCKET) throw Error("Der Anmelde-Rückruf konnte nicht vorbereitet werden.");
  sockaddr_in address{};
  address.sin_family = AF_INET;
  address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  int length = sizeof address;
  if (bind(listener, reinterpret_cast<sockaddr*>(&address), sizeof address) != 0 || listen(listener, 4) != 0 ||
      getsockname(listener, reinterpret_cast<sockaddr*>(&address), &length) != 0) {
    closesocket(listener);
    throw Error("Der Anmelde-Rückruf konnte nicht vorbereitet werden.");
  }
  socket_ = listener;
  port_ = ntohs(address.sin_port);
}

CallbackServer::~CallbackServer() { closesocket(static_cast<SOCKET>(socket_)); }

std::map<std::string, std::string> CallbackServer::wait(const std::string& path, const std::string& state, std::chrono::seconds timeout) {
  auto deadline = std::chrono::steady_clock::now() + timeout;
  auto listener = static_cast<SOCKET>(socket_);
  for (;;) {
    auto left = std::chrono::duration_cast<std::chrono::milliseconds>(deadline - std::chrono::steady_clock::now()).count();
    if (left <= 0) throw Error("Zeit für die Anmeldung abgelaufen");
    WSAPOLLFD poll{listener, POLLRDNORM, 0};
    int ready = WSAPoll(&poll, 1, static_cast<INT>(std::min<long long>(left, 1000)));
    if (ready <= 0) continue;
    SOCKET client = accept(listener, nullptr, nullptr);
    if (client == INVALID_SOCKET) continue;
    auto line = read_line(client);
    auto params = line ? parse_callback(*line, path, state) : std::nullopt;
    if (params) {
      reply(client, "200 OK",
            params->contains("error")
                ? "Die Anmeldung wurde abgebrochen. Du kannst dieses Fenster schließen und zu James zurückkehren."
                : "Antwort empfangen. James prüft die Anmeldung. Du kannst dieses Fenster schließen und zu James zurückkehren.");
      closesocket(client);
      return *params;
    }
    if (line) reply(client, "400 Bad Request", "Ungültige Anfrage.");
    closesocket(client);
  }
}

void open_in_default_browser(const std::string& url) {
  if (!url.starts_with("https://")) throw Error("Nur https-Adressen werden geöffnet.");
  if (reinterpret_cast<INT_PTR>(ShellExecuteW(nullptr, L"open", widen(url).c_str(), nullptr, nullptr, SW_SHOWNORMAL)) <= 32)
    throw Error("Der Browser konnte nicht geöffnet werden.");
}

}  // namespace james
