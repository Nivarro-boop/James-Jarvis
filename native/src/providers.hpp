// KI-Anbieter: OpenAI-kompatibel (OpenAI, LM Studio, Ollama), Anthropic und Gemini.
#pragma once

#include <memory>
#include <functional>
#include <optional>
#include <string>

#include "agent.hpp"
#include "gpu.hpp"

namespace james {

/// Verbrauch einer Anfrage an ein lokales Modell.
struct LocalUsage {
  long long prompt_tokens = 0, completion_tokens = 0, ms = 0;
  /// true = der Server nannte keine Tokenzahlen; sie sind aus der Textlänge geschätzt.
  bool estimated = false;
  /// Gemessene Energie der Grafikkarte während der Anfrage in Millijoule; nullopt ohne Messung.
  std::optional<long long> gpu_mj;
};
using UsageSink = std::function<void(const LocalUsage&)>;
/// Liefert einen fortlaufenden Energiezähler in Millijoule (Standard: NVIDIA-Grafikkarte).
using EnergyMeter = std::function<std::optional<unsigned long long>()>;

/// Tokens aus der Textlänge, wenn der Server keine Zahlen liefert (deutsch etwa 3,5 Zeichen je Token).
long long estimate_tokens(size_t bytes);

class OpenAiProvider : public Provider {
 public:
  /// `local_name` = "lmstudio" | "ollama" mit Port; sonst OpenAI mit Schlüssel.
  /// `on_usage` erfährt bei lokalen Modellen nach jeder Anfrage Tokens und Rechenzeit.
  OpenAiProvider(std::string model, std::optional<std::string> key, std::string local_name = {}, int port = 0, UsageSink on_usage = {})
      : model_(std::move(model)), key_(std::move(key)), local_(std::move(local_name)), port_(port), on_usage_(std::move(on_usage)) {}
  std::string id() const override { return local_.empty() ? "openai" : local_; }
  void run(const Turn& turn, const Sink& sink) override;
  /// Anderer Energiezähler (Tests); ein leerer Zähler schaltet die Messung ab.
  void measure_energy_with(EnergyMeter meter) { energy_ = std::move(meter); }

 private:
  std::string model_;
  std::optional<std::string> key_;
  std::string local_;
  int port_;
  UsageSink on_usage_;
  EnergyMeter energy_ = gpu_energy_mj;
};

class AnthropicProvider : public Provider {
 public:
  AnthropicProvider(std::string model, std::string key) : model_(std::move(model)), key_(std::move(key)) {}
  std::string id() const override { return "anthropic"; }
  void run(const Turn& turn, const Sink& sink) override;

 private:
  std::string model_, key_;
};

class GeminiProvider : public Provider {
 public:
  GeminiProvider(std::string model, std::string key) : model_(std::move(model)), key_(std::move(key)) {}
  std::string id() const override { return "gemini"; }
  void run(const Turn& turn, const Sink& sink) override;

 private:
  std::string model_, key_;
};

/// Anfrage an die Anthropic-API mit Marken für das Prompt-Caching.
json anthropic_request(const std::string& model, const Turn& turn);
/// Chat-Completions-Nachrichten; `images` hängt Bilder aus Werkzeugergebnissen als Nutzernachricht an.
json openai_messages(const Turn& turn, bool images);
json gemini_contents(const std::vector<Msg>& history);

/// Entfernt den `<think>`-Teil, den manche lokalen Modelle vor die Antwort setzen.
std::string strip_thinking(const std::string& text);

/// Entfernt `<think>…</think>` aus einem Textstrom lokaler Modelle, während er eintrifft.
class ThinkFilter {
 public:
  explicit ThinkFilter(std::function<void(const std::string&)> emit) : emit_(std::move(emit)) {}
  void feed(const std::string& text);
  void finish();

 private:
  std::function<void(const std::string&)> emit_;
  std::string held_;
  bool inside_ = false;
  bool started_ = false;
};

}  // namespace james
