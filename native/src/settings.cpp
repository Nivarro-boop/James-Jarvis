#include "settings.hpp"

#include <algorithm>
#include <array>

#include "mcp.hpp"
#include "security.hpp"
#include "util.hpp"

namespace james {

json default_settings() {
  return {
      {"tool_permissions", default_permissions()},
      {"user_name", ""},
      {"city", ""},
      {"provider", "lmstudio"},
      {"lmstudio_port", 1235},
      {"models",
       {{"anthropic", "claude-sonnet-5-5"},
        {"openai", "gpt-6-luna"},
        {"ollama", "qwen3.5:4b"},
        {"lmstudio", "qwen/qwen3.5-4b"},
        {"gemini", "gemini-2.5-flash"}}},
      {"effort", "low"},
      {"mic_enabled", false},
      {"clap_activation", true},
      {"wake_word", false},
      {"stt_model", "small-q5"},
      {"transcription_model", "local"},
      {"speech_pause_ms", 1300},
      {"speech_rate", 1.0},
      {"tts_engine", "martin"},
      {"speak", true},
      {"save_history", true},
      {"self_learning", true},
      {"system_voice", ""},
      {"voice_gender", ""},
      {"elevenlabs_voice", ""},
      {"openai_voice", ""},
      {"hotkey", "Alt+J"},
      {"autostart", false},
      {"power_watts", 120},
      {"power_price", 0.3},
      {"setup_done", false},
      {"google_client_id", ""},
      {"chatgpt_client_id", ""},
      {"host_id", ""},
      {"connectors", json::array()},
  };
}

json with_defaults(const json& loaded) {
  json result = default_settings();
  if (!loaded.is_object()) return result;
  for (auto& [key, value] : loaded.items()) {
    if (key == "tool_permissions" && value.is_object()) {
      for (auto& [name, allowed] : value.items()) result[key][name] = allowed;
    } else {
      result[key] = value;
    }
  }
  return result;
}

namespace {

template <size_t N>
bool one_of(const json& value, const std::array<const char*, N>& choices) {
  if (!value.is_string()) return false;
  auto text = value.get<std::string>();
  return std::any_of(choices.begin(), choices.end(), [&](const char* c) { return text == c; });
}

void check_text(const json& settings, const char* key, const char* label, size_t limit) {
  const auto& value = settings[key];
  if (!value.is_string() || value.get_ref<const std::string&>().size() > limit ||
      has_control(value.get_ref<const std::string&>()))
    throw Error(std::string(label) + " ist ungültig oder zu lang.");
}

constexpr std::array<const char*, 7> kProviders{"mock", "ollama", "lmstudio", "openai", "anthropic", "gemini", "chatgpt"};
constexpr std::array<const char*, 6> kModelProviders{"ollama", "lmstudio", "openai", "anthropic", "gemini", "chatgpt"};
constexpr std::array<const char*, 9> kEngines{"qwen", "canora", "martin", "piper_hd", "auto", "elevenlabs", "openai", "piper", "system"};

}  // namespace

void validate_settings(const json& s) {
  if (!s.is_object()) throw Error("Einstellungen sind ungültig.");
  if (!one_of(s["provider"], kProviders)) throw Error("Unbekannter KI-Anbieter.");
  check_text(s, "user_name", "Name", 200);
  check_text(s, "city", "Stadt", 200);
  check_text(s, "hotkey", "Hotkey", 80);
  check_text(s, "system_voice", "Stimme", 500);
  if (!s["lmstudio_port"].is_number_integer() || s["lmstudio_port"].get<int>() <= 0 || s["lmstudio_port"].get<int>() > 65535)
    throw Error("Ungültiger Port für den lokalen Modellserver.");
  const auto& models = s["models"];
  if (!models.is_object() || models.size() > 6) throw Error("Ungültige Modellkonfiguration.");
  for (auto& [name, model] : models.items()) {
    if (!one_of(json(name), kModelProviders) || !model.is_string() || model.get_ref<const std::string&>().size() > 200 ||
        has_control(model.get_ref<const std::string&>()))
      throw Error("Ungültige Modellkonfiguration.");
  }
  if (!one_of(s["transcription_model"], std::array<const char*, 3>{"local", "gpt-transcribe", "whisper-1"}))
    throw Error("Unbekanntes Sprachmodell.");
  if (!s["speech_rate"].is_number() || s["speech_rate"].get<double>() < 0.75 || s["speech_rate"].get<double>() > 1.5)
    throw Error("Ungültiges Sprechtempo.");
  int pause = s["speech_pause_ms"].is_number_integer() ? s["speech_pause_ms"].get<int>() : 0;
  if (pause != 800 && pause != 1300 && pause != 2000) throw Error("Ungültige Länge der Sprechpause.");
  if (!one_of(s["tts_engine"], kEngines)) throw Error("Unbekannte Sprachausgabe.");
  if (!one_of(s["voice_gender"], std::array<const char*, 3>{"", "female", "male"})) throw Error("Unbekannte Stimmwahl.");
  for (auto key : {"mic_enabled", "clap_activation", "wake_word", "speak", "save_history", "self_learning", "autostart", "setup_done"})
    if (!s[key].is_boolean()) throw Error("Einstellungen sind ungültig.");
  // Verbrauchsanzeige: Leistung des PCs beim Rechnen (Watt) und Strompreis (Euro je kWh).
  if (!s["power_watts"].is_number_integer() || s["power_watts"].get<int>() < 5 || s["power_watts"].get<int>() > 3000)
    throw Error("Die Leistung des PCs muss zwischen 5 und 3000 Watt liegen.");
  if (!s["power_price"].is_number() || s["power_price"].get<double>() < 0 || s["power_price"].get<double>() > 5)
    throw Error("Der Strompreis muss zwischen 0 und 5 Euro je kWh liegen.");
  validate_permissions(s["tool_permissions"]);
  validate_connectors(s["connectors"]);
  if (s.dump().size() > 64000) throw Error("Einstellungen sind zu groß.");
}

json load_settings(const std::filesystem::path& path) {
  std::error_code ec;
  if (!std::filesystem::exists(path, ec)) return default_settings();
  std::string text;
  try {
    text = read_file(path);
  } catch (const std::exception&) {
    throw Error("Einstellungen aus " + narrow(path.wstring()) + " konnten nicht gelesen werden.");
  }
  json parsed = json::parse(text, nullptr, false);
  if (parsed.is_discarded() || !parsed.is_object())
    throw Error("Einstellungsdatei " + narrow(path.wstring()) + " ist ungültig und wurde nicht überschrieben.");
  return with_defaults(parsed);
}

void save_settings(const std::filesystem::path& path, const json& settings) {
  write_file_atomic(path, settings.dump(2));
}

std::string model_for(const json& settings, const std::string& provider) {
  auto it = settings["models"].find(provider);
  return it != settings["models"].end() && it->is_string() ? it->get<std::string>() : std::string();
}

}  // namespace james
