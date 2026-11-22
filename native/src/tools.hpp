// Werkzeuge: Name, Beschreibung, JSON-Schema, Risikostufe und Ausführung.
#pragma once

#include <functional>
#include <nlohmann/json.hpp>
#include <optional>
#include <string>
#include <vector>

#include "agent.hpp"

namespace james {

class Db;
class Secrets;

struct Panel {
  std::string kind, title;
  json data;
};

struct Outcome {
  /// Kurzer Text fürs Modell; geht zurück in den Verlauf.
  std::string summary;
  std::optional<Panel> panel;
};

struct ToolCtx {
  Db& db;
  Secrets& secrets;
  std::string city;
  json permissions;
  std::string provider_name;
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
  const Tool* get(const std::string& name) const;
  std::vector<ToolSpec> specs_for(const json& permissions) const;

 private:
  std::vector<Tool> tools_;
};

std::string weather_text(long long code);
std::string weather_icon(long long code);

}  // namespace james
