// Texterkennung mit der in Windows eingebauten OCR; das Bild verlässt den PC nicht.
#pragma once

#include <string>

namespace james {

/// Prüft PNG/JPEG-Daten bis 8 MiB. Wirft `Error` mit Meldung für die Oberfläche.
void check_ocr_image(const std::string& bytes);
/// Erkannter Text, Zeilen durch Zeilenumbruch getrennt.
std::string recognize_text(const std::string& bytes);

}  // namespace james
