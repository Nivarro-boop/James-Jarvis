#include "speech.hpp"

#include <algorithm>
#include <array>

#include "http.hpp"
#include "util.hpp"

namespace james {

namespace {

constexpr std::array<const char*, 13> kVoices{"marin", "cedar", "alloy", "ash",  "ballad",  "coral", "echo",
                                              "fable", "nova",  "onyx",  "sage", "shimmer", "verse"};

constexpr const char* kTtsInstructions =
    "Sprich in klarem, natürlichem Deutsch mit ruhiger Präsenz. Klinge wie ein aufmerksamer Gesprächspartner. Setze kurze, "
    "hörbare Pausen zwischen Gedanken, betone die entscheidenden Wörter leicht und sprich Namen und Zahlen verständlich aus. "
    "Nutze natürliche Satzmelodie und einen ruhigen Abschluss. Stelle Rückfragen mit lebendiger, aufmerksamer Intonation.";

constexpr const char* kLiveInstructions =
    "Du heißt James. Sprich natürliches Deutsch, ruhig, lebendig und direkt. Lass den Nutzer ausreden. Reagiere gelassen auf "
    "Unterbrechungen. Gib kurze, konkrete Antworten und passe dich dem Gesprächstempo an. Dieser Live-Modus führt keine "
    "Desktop-Aktionen aus. Verweise bei Aufträgen, Auszahlungen und Aktionen auf den Sprachauftrag oder das jeweilige Fenster in "
    "James.";

std::string api_error(const std::string& body) {
  auto parsed = json::parse(body, nullptr, false);
  auto message = parsed.is_object() ? parsed.value("/error/message"_json_pointer, json()) : json();
  return message.is_string() ? message.get<std::string>() : "API-Fehler";
}

}  // namespace

bool valid_openai_voice(const std::string& voice) {
  return voice.empty() || std::ranges::find(kVoices, voice) != kVoices.end();
}

json tts_request_body(const std::string& text, const std::string& voice, const std::string& gender) {
  auto input = trim(text);
  if (input.empty()) throw Error("Kein Text zum Vorlesen.");
  if (utf8_length(input) > kTtsMaxChars) throw Error("Der Text ist zum Vorlesen zu lang.");
  if (!valid_openai_voice(voice)) throw Error("Unbekannte OpenAI-Stimme.");
  auto chosen = !voice.empty() ? voice : gender == "male" ? std::string("cedar") : std::string("marin");
  return {{"model", kTtsModel},
          {"voice", chosen},
          {"input", input},
          {"instructions", kTtsInstructions},
          {"response_format", "mp3"}};
}

std::string openai_speech(const std::string& key, const json& body) {
  auto response = http({.method = "POST",
                        .url = "https://api.openai.com/v1/audio/speech",
                        .headers = {{"Content-Type", "application/json"}, {"Authorization", "Bearer " + key}},
                        .body = body.dump(),
                        .timeout_ms = 60000,
                        .max_bytes = 16 * 1024 * 1024});
  if (!response.ok()) throw Error("Sprachausgabe (" + std::to_string(response.status) + "): " + api_error(response.body));
  if (response.body.empty()) throw Error("Die Sprachausgabe lieferte kein Audio.");
  return response.body;
}

std::string audio_extension(const std::string& mime) {
  auto bare = trim(mime.substr(0, mime.find(';')));
  if (bare == "audio/webm") return "webm";
  if (bare == "audio/ogg") return "ogg";
  if (bare == "audio/mp4") return "mp4";
  if (bare == "audio/wav") return "wav";
  throw Error("Dieses Audioformat wird nicht unterstützt.");
}

std::pair<std::string, std::string> multipart_form(const std::vector<std::pair<std::string, std::string>>& fields,
                                                   const std::string& file_field, const std::string& file_name,
                                                   const std::string& file_type, const std::string& file_data) {
  auto boundary = "----James" + uuid4();
  std::string body;
  for (auto& [name, value] : fields)
    body += "--" + boundary + "\r\nContent-Disposition: form-data; name=\"" + name + "\"\r\n\r\n" + value + "\r\n";
  body += "--" + boundary + "\r\nContent-Disposition: form-data; name=\"" + file_field + "\"; filename=\"" + file_name +
          "\"\r\nContent-Type: " + file_type + "\r\n\r\n" + file_data + "\r\n--" + boundary + "--\r\n";
  return {std::move(body), "multipart/form-data; boundary=" + boundary};
}

std::string openai_transcribe(const std::string& key, const std::string& model, const std::string& mime, const std::string& audio) {
  if (model != "gpt-transcribe" && model != "whisper-1") throw Error("Unbekanntes Sprachmodell.");
  if (audio.empty()) throw Error("Die Aufnahme ist leer.");
  auto extension = audio_extension(mime);
  auto type = trim(mime.substr(0, mime.find(';')));
  auto [body, content_type] = multipart_form({{"model", model}, {model == "gpt-transcribe" ? "languages[]" : "language", "de"}},
                                             "file", "recording." + extension, type, audio);
  HttpResponse response;
  try {
    response = http({.method = "POST",
                     .url = "https://api.openai.com/v1/audio/transcriptions",
                     .headers = {{"Content-Type", content_type}, {"Authorization", "Bearer " + key}},
                     .body = std::move(body),
                     .timeout_ms = 35000});
  } catch (const NetError& error) {
    throw Error(error.transient && !error.connect ? "Die Spracherkennung antwortet zu langsam. Bitte erneut sprechen."
                                                  : "Spracherkennung nicht erreichbar. Bitte prüfe die Internetverbindung.");
  }
  if (!response.ok()) throw Error("Spracherkennung (" + std::to_string(response.status) + "): " + api_error(response.body));
  auto parsed = json::parse(response.body, nullptr, false);
  if (!parsed.is_object() || !parsed.contains("text") || !parsed["text"].is_string()) throw Error("Keine Transkription erhalten.");
  return parsed["text"].get<std::string>();
}

bool valid_sdp(const std::string& sdp) {
  return sdp.size() <= 64000 && starts_with(sdp, "v=0") && sdp.find("m=audio ") != std::string::npos;
}

std::string openai_live_answer(const std::string& key, const std::string& sdp) {
  if (!valid_sdp(sdp)) throw Error("Ungültiges Audio-Verbindungsangebot.");
  json request = {{"session",
                   {{"model", "gpt-live-1"},
                    {"store", false},
                    {"client", {{"data_channel", {{"allowed_client_events", {"session.close"}}}}}},
                    {"instructions", kLiveInstructions},
                    {"audio", {{"output", {{"voice", "cedar"}}}}}}},
                  {"transport", {{"type", "webrtc"}, {"sdp", sdp}}}};
  HttpResponse response;
  try {
    response = http({.method = "POST",
                     .url = "https://api.openai.com/v1/live/sessions",
                     .headers = {{"Content-Type", "application/json"}, {"Authorization", "Bearer " + key}},
                     .body = request.dump(),
                     .timeout_ms = 15000});
  } catch (const NetError&) {
    throw Error("James Live konnte OpenAI nicht erreichen. Prüfe deine Verbindung.");
  }
  if (response.status == 401 || response.status == 403 || response.status == 404)
    throw Error("Prüfe, ob dein API-Projekt Zugriff auf GPT-Live-1 hat.");
  if (response.status == 429) throw Error("OpenAI meldet ein Limit. Prüfe das API-Guthaben oder versuche es später.");
  if (!response.ok()) throw Error("James Live konnte die Sitzung nicht öffnen (HTTP " + std::to_string(response.status) + ").");
  auto parsed = json::parse(response.body, nullptr, false);
  auto answer = parsed.is_object() ? parsed.value("/transport/sdp"_json_pointer, json()) : json();
  if (!answer.is_string() || !starts_with(answer.get<std::string>(), "v=0") || answer.get<std::string>().size() > 64000)
    throw Error("OpenAI lieferte keine gültige Audio-Verbindungsantwort.");
  return answer.get<std::string>();
}

}  // namespace james
