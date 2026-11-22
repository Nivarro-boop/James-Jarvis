#include "secrets.hpp"

#include <windows.h>
#include <dpapi.h>

#include <nlohmann/json.hpp>

#include "util.hpp"

namespace james {

static std::string dpapi(const std::string& data, bool seal) {
  DATA_BLOB input{static_cast<DWORD>(data.size()), reinterpret_cast<BYTE*>(const_cast<char*>(data.data()))};
  DATA_BLOB output{};
  BOOL ok = seal ? CryptProtectData(&input, nullptr, nullptr, nullptr, nullptr, CRYPTPROTECT_UI_FORBIDDEN, &output)
                 : CryptUnprotectData(&input, nullptr, nullptr, nullptr, nullptr, CRYPTPROTECT_UI_FORBIDDEN, &output);
  if (!ok) throw Error(seal ? "Verschlüsseln fehlgeschlagen." : "Entschlüsseln fehlgeschlagen.");
  std::string out(reinterpret_cast<char*>(output.pbData), output.cbData);
  SecureZeroMemory(output.pbData, output.cbData);
  LocalFree(output.pbData);
  return out;
}

std::string dpapi_protect(const std::string& data) { return dpapi(data, true); }
std::string dpapi_unprotect(const std::string& data) { return dpapi(data, false); }

Secrets::Secrets(std::filesystem::path path) : path_(std::move(path)) {
  std::error_code ec;
  if (path_.empty() || !std::filesystem::exists(path_, ec)) return;
  std::string plain;
  try {
    plain = dpapi_unprotect(read_file(path_));
  } catch (const std::exception&) {
    throw Error("Geheimnisse aus " + narrow(path_.wstring()) +
                " konnten nicht entschlüsselt werden; die Datei bleibt unverändert.");
  }
  auto parsed = nlohmann::json::parse(plain, nullptr, false);
  if (parsed.is_discarded() || !parsed.is_object())
    throw Error("Geheimnisdatei " + narrow(path_.wstring()) + " ist ungültig und bleibt unverändert.");
  for (auto& [key, value] : parsed.items())
    if (value.is_string()) map_[key] = value.get<std::string>();
}

std::optional<std::string> Secrets::get(const std::string& key) const {
  std::lock_guard lock(mutex_);
  auto it = map_.find(key);
  if (it == map_.end() || it->second.empty()) return std::nullopt;
  return it->second;
}

void Secrets::set(const std::string& key, const std::string& value) {
  std::lock_guard lock(mutex_);
  auto snapshot = map_;
  if (value.empty())
    snapshot.erase(key);
  else
    snapshot[key] = value;
  if (!path_.empty()) write_file_atomic(path_, dpapi_protect(nlohmann::json(snapshot).dump()));
  map_ = std::move(snapshot);
}

}  // namespace james
