// Regeln für Werkzeuge. Name, Argumente und Kennungen vom Modell geben nie selbst eine Erlaubnis.
#pragma once

#include <nlohmann/json.hpp>
#include <string>

namespace james {

using json = nlohmann::json;

constexpr size_t kMaxMessageBytes = 32000;
constexpr size_t kMaxArgumentBytes = 48000;
constexpr size_t kMaxToolCalls = 20;
constexpr size_t kMaxToolResultBytes = 24000;
constexpr size_t kMaxHistoryBytes = 120000;

json default_permissions();
void validate_permissions(const json& permissions);
bool tool_allowed(const json& permissions, const std::string& tool);
/// Prüft Argumente gegen das Schema: keine unbekannten Felder, keine Umwandlung, Aufzählungen.
void validate_arguments(const json& args, const json& schema);
void validate_message(const std::string& text);

}  // namespace james
