#include "util.hpp"

#include <windows.h>
#include <bcrypt.h>
#include <wincrypt.h>

#include <ctime>
#include <fstream>
#include <memory>
#include <sstream>

namespace james {

std::wstring widen(std::string_view text) {
  if (text.empty()) return {};
  int size = MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), nullptr, 0);
  std::wstring out(size, L'\0');
  MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), out.data(), size);
  return out;
}

std::string narrow(std::wstring_view text) {
  if (text.empty()) return {};
  int size = WideCharToMultiByte(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), nullptr, 0, nullptr, nullptr);
  std::string out(size, '\0');
  WideCharToMultiByte(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), out.data(), size, nullptr, nullptr);
  return out;
}

std::optional<std::filesystem::path> env_path(const wchar_t* name) {
  wchar_t buffer[32768];
  DWORD length = GetEnvironmentVariableW(name, buffer, 32768);
  if (length == 0 || length >= 32768) return std::nullopt;
  return std::filesystem::path(std::wstring(buffer, length));
}

std::filesystem::path config_dir() {
  auto appdata = env_path(L"APPDATA");
  if (!appdata) throw Error("Kein App-Datenordner gefunden.");
  return *appdata / L"local.jarvis.assistant";
}

std::string read_file(const std::filesystem::path& path) {
  std::ifstream in(path, std::ios::binary);
  if (!in) throw std::system_error(errno, std::generic_category(), "Datei nicht lesbar");
  std::ostringstream buffer;
  buffer << in.rdbuf();
  return buffer.str();
}

void write_file_atomic(const std::filesystem::path& path, std::string_view data) {
  std::filesystem::create_directories(path.parent_path());
  auto tmp = path;
  tmp += L".tmp";
  {
    std::ofstream out(tmp, std::ios::binary | std::ios::trunc);
    if (!out) throw Error("Datei konnte nicht geschrieben werden: " + narrow(path.wstring()));
    out.write(data.data(), static_cast<std::streamsize>(data.size()));
    if (!out) throw Error("Datei konnte nicht geschrieben werden: " + narrow(path.wstring()));
  }
  if (!MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH))
    throw Error("Datei konnte nicht ersetzt werden: " + narrow(path.wstring()));
}

std::string local_time(const char* format) {
  std::time_t now = std::time(nullptr);
  std::tm tm{};
  localtime_s(&tm, &now);
  char buffer[128];
  size_t n = std::strftime(buffer, sizeof buffer, format, &tm);
  return std::string(buffer, n);
}

std::string uuid4() {
  unsigned char bytes[16];
  BCryptGenRandom(nullptr, bytes, sizeof bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG);
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  static const char* hex = "0123456789abcdef";
  std::string out;
  for (int i = 0; i < 16; ++i) {
    if (i == 4 || i == 6 || i == 8 || i == 10) out += '-';
    out += hex[bytes[i] >> 4];
    out += hex[bytes[i] & 15];
  }
  return out;
}

std::string base64_encode(std::string_view data) {
  if (data.empty()) return {};
  DWORD size = 0;
  auto* bytes = reinterpret_cast<const BYTE*>(data.data());
  CryptBinaryToStringA(bytes, static_cast<DWORD>(data.size()), CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF, nullptr, &size);
  std::string out(size, '\0');
  CryptBinaryToStringA(bytes, static_cast<DWORD>(data.size()), CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF, out.data(), &size);
  out.resize(size);
  return out;
}

std::optional<std::string> base64_decode(std::string_view text) {
  if (text.empty()) return std::string();
  if (text.size() > 0x7fffffff) return std::nullopt;
  DWORD size = 0;
  if (!CryptStringToBinaryA(text.data(), static_cast<DWORD>(text.size()), CRYPT_STRING_BASE64, nullptr, &size, nullptr, nullptr))
    return std::nullopt;
  std::string out(size, '\0');
  if (!CryptStringToBinaryA(text.data(), static_cast<DWORD>(text.size()), CRYPT_STRING_BASE64, reinterpret_cast<BYTE*>(out.data()), &size,
                            nullptr, nullptr))
    return std::nullopt;
  out.resize(size);
  return out;
}

std::string url_encode(std::string_view text) {
  static const char* hex = "0123456789ABCDEF";
  std::string out;
  for (unsigned char c : text) {
    if (isalnum(c) || c == '-' || c == '_' || c == '.' || c == '~') {
      out += static_cast<char>(c);
    } else {
      out += '%';
      out += hex[c >> 4];
      out += hex[c & 15];
    }
  }
  return out;
}

std::string to_lower_ascii(std::string_view text) {
  std::string out(text);
  for (auto& c : out)
    if (c >= 'A' && c <= 'Z') c = static_cast<char>(c - 'A' + 'a');
  return out;
}

