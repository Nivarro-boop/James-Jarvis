// Anmeldung mit dem ChatGPT-Konto und Antworten über den ChatGPT-Plan (Responses-API, ohne API-Schlüssel).
#pragma once

#include <memory>
#include <mutex>
#include <string>
#include <vector>

#include "agent.hpp"

namespace james {

class Secrets;

/// Prüft ein ID-Token (RS256, Aussteller, Empfänger, Nonce, Ablauf) mit den Schlüsseln aus `jwks`.
/// Liefert die Angaben des Tokens. Wirft `Error`.
json verify_id_token(const std::string& jwt, const json& jwks, const std::string& client_id, const std::string& nonce, long long now);

/// Meldet im Browser an. `existing_client` = bisherige Registrierung oder leer. Liefert die Client-ID.
std::string chatgpt_connect(Secrets& secrets, const std::string& host_id, const std::string& existing_client);
/// Gültiges Zugriffstoken; erneuert es bei Bedarf.
std::string chatgpt_access_token(Secrets& secrets);
/// Meldet ab und widerruft die Sitzung bei OpenAI.
void chatgpt_disconnect(Secrets& secrets);
/// Modelle, die der Plan anbietet: [{slug, display_name}].
json chatgpt_models(Secrets& secrets);
/// Verlauf im Format der Responses-API.
json chatgpt_input(const std::vector<Msg>& history);

class ChatGptProvider final : public Provider {
 public:
  ChatGptProvider(Secrets& secrets, std::mutex& lock, std::string model)
      : secrets_(secrets), lock_(lock), model_(std::move(model)) {}
  std::string id() const override { return "chatgpt"; }
  void run(const Turn& turn, const Sink& sink) override;

 private:
  Secrets& secrets_;
  std::mutex& lock_;
  std::string model_;
};

}  // namespace james
