// Lokaler Stimm-Server mit Qwen3-TTS auf der Grafikkarte (optional).
// Python-Umgebung in %LOCALAPPDATA%\James\voice-server\.venv; James startet das Skript auf
// 127.0.0.1 mit zufälligem Port und Token. Der Server endet mit James.
#pragma once

#include <mutex>
#include <nlohmann/json.hpp>
#include <string>

namespace james {

class VoiceServer {
 public:
  ~VoiceServer();
  static bool installed();
  /// Richtet Python 3.12, qwen-tts und PyTorch mit CUDA ein (mehrere GB).
  static void install();
  nlohmann::json status();
  /// Startet den Server und wartet, bis das Modell geladen ist.
  void start();
  /// WAV-Audio.
  std::string speak(const std::string& text, const std::string& speaker);
  void stop();

 private:
  bool running_locked();
  void ensure_locked();
  std::mutex mutex_;
  void* process_ = nullptr;
  void* job_ = nullptr;
  int port_ = 0;
  std::string token_;
};

std::string qwen_speaker(const std::string& gender);

}  // namespace james
