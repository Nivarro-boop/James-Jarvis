// Werkzeuge, die den PC verändern: Dateien schreiben, Fenster und Energie steuern, Bildschirm ansehen, PowerShell.
// Jedes dieser Werkzeuge braucht eine Freigabe; PowerShell hat zusätzlich ein eigenes, standardmäßig gesperrtes Recht.
#pragma once

#include <filesystem>
#include <string>
#include <vector>

#include "tools.hpp"

namespace james {

/// Hängt die Werkzeuge an die Registrierung an.
void add_system_tools(std::vector<Tool>& tools);

/// Pfad, den James schreiben, verschieben oder löschen darf: im Benutzerordner `home`, nicht in AppData und
/// nicht in versteckten Ordnern (Name mit Punkt). Die Datei muss nicht existieren. Wirft `Error`.
std::filesystem::path writable_user_path(const std::string& text, const std::filesystem::path& home);
/// Textformate, die sich per Doppelklick nicht selbst ausführen (keine .bat, .ps1, .js, .exe …).
bool writable_extension(const std::filesystem::path& path);
/// Argument für powershell.exe -EncodedCommand: UTF-16LE, Base64.
std::string powershell_encoded(const std::string& command);
/// Bildgröße nach dem Verkleinern auf höchstens `max_side` Pixel je Seite (Seitenverhältnis bleibt).
std::pair<int, int> fit_size(int width, int height, int max_side);

struct CommandResult {
  unsigned long exit_code = 0;
  bool timed_out = false;
  std::string output;
};
/// Startet ein Programm ohne Fenster, sammelt stdout und stderr (höchstens `max_output` Bytes, als UTF-8) und beendet
/// es samt Kindprozessen nach `timeout_ms`.
CommandResult run_captured(const std::wstring& command_line, const std::filesystem::path& folder, unsigned timeout_ms, size_t max_output);
/// Gültiges UTF-8; Ausgaben in der OEM-Codepage (ältere Konsolenprogramme) werden umgewandelt.
std::string console_text(const std::string& bytes);

}  // namespace james
