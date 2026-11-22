#include "gpu.hpp"

#include <windows.h>

#include <filesystem>
#include <vector>

#include "util.hpp"

namespace james {

namespace {

// Ausschnitt aus nvml.h: Jede Funktion liefert 0 (NVML_SUCCESS) bei Erfolg.
using Device = struct nvmlDevice_st*;
using InitFn = int (*)();
using CountFn = int (*)(unsigned int*);
using HandleFn = int (*)(unsigned int, Device*);
using EnergyFn = int (*)(Device, unsigned long long*);

template <class Fn>
Fn symbol(HMODULE library, const char* name) {
  return reinterpret_cast<Fn>(reinterpret_cast<void*>(GetProcAddress(library, name)));
}

/// Nur aus dem Systemordner oder dem NVIDIA-Programmordner laden, nie aus dem Arbeitsordner.
HMODULE load_nvml() {
  if (auto library = LoadLibraryExW(L"nvml.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32)) return library;
  auto programs = env_path(L"ProgramW6432");
  if (!programs) return nullptr;
  auto path = *programs / L"NVIDIA Corporation" / L"NVSMI" / L"nvml.dll";
  std::error_code ec;
  if (!std::filesystem::is_regular_file(path, ec)) return nullptr;
  return LoadLibraryExW(path.c_str(), nullptr, LOAD_WITH_ALTERED_SEARCH_PATH);
}

struct Nvml {
  EnergyFn energy = nullptr;
  std::vector<Device> devices;

  Nvml() {
    HMODULE library = load_nvml();
    if (!library) return;
    auto init = symbol<InitFn>(library, "nvmlInit_v2");
    auto count = symbol<CountFn>(library, "nvmlDeviceGetCount_v2");
    auto handle = symbol<HandleFn>(library, "nvmlDeviceGetHandleByIndex_v2");
    energy = symbol<EnergyFn>(library, "nvmlDeviceGetTotalEnergyConsumption");
    if (!init || !count || !handle || !energy || init() != 0) return;
    unsigned int found = 0;
    if (count(&found) != 0) return;
    for (unsigned int i = 0; i < found && i < 16; ++i) {
      Device device = nullptr;
      unsigned long long reading = 0;
      if (handle(i, &device) == 0 && energy(device, &reading) == 0) devices.push_back(device);
    }
    // Die Bibliothek bleibt bis zum Ende des Programms geladen.
  }
};

}  // namespace

std::optional<unsigned long long> gpu_energy_mj() {
  static const Nvml nvml;
  if (nvml.devices.empty()) return std::nullopt;
  unsigned long long total = 0;
  for (auto device : nvml.devices) {
    unsigned long long reading = 0;
    if (nvml.energy(device, &reading) != 0) return std::nullopt;
    total += reading;
  }
  return total;
}

}  // namespace james
