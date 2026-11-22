// Google-Konto: Anmeldung im Browser und Werkzeuge für Gmail, Kalender, Drive, Tasks und Kontakte.
#pragma once

#include <optional>
#include <string>
#include <vector>

#include "tools.hpp"

namespace james {

/// OAuth-Client der Desktop-App, beim Bauen aus google-client.local.json eingebettet. Leer = nicht eingerichtet.
std::pair<std::string, std::string> google_client();
void google_connect(Secrets& secrets, const std::string& client_id, const std::string& client_secret);
/// Zugriffstoken; wird zwischengespeichert und bei Bedarf erneuert.
std::string google_token(Secrets& secrets);
void google_disconnect(Secrets& secrets);

/// Sekunden seit 1970 aus RFC 3339 mit Zeitzone (z. B. 2026-11-20T09:00:00+01:00). nullopt = ungültig.
std::optional<long long> parse_rfc3339(const std::string& text);
/// Betreffzeile als kodierte Wörter (RFC 2047), gefaltet für lange Zeilen.
std::string encode_mail_subject(const std::string& subject);
bool valid_mail_address(const std::string& address);
/// Drive-Suchausdruck mit maskierten Anführungszeichen.
std::string drive_query(const std::string& term);
bool valid_drive_id(const std::string& id);

void add_google_tools(std::vector<Tool>& tools);

}  // namespace james
