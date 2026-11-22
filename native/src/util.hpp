// Kleine Helfer: Texte (UTF-8/UTF-16), Pfade, Zeit, Kennungen, Prozesse.
#pragma once

#include <chrono>
#include <filesystem>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

namespace james {

/// Fehler mit einer Meldung, die so in der Oberfläche erscheinen darf.
struct Error : std::runtime_error {
  using std::runtime_error::runtime_error;
};

std::wstring widen(std::string_view text);
std::string narrow(std::wstring_view text);

/// %APPDATA%\local.jarvis.assistant – derselbe Ordner wie die Tauri-Version.
std::filesystem::path config_dir();
std::optional<std::filesystem::path> env_path(const wchar_t* name);
std::string read_file(const std::filesystem::path& path);
/// Schreibt über eine temporäre Datei, damit nie eine halbe Datei zurückbleibt.
void write_file_atomic(const std::filesystem::path& path, std::string_view data);

std::string local_time(const char* format);
std::string uuid4();
std::string base64_encode(std::string_view data);
/// nullopt = keine gültigen Base64-Daten.
std::optional<std::string> base64_decode(std::string_view text);
std::string url_encode(std::string_view text);
std::string to_lower_ascii(std::string_view text);
std::string trim(std::string_view text);
/// Fasst Leerraum zu einzelnen Leerzeichen zusammen.
std::string collapse_spaces(std::string_view text);
size_t utf8_length(std::string_view text);
/// Kürzt auf höchstens `max_chars` Zeichen, ohne ein Zeichen zu zerschneiden.
std::string utf8_prefix(std::string_view text, size_t max_chars);
bool has_control(std::string_view text);
bool starts_with(std::string_view text, std::string_view prefix);

/// Ergebnis eines versteckt gestarteten Programms.
struct ProcessResult {
  bool started = false;
  bool finished = false;
  unsigned long exit_code = 0;
  std::string error_output;
};

/// Startet ein Programm ohne Konsolenfenster und wartet höchstens `timeout`.
ProcessResult run_hidden(const std::filesystem::path& program, const std::vector<std::wstring>& args,
                         const std::filesystem::path& dir, std::chrono::milliseconds timeout);
std::wstring quote_arg(const std::wstring& arg);
std::optional<std::filesystem::path> find_on_path(const wchar_t* name);

}  // namespace james
