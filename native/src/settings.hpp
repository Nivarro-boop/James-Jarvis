// Einstellungen als JSON in %APPDATA%\local.jarvis.assistant\settings.json.
// Dasselbe Format wie die Tauri-Version; unbekannte Felder bleiben erhalten.
#pragma once

#include <filesystem>
#include <nlohmann/json.hpp>

namespace james {

using json = nlohmann::json;

json default_settings();
/// Ergänzt fehlende Felder mit Standardwerten.
json with_defaults(const json& loaded);
/// Wirft `Error` mit verständlicher Meldung.
void validate_settings(const json& settings);
json load_settings(const std::filesystem::path& path);
void save_settings(const std::filesystem::path& path, const json& settings);
std::string model_for(const json& settings, const std::string& provider);

}  // namespace james
