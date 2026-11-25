// Werkzeuge: Name, Beschreibung, JSON-Schema, Risikostufe und Ausführung.
#pragma once

#include <functional>
#include <memory>
#include <set>
#include <nlohmann/json.hpp>
#include <optional>
#include <string>
#include <vector>

#include "agent.hpp"

namespace james {

class Db;
class Secrets;
class McpHub;

struct Panel {
  std::string kind, title;
  json data;
};

struct Outcome {
  /// Kurzer Text fürs Modell; geht zurück in den Verlauf.
  std::string summary;
  std::optional<Panel> panel;
  /// JPEG-Bild fürs Modell (Rohdaten), z. B. ein Bildschirmfoto. Anbieter ohne Bildverständnis lassen es weg.
  std::optional<std::string> image_jpeg;
};

struct ToolCtx {
  Db& db;
  Secrets& secrets;
  std::string city;
  json permissions;
  std::string provider_name;
  /// 0 = Hauptagent, ab 1 = Hilfsagent (darf keine weiteren starten).
  int depth = 0;
  /// Startet Hilfsagenten für Teilaufgaben; nur im Hauptagenten gesetzt.
  std::function<std::vector<SubResult>(const std::vector<SubTask>&)> delegate;
  /// Autopilot: "start" (mit Sekunden), "status" oder "stop". Liefert seinen Zustand; nur im Hauptagenten gesetzt.
  std::function<json(const std::string& action, std::optional<long long> seconds)> autopilot;
  /// Money Engine: {"action": "status" | "run" | …}; liefert den Zustand fürs Dashboard. Nur im Hauptagenten gesetzt.
  std::function<json(const json& args)> money_engine;
};

struct Tool {
  std::string name, description;
  json parameters = {{"type", "object"}, {"properties", json::object()}};
  /// true = braucht ein „Ja“ des Nutzers.
  bool confirm = false;
  std::function<std::string(const json&)> label;
  std::function<Outcome(const json&, ToolCtx&)> run;
};

class Registry {
 public:
  static Registry standard();
  /// Nimmt die Werkzeuge verbundener Apps dazu; sie ändern sich, wenn der Nutzer Verbindungen anpasst.
  Registry& with_connectors(std::shared_ptr<McpHub> hub);
  std::shared_ptr<const Tool> get(const std::string& name) const;
  std::vector<ToolSpec> specs_for(const json& permissions) const;
  /// Kopie nur mit diesen eingebauten Werkzeugen, ohne verbundene Apps (etwa für die Marktforschung).
  Registry only(const std::set<std::string>& names) const;

 private:
  std::vector<Tool> tools_;
  std::shared_ptr<McpHub> connectors_;
};

/// „Mo., 23.11. 08:30“ in Ortszeit.
std::string reminder_time_text(long long unix);
std::string weather_text(long long code);
std::string weather_icon(long long code);

}  // namespace james
