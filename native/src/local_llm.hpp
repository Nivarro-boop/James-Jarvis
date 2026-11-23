// Findet lokale Modellserver (LM Studio, Ollama) ohne Port-Eingabe und lädt Modelle herunter.
#pragma once

#include <filesystem>
#include <functional>
#include <nlohmann/json.hpp>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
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

/// Fortschritt eines Ollama-Downloads aus den Zeilen von `/api/pull`.
class PullProgress {
 public:
  /// Gesamtfortschritt 0 bis 1 nach dieser Zeile, oder nullopt, wenn er noch nicht feststeht.
  /// Wirft `Error` bei einer Fehlerzeile von Ollama.
  std::optional<double> line(std::string_view text);
  bool succeeded() const { return success_; }

 private:
  struct Layer {
    double completed = 0, total = 0;
  };
  std::vector<std::pair<std::string, Layer>> layers_;
  double shown_ = 0;
  bool success_ = false;
};

/// Kontext für Ollama-Modelle. Ollamas Standard (4096 Tokens) reicht nicht für Werkzeuge plus Webseiten.
inline constexpr int kOllamaContext = 16384;
/// Name der James-Variante eines Ollama-Modells mit großem Kontext: „qwen3.5:4b“ → „qwen3.5:4b-james“.
std::string ollama_context_name(const std::string& model);
bool is_context_variant(const std::string& model);
/// Legt die Variante einmal an (teilt die Modelldateien, kein Download) und liefert ihren Namen.
/// Klappt das nicht, bleibt es beim ursprünglichen Modell.
std::string ollama_context_model(const std::string& model, int port);

/// `progress` erhält bei Ollama den Fortschritt (0 bis 1); LM Studio meldet keinen.
void download_model(const std::string& provider, const std::string& model, const std::function<void(double)>& progress = {});

}  // namespace james
