// Findet lokale Modellserver (LM Studio, Ollama) ohne Port-Eingabe und lädt Modelle herunter.
#pragma once

#include <filesystem>
#include <nlohmann/json.hpp>
#include <optional>
#include <string>
#include <vector>

namespace james {

constexpr int kOllamaPort = 11434;

struct LocalModels {
  int port = 0;
  std::vector<std::string> models;
  /// false = Modelle stammen von der Festplatte; der Server startet beim ersten Chat.
  bool running = true;
};

/// Installierte Chatmodelle von LM Studio, gelesen aus `home` (~/.lmstudio) ohne laufenden Server.
std::vector<std::string> installed_lmstudio(const std::filesystem::path& home);
/// Installierte Chatmodelle von Ollama, gelesen aus dem Modellordner (~/.ollama/models) ohne laufenden Server.
std::vector<std::string> installed_ollama(const std::filesystem::path& models_dir);

/// Liest das Feld `port` einer LM-Studio-Servereinstellung.
std::optional<int> parse_port(const std::string& text);
/// Reihenfolge: Einstellung von LM Studio, zuletzt funktionierender Port, Standardports.
std::vector<int> candidate_ports(std::optional<int> configured, int saved);
/// Chatmodelle ohne Embedding-Modelle und ungültige Kennungen, sortiert.
std::optional<std::vector<std::string>> chat_models(const nlohmann::json& body);
bool valid_model_id(const std::string& model);

/// Wirft `Error` mit verständlicher Meldung.
LocalModels discover(const std::string& provider, int saved_port);
/// Startet LM Studio oder Ollama, falls `port` nicht antwortet. true = Server antwortet jetzt.
bool wake_local(const std::string& provider, int port);
void download_model(const std::string& provider, const std::string& model);

}  // namespace james