static bool is_space(unsigned char c) { return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\f' || c == '\v'; }

std::string trim(std::string_view text) {
  size_t start = 0, end = text.size();
  while (start < end && is_space(static_cast<unsigned char>(text[start]))) ++start;
  while (end > start && is_space(static_cast<unsigned char>(text[end - 1]))) --end;
  return std::string(text.substr(start, end - start));
}

std::string collapse_spaces(std::string_view text) {
  std::string out;
  bool pending = false;
  for (unsigned char c : text) {
    if (is_space(c)) {
      pending = !out.empty();
    } else {
      if (pending) out += ' ';
      pending = false;
      out += static_cast<char>(c);
    }
  }
  return out;
}

size_t utf8_length(std::string_view text) {
  size_t n = 0;
  for (unsigned char c : text)
    if ((c & 0xC0) != 0x80) ++n;
  return n;
}

std::string utf8_prefix(std::string_view text, size_t max_chars) {
  size_t chars = 0;
  for (size_t i = 0; i < text.size(); ++i) {
    if ((static_cast<unsigned char>(text[i]) & 0xC0) != 0x80) {
      if (chars == max_chars) return std::string(text.substr(0, i));
      ++chars;
    }
  }
  return std::string(text);
}

bool has_control(std::string_view text) {
  for (size_t i = 0; i < text.size(); ++i) {
    unsigned char c = static_cast<unsigned char>(text[i]);
    if (c < 0x20 || c == 0x7f) return true;
    // C1-Steuerzeichen U+0080..U+009F sind in UTF-8 0xC2 0x80..0x9F.
    if (c == 0xC2 && i + 1 < text.size()) {
      unsigned char d = static_cast<unsigned char>(text[i + 1]);
      if (d >= 0x80 && d <= 0x9F) return true;
    }
  }
  return false;
}

bool starts_with(std::string_view text, std::string_view prefix) { return text.substr(0, prefix.size()) == prefix; }

std::wstring quote_arg(const std::wstring& arg) {
  if (!arg.empty() && arg.find_first_of(L" \t\"") == std::wstring::npos) return arg;
  std::wstring out = L"\"";
  size_t backslashes = 0;
  for (wchar_t c : arg) {
    if (c == L'\\') {
      ++backslashes;
    } else if (c == L'"') {
      out.append(backslashes * 2 + 1, L'\\');
      out += c;
      backslashes = 0;
    } else {
      out.append(backslashes, L'\\');
      out += c;
      backslashes = 0;
    }
  }
  out.append(backslashes * 2, L'\\');
  return out + L"\"";
}

ProcessResult run_hidden(const std::filesystem::path& program, const std::vector<std::wstring>& args,
                         const std::filesystem::path& dir, std::chrono::milliseconds timeout) {
  ProcessResult result;
  std::wstring command = quote_arg(program.wstring());
  for (auto& arg : args) command += L" " + quote_arg(arg);

  SECURITY_ATTRIBUTES sa{sizeof sa, nullptr, TRUE};
  HANDLE read = nullptr, write = nullptr;
  if (!CreatePipe(&read, &write, &sa, 0)) return result;
  SetHandleInformation(read, HANDLE_FLAG_INHERIT, 0);
  HANDLE null_in = CreateFileW(L"NUL", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, OPEN_EXISTING, 0, nullptr);

  STARTUPINFOW si{};
  si.cb = sizeof si;
  si.dwFlags = STARTF_USESTDHANDLES;
  si.hStdInput = null_in;
  si.hStdOutput = null_in;
  si.hStdError = write;
  PROCESS_INFORMATION pi{};
  BOOL ok = CreateProcessW(program.c_str(), command.data(), nullptr, nullptr, TRUE, CREATE_NO_WINDOW, nullptr,
                           dir.empty() ? nullptr : dir.c_str(), &si, &pi);
  CloseHandle(write);
  if (null_in != INVALID_HANDLE_VALUE) CloseHandle(null_in);
  if (!ok) {
    CloseHandle(read);
    return result;
  }
  result.started = true;
  // Fehlerausgabe in einem Hintergrund-Thread lesen, damit die Pipe nie vollläuft.
  std::string collected;
  HANDLE reader = CreateThread(
      nullptr, 0,
      [](LPVOID param) -> DWORD {
        std::unique_ptr<std::pair<HANDLE, std::string*>> pair(static_cast<std::pair<HANDLE, std::string*>*>(param));
        char buffer[4096];
        DWORD n = 0;
        while (ReadFile(pair->first, buffer, sizeof buffer, &n, nullptr) && n > 0) {
          if (pair->second->size() < 64 * 1024) pair->second->append(buffer, n);
        }
        return 0;
      },
      new std::pair<HANDLE, std::string*>(read, &collected), 0, nullptr);
  DWORD wait = WaitForSingleObject(pi.hProcess, static_cast<DWORD>(timeout.count()));
  if (wait == WAIT_OBJECT_0) {
    result.finished = true;
    GetExitCodeProcess(pi.hProcess, &result.exit_code);
  } else {
    TerminateProcess(pi.hProcess, 1);
    WaitForSingleObject(pi.hProcess, 5000);
  }
  if (reader) {
    // Ein Kindprozess kann die Pipe geerbt haben und offen halten: dann das Lesen abbrechen.
    if (WaitForSingleObject(reader, 5000) == WAIT_TIMEOUT) {
      CancelSynchronousIo(reader);
      WaitForSingleObject(reader, INFINITE);
    }
    CloseHandle(reader);
  }
  CloseHandle(read);
  CloseHandle(pi.hThread);
  CloseHandle(pi.hProcess);
  result.error_output = std::move(collected);
  return result;
}

std::optional<std::filesystem::path> find_on_path(const wchar_t* name) {
  auto paths = env_path(L"PATH");
  if (!paths) return std::nullopt;
  std::wstringstream stream(paths->wstring());
  std::wstring dir;
  while (std::getline(stream, dir, L';')) {
    if (dir.empty()) continue;
    std::filesystem::path candidate = std::filesystem::path(dir) / name;
    std::error_code ec;
    if (std::filesystem::is_regular_file(candidate, ec)) return candidate;
  }
  return std::nullopt;
}

}  // namespace james
