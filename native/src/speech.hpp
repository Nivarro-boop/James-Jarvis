// OpenAI-Sprachdienste: Spracherkennung, Vorlesestimme und Live-Gespräch (WebRTC).
// Text und Audio gehen dafür an OpenAI; James nutzt sie nur, wenn der Nutzer sie gewählt hat.
#pragma once

#include <nlohmann/json.hpp>
#include <string>
#include <utility>
#include <vector>

namespace james {

using json = nlohmann::json;

constexpr const char* kTtsModel = "gpt-4o-mini-tts";
/// OpenAI nimmt höchstens 4096 Zeichen je Anfrage an.
constexpr size_t kTtsMaxChars = 4096;
constexpr const char* kVoicePreviewText =
    "Hallo, ich bin James. Ich habe zwei passende Aufträge gefunden. Soll ich dir den kürzeren zuerst zeigen?";

bool valid_openai_voice(const std::string& voice);
/// Anfrage an `/v1/audio/speech`. Wirft `Error`, wenn Text leer, zu lang oder Stimme unbekannt ist.
json tts_request_body(const std::string& text, const std::string& voice, const std::string& gender);
/// MP3-Audio von OpenAI.
std::string openai_speech(const std::string& key, const json& body);

/// Dateiendung zum Audio-Typ der Aufnahme; wirft bei unbekanntem Format.
std::string audio_extension(const std::string& mime);
/// Multipart-Formular mit Textfeldern und einer Datei. Liefert Inhalt und Content-Type.
std::pair<std::string, std::string> multipart_form(const std::vector<std::pair<std::string, std::string>>& fields,
                                                   const std::string& file_field, const std::string& file_name,
                                                   const std::string& file_type, const std::string& file_data);
/// Text einer Aufnahme über die OpenAI-Spracherkennung.
std::string openai_transcribe(const std::string& key, const std::string& model, const std::string& mime, const std::string& audio);

/// Prüft ein WebRTC-Angebot der Oberfläche.
bool valid_sdp(const std::string& sdp);
/// Tauscht das WebRTC-Angebot gegen die Antwort von OpenAI, ohne den Schlüssel der Oberfläche zu zeigen.
std::string openai_live_answer(const std::string& key, const std::string& sdp);

}  // namespace james
