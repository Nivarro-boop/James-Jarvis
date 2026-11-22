// Energie der Grafikkarte über NVML, die Bibliothek des NVIDIA-Treibers.
// Wird erst zur Laufzeit geladen: Ohne NVIDIA-Treiber läuft James unverändert.
#pragma once

#include <optional>

namespace james {

/// Energiezähler aller NVIDIA-Grafikkarten in Millijoule seit dem Treiberstart.
/// nullopt ohne NVIDIA-Treiber oder bei Karten ohne Zähler (älter als Volta).
std::optional<unsigned long long> gpu_energy_mj();

}  // namespace james
