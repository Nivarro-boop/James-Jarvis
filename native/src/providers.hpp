// KI-Anbieter: OpenAI-kompatibel (OpenAI, LM Studio, Ollama), Anthropic und Gemini.
#pragma once

#include <memory>
#include <functional>
#include <optional>
#include <string>

#include "agent.hpp"

namespace james {

class OpenAiProvider : public Provider {
 public:
  /// `local_name` = "lmstudio" | "ollama" mit Port; sonst OpenAI mit Schlüssel.
  OpenAiProvider(std::string model, std::optional<std::string> key, std::string local_name = {}, int port = 0)
      : model_(std::move(model)), key_(std::move(key)), local_(std::move(local_name)), port_(port) {}
  std::string id() const override { return local_.empty() ? "openai" : local_; }
  void run(const Turn& turn, const Sink& sink) override;

 private:
  std::string model_;
  std::optional<std::string> key_;
  std::string local_;
  int port_;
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
