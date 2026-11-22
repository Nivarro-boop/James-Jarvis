// Verbundene Apps über das Model Context Protocol (MCP): lokale Programme (stdio) oder Dienste (HTTP).
// Ihre Werkzeuge erscheinen mit dem Präfix mcp_ und brauchen immer eine Bestätigung.
#pragma once

#include <chrono>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <vector>

#include "tools.hpp"

namespace james {

constexpr const char* kMcpProtocol = "2025-06-18";

/// Prüft die Liste der Verbindungen aus den Einstellungen. Wirft `Error`.
void validate_connectors(const json& list);
/// Schlüssel im Tresor für den Zugangsschlüssel einer Verbindung.
std::string connector_token_key(const std::string& id);
/// Kennung der Verbindung zu einem Tresor-Schlüssel; leer, wenn keiner.
std::string connector_token_owner(const std::string& key);
/// Name, unter dem das Modell ein Werkzeug einer Verbindung sieht.
std::string exposed_tool_name(const std::string& connector, const std::string& tool);
/// Werkzeugschema einer Verbindung, bereinigt und begrenzt.
json clean_tool_schema(const json& schema);
/// Text aus dem Ergebnis von tools/call. Wirft bei isError.
std::string mcp_call_text(const json& result);
/// Daten eines Server-Sent-Events-Stroms: die JSON-Nachricht mit passender `id`.
std::optional<json> mcp_event_reply(const std::string& stream, long long id);

/// Verbindung zu einem MCP-Server.
class McpClient {
 public:
  virtual ~McpClient() = default;
  /// Startet bzw. verbindet und führt den Handschlag aus.
  static std::shared_ptr<McpClient> connect(const json& connector, const std::optional<std::string>& token);
  json request(const std::string& method, const json& params, std::chrono::seconds timeout);
  std::vector<json> list_tools();
  std::string call(const std::string& name, const json& arguments);

 protected:
  virtual json send_request(long long id, const json& message, std::chrono::seconds timeout) = 0;
  virtual void send_notification(const json& message) = 0;

 private:
  std::mutex id_mutex_;
  long long next_ = 0;
};

class McpHub {
 public:
  /// Verbindet alle eingeschalteten Apps (neu) und liefert ihren Zustand.
  json refresh(const json& connectors, Secrets& secrets);
  /// Prüft eine Verbindung vor dem Speichern; liefert die Namen ihrer Werkzeuge.
  std::vector<std::string> check(const json& connector, const std::optional<std::string>& token);
  json status();
  std::shared_ptr<const Tool> get(const std::string& name);
  std::vector<std::shared_ptr<const Tool>> tools();

 private:
  std::mutex refresh_mutex_;
  std::mutex mutex_;
  std::map<std::string, std::pair<json, std::shared_ptr<McpClient>>> clients_;
  std::vector<std::shared_ptr<const Tool>> tools_;
  json status_ = json::array();
};

}  // namespace james
