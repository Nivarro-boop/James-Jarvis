// API-Schlüssel und Anmeldungen in secrets.bin, verschlüsselt mit Windows DPAPI
// (an das Windows-Benutzerkonto gebunden). Gleiches Format wie die Tauri-Version.
#pragma once

#include <filesystem>
#include <map>
#include <mutex>
#include <optional>
#include <string>

namespace james {

class Secrets {
 public:
  /// Leerer Pfad = nur im Speicher (Tests).
  explicit Secrets(std::filesystem::path path = {});
  std::optional<std::string> get(const std::string& key) const;
  bool has(const std::string& key) const { return get(key).has_value(); }
  /// Leerer Wert löscht den Eintrag.
  void set(const std::string& key, const std::string& value);

 private:
  std::filesystem::path path_;
  mutable std::mutex mutex_;
  std::map<std::string, std::string> map_;
};

std::string dpapi_protect(const std::string& data);
std::string dpapi_unprotect(const std::string& data);

}  // namespace james
