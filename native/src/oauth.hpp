// Anmeldung im Browser (OAuth mit PKCE) für ChatGPT und Google: lokaler Rückruf-Server und Kryptografie
// aus Windows (BCrypt). Das Passwort gibt der Nutzer nur auf der Seite des Anbieters ein.
#pragma once

#include <chrono>
#include <map>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace james {

/// 32 zufällige Bytes als Base64url ohne Auffüllung.
std::string random_token();
std::string sha256(const std::string& data);
std::string base64url_encode(const std::string& data);
std::optional<std::string> base64url_decode(const std::string& text);
/// Prüft eine RSA-Signatur (PKCS#1 v1.5, SHA-256) mit Modulus `n` und Exponent `e` (Rohbytes, 2048–8192 Bit).
bool rsa_sha256_verify(const std::string& n, const std::string& e, const std::string& message, const std::string& signature);
/// `a=b&c=d` für application/x-www-form-urlencoded.
std::string form_body(const std::vector<std::pair<std::string, std::string>>& pairs);

/// Prüft die erste Zeile einer Rückruf-Anfrage: GET, Pfad, passender `state`, keine doppelten Felder.
std::optional<std::map<std::string, std::string>> parse_callback(const std::string& line, const std::string& path, const std::string& state);

/// Wartet auf 127.0.0.1 an einem freien Port auf den Rückruf des Browsers.
class CallbackServer {
 public:
  CallbackServer();
  ~CallbackServer();
  CallbackServer(const CallbackServer&) = delete;
  CallbackServer& operator=(const CallbackServer&) = delete;
  int port() const { return port_; }
  /// Antwortet dem Browser und liefert die Felder. Wirft nach `timeout` ohne gültigen Rückruf.
  std::map<std::string, std::string> wait(const std::string& path, const std::string& state,
                                          std::chrono::seconds timeout = std::chrono::seconds(180));

 private:
  unsigned long long socket_;
  int port_ = 0;
};

/// Öffnet eine https-Adresse im Standardbrowser.
void open_in_default_browser(const std::string& url);

}  // namespace james
