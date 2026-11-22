#include "voice_server.hpp"

#include <winsock2.h>
#include <windows.h>

#include <algorithm>
#include <thread>

#include "http.hpp"
#include "util.hpp"

namespace james {

namespace {

using json = nlohmann::json;
using namespace std::chrono_literals;

const unsigned char kScript[] = {
#include "voice_script.inc"
};
/// Kleines Modell: braucht etwa 2 GB Grafikspeicher, damit das Chatmodell daneben Platz hat.
const char* kModel = "Qwen/Qwen3-TTS-12Hz-0.6B-CustomVoice";
const wchar_t* kTorch = L"torch==2.15.0";
const wchar_t* kTorchIndex = L"https://download.pytorch.org/whl/cu132";
constexpr size_t kMaxText = 2000;

std::filesystem::path home() {
  auto local = env_path(L"LOCALAPPDATA");
  if (!local) throw Error("Kein App-Datenordner gefunden.");
  return *local / L"James" / L"voice-server";
}

std::filesystem::path python(const std::filesystem::path& dir) { return dir / L".venv" / L"Scripts" / L"python.exe"; }

std::optional<std::filesystem::path> find_uv() {
  if (auto found = find_on_path(L"uv.exe")) return found;
  std::error_code ec;
  if (auto profile = env_path(L"USERPROFILE")) {
    auto path = *profile / L".local" / L"bin" / L"uv.exe";
    if (std::filesystem::is_regular_file(path, ec)) return path;
  }
  if (auto local = env_path(L"LOCALAPPDATA")) {
    auto path = *local / L"Programs" / L"uv" / L"uv.exe";
    if (std::filesystem::is_regular_file(path, ec)) return path;
  }
  return std::nullopt;
}

void run_step(const std::filesystem::path& uv, const std::vector<std::wstring>& args, const std::filesystem::path& dir) {
  auto result = run_hidden(uv, args, dir, 2h);
  if (!result.started) throw Error("uv konnte nicht gestartet werden.");
  if (!result.finished) throw Error("Einrichtung fehlgeschlagen: Zeitüberschreitung.");
  if (result.exit_code != 0) {
    std::string last;
    size_t end = result.error_output.find_last_not_of(" \r\n\t");
    if (end != std::string::npos) {
      size_t start = result.error_output.rfind('\n', end);
      last = result.error_output.substr(start == std::string::npos ? 0 : start + 1, end - (start == std::string::npos ? 0 : start + 1) + 1);
    }
    throw Error("Einrichtung fehlgeschlagen: " + utf8_prefix(last, 300));
  }
}

/// Freier Port auf 127.0.0.1: das System vergibt ihn beim Binden an Port 0.
int free_port() {
  WSADATA data;
  if (WSAStartup(MAKEWORD(2, 2), &data) != 0) throw Error("Netzwerk nicht verfügbar.");
  SOCKET s = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
  sockaddr_in address{};
  address.sin_family = AF_INET;
  address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  int length = sizeof address;
  int port = 0;
  if (s != INVALID_SOCKET && bind(s, reinterpret_cast<sockaddr*>(&address), sizeof address) == 0 &&
      getsockname(s, reinterpret_cast<sockaddr*>(&address), &length) == 0)
    port = ntohs(address.sin_port);
  if (s != INVALID_SOCKET) closesocket(s);
  WSACleanup();
  if (!port) throw Error("Kein freier Port für den Stimm-Server.");
  return port;
}

}  // namespace

std::string qwen_speaker(const std::string& gender) { return gender == "female" ? "Serena" : "Ryan"; }

VoiceServer::~VoiceServer() { stop(); }

bool VoiceServer::installed() {
  try {
    auto dir = home();
    std::error_code ec;
    return std::filesystem::is_regular_file(python(dir), ec) && std::filesystem::is_regular_file(dir / L".installed", ec);
  } catch (...) {
    return false;
  }
}

void VoiceServer::install() {
  auto dir = home();
  std::filesystem::create_directories(dir);
  auto uv = find_uv();
  if (!uv) throw Error("Für die Einrichtung fehlt das Programm uv. Installiere es mit „winget install astral-sh.uv“ und versuche es erneut.");
  auto py = python(dir).wstring();
  run_step(*uv, {L"venv", L"--python", L"3.12", L"--allow-existing", L".venv"}, dir);
  run_step(*uv, {L"pip", L"install", L"--python", py, L"qwen-tts", L"soundfile"}, dir);
  // qwen-tts zieht PyTorch ohne Grafikkarten-Unterstützung; danach kommt die CUDA-Version.
  run_step(*uv, {L"pip", L"install", L"--python", py, L"--reinstall-package", L"torch", L"--reinstall-package", L"torchaudio",
                 kTorch, L"torchaudio", L"--index-url", kTorchIndex},
           dir);
  write_file_atomic(dir / L".installed", kModel);
}

bool VoiceServer::running_locked() {
  if (!process_) return false;
  if (WaitForSingleObject(static_cast<HANDLE>(process_), 0) == WAIT_TIMEOUT) return true;
  CloseHandle(static_cast<HANDLE>(process_));
  process_ = nullptr;
  return false;
}

void VoiceServer::ensure_locked() {
  if (running_locked()) return;
  if (!installed()) throw Error("Die Qwen-Stimme ist noch nicht eingerichtet.");
  auto dir = home();
  auto script = dir / L"server.py";
  write_file_atomic(script, std::string_view(reinterpret_cast<const char*>(kScript), sizeof kScript));

  port_ = free_port();
  token_ = uuid4() + uuid4();
  token_.erase(std::remove(token_.begin(), token_.end(), '-'), token_.end());

  std::wstring command = quote_arg(python(dir).wstring()) + L" -u " + quote_arg(script.wstring()) + L" --port " +
                         std::to_wstring(port_) + L" --token " + widen(token_) + L" --model " + widen(kModel) +
                         L" --parent " + std::to_wstring(GetCurrentProcessId());
  // Ein Job beendet den Server sicher, wenn James endet – auch nach einem Absturz.
  if (!job_) {
    job_ = CreateJobObjectW(nullptr, nullptr);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    SetInformationJobObject(static_cast<HANDLE>(job_), JobObjectExtendedLimitInformation, &limits, sizeof limits);
  }
  SetEnvironmentVariableW(L"PYTHONIOENCODING", L"utf-8");
  STARTUPINFOW si{sizeof si};
  PROCESS_INFORMATION pi{};
  if (!CreateProcessW(nullptr, command.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW | CREATE_SUSPENDED, nullptr,
                      dir.c_str(), &si, &pi))
    throw Error("Der Stimm-Server konnte nicht starten.");
  AssignProcessToJobObject(static_cast<HANDLE>(job_), pi.hProcess);
  ResumeThread(pi.hThread);
  CloseHandle(pi.hThread);
  process_ = pi.hProcess;
}

json VoiceServer::status() {
  json status = {{"installed", installed()}, {"running", false}, {"ready", false}, {"device", ""}, {"error", ""}};
  int port;
  std::string token;
  {
    std::lock_guard lock(mutex_);
    if (!running_locked()) return status;
    port = port_;
    token = token_;
  }
  status["running"] = true;
  try {
    auto response = http({.url = "http://127.0.0.1:" + std::to_string(port) + "/health",
                          .headers = {{"Authorization", "Bearer " + token}},
                          .timeout_ms = 3000});
    auto health = json::parse(response.body, nullptr, false);
    if (health.is_object()) {
      status["ready"] = health.value("ready", false);
      status["device"] = health.value("device", "");
      status["error"] = health.value("error", "");
    }
  } catch (...) {
  }
  return status;
}

void VoiceServer::start() {
  auto deadline = std::chrono::steady_clock::now() + 600s;
  for (;;) {
    {
      std::lock_guard lock(mutex_);
      ensure_locked();
    }
    auto current = status();
    if (current["ready"] == true) return;
    if (!current["error"].get<std::string>().empty())
      throw Error("Die Qwen-Stimme konnte nicht laden: " + current["error"].get<std::string>());
    if (std::chrono::steady_clock::now() >= deadline) throw Error("Die Qwen-Stimme lädt zu lange.");
    std::this_thread::sleep_for(700ms);
  }
}

std::string VoiceServer::speak(const std::string& text, const std::string& speaker) {
  auto clean = trim(text);
  if (clean.empty() || utf8_length(clean) > kMaxText) throw Error("Der Text ist leer oder zu lang.");
  start();
  int port;
  std::string token;
  {
    std::lock_guard lock(mutex_);
    port = port_;
    token = token_;
  }
  auto response = http({.method = "POST",
                        .url = "http://127.0.0.1:" + std::to_string(port) + "/speak",
                        .headers = {{"Authorization", "Bearer " + token}, {"Content-Type", "application/json"}},
                        .body = json{{"text", clean}, {"speaker", speaker}, {"language", "German"}}.dump(),
                        .timeout_ms = 120000,
                        .max_bytes = 64 * 1024 * 1024});
  if (!response.ok()) {
    auto body = json::parse(response.body, nullptr, false);
    throw Error("Qwen-Stimme: " + (body.is_object() ? body.value("error", "unbekannter Fehler") : std::string("unbekannter Fehler")));
  }
  return response.body;
}

void VoiceServer::stop() {
  std::lock_guard lock(mutex_);
  if (process_) {
    TerminateProcess(static_cast<HANDLE>(process_), 0);
    CloseHandle(static_cast<HANDLE>(process_));
    process_ = nullptr;
  }
}

}  // namespace james
