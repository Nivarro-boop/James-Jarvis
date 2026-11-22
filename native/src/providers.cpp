#include "providers.hpp"

#include <map>

#include "http.hpp"
#include "local_llm.hpp"
#include "util.hpp"

namespace james {

namespace {

json parse_body(const HttpResponse& response) {
  auto body = json::parse(response.body, nullptr, false);
  return body.is_discarded() ? json::object() : body;
}

std::string error_message(const json& body, const char* fallback) {
  if (body.contains("error") && body["error"].is_object() && body["error"].contains("message") &&
      body["error"]["message"].is_string())
    return body["error"]["message"].get<std::string>();
  return fallback;
}

std::string status_text(int status) { return std::to_string(status); }

const json* pointer(const json& value, const char* path) {
  json::json_pointer ptr(path);
  return value.contains(ptr) ? &value.at(ptr) : nullptr;
}

}  // namespace

std::string strip_thinking(const std::string& text) {
  auto end = text.rfind("</think>");
  if (end != std::string::npos) return trim(text.substr(end + 8));
  auto start = text.find("<think>");
  if (start != std::string::npos) return trim(text.substr(0, start));
  return trim(text);
}

void OpenAiProvider::run(const Turn& turn, const Sink& sink) {
  json messages = json::array({{{"role", "system"}, {"content", turn.system}}});
  for (auto& m : turn.messages) {
    json message = {{"role", m.role}, {"content", m.content}};
    if (m.tool_call_id) message["tool_call_id"] = *m.tool_call_id;
    if (m.tool_calls) {
      json calls = json::array();
      for (auto& c : *m.tool_calls)
        calls.push_back({{"id", c.id}, {"type", "function"}, {"function", {{"name", c.name}, {"arguments", c.arguments.dump()}}}});
      message["tool_calls"] = calls;
    }
    messages.push_back(message);
  }
  json request = {{"model", model_}, {"messages", messages}};
  // GPT-6 und lokale Qwen-Modelle in LM Studio sollen nicht minutenlang „nachdenken“.
  if (model_ == "gpt-6-luna" || model_ == "gpt-6-sol" || local_ == "lmstudio") request["reasoning_effort"] = "none";
  if (!turn.tools.empty()) {
    json tools = json::array();
    for (auto& t : turn.tools)
      tools.push_back({{"type", "function"}, {"function", {{"name", t.name}, {"description", t.description}, {"parameters", t.parameters}}}});
    request["tools"] = tools;
  }
  HttpRequest call{.method = "POST", .headers = {{"Content-Type", "application/json"}}, .body = request.dump(), .timeout_ms = 180000};
  if (local_.empty()) {
    if (!key_) throw Error("Ungültige Anbieter-Konfiguration.");
    call.url = "https://api.openai.com/v1/chat/completions";
    call.headers.emplace_back("Authorization", "Bearer " + *key_);
  } else {
    call.url = "http://127.0.0.1:" + std::to_string(port_) + "/v1/chat/completions";
  }
  HttpResponse response;
  try {
    response = http(call);
  } catch (const NetError& error) {
    if (local_.empty() || !error.connect) throw;
    // LM Studio wurde seit der Einrichtung geschlossen: Server einmal starten und erneut versuchen.
    if (local_ == "lmstudio" && wake_lmstudio(port_)) {
      response = http(call);
    } else {
      throw Error(std::string(local_ == "lmstudio" ? "LM Studio" : "Ollama") +
                  " ist lokal nicht erreichbar. Bitte das Programm öffnen und in den Einstellungen die Modelle neu laden.");
    }
  }
  auto body = parse_body(response);
  if (!response.ok()) throw Error(id() + " (" + status_text(response.status) + " ): " + error_message(body, "Unbekannter API-Fehler"));
  if (auto reason = pointer(body, "/choices/0/finish_reason"); reason && *reason == "length")
    throw Error("Die Antwort wurde wegen der Ausgabelänge abgeschnitten. Es wurden keine unvollständigen Werkzeugaufrufe ausgeführt.");
  auto message = pointer(body, "/choices/0/message");
  if (!message || !message->is_object()) throw Error("Das Modell lieferte keine Antwort.");
  if (message->contains("refusal") && (*message)["refusal"].is_string())
    sink({Chunk::Kind::Text, (*message)["refusal"].get<std::string>(), {}, {}});
  if (message->contains("content") && (*message)["content"].is_string()) {
    auto text = (*message)["content"].get<std::string>();
    if (!local_.empty()) text = strip_thinking(text);
    if (!text.empty()) sink({Chunk::Kind::Text, text, {}, {}});
  }
  if (message->contains("tool_calls") && (*message)["tool_calls"].is_array()) {
    for (auto& c : (*message)["tool_calls"]) {
      if (!c.contains("id") || !c["id"].is_string()) throw Error("Tool-Aufruf ohne ID");
      if (!c.contains("function") || !c["function"].contains("name") || !c["function"]["name"].is_string())
        throw Error("Tool-Aufruf ohne Namen");
      std::string args = c["function"].contains("arguments") && c["function"]["arguments"].is_string()
                             ? c["function"]["arguments"].get<std::string>()
                             : "{}";
      sink({Chunk::Kind::Call, {}, ToolCall{c["id"], c["function"]["name"], parse_arguments(args)}, {}});
    }
  }
  sink({Chunk::Kind::Done, {}, {}, {}});
}

static json anthropic_messages(const std::vector<Msg>& history) {
  json out = json::array();
  for (auto& msg : history) {
    if (msg.role == "tool") {
      json block = {{"type", "tool_result"}, {"tool_use_id", msg.tool_call_id.value_or("")}, {"content", msg.content}};
      if (!out.empty() && out.back()["role"] == "user" && out.back()["content"].is_array())
        out.back()["content"].push_back(block);
      else
        out.push_back({{"role", "user"}, {"content", json::array({block})}});
    } else if (msg.role == "assistant") {
      json blocks = json::array();
      if (!msg.content.empty()) blocks.push_back({{"type", "text"}, {"text", msg.content}});
      if (msg.tool_calls)
        for (auto& c : *msg.tool_calls) blocks.push_back({{"type", "tool_use"}, {"id", c.id}, {"name", c.name}, {"input", c.arguments}});
      if (!blocks.empty()) out.push_back({{"role", "assistant"}, {"content", blocks}});
    } else if (msg.role == "user") {
      out.push_back({{"role", "user"}, {"content", msg.content}});
    }
  }
  return out;
}

void AnthropicProvider::run(const Turn& turn, const Sink& sink) {
  json tools = json::array();
  for (auto& t : turn.tools) tools.push_back({{"name", t.name}, {"description", t.description}, {"input_schema", t.parameters}});
  json request = {{"model", model_}, {"max_tokens", 4096}, {"system", turn.system}, {"messages", anthropic_messages(turn.messages)}, {"tools", tools}};
  auto response = http({.method = "POST",
                        .url = "https://api.anthropic.com/v1/messages",
                        .headers = {{"Content-Type", "application/json"}, {"x-api-key", key_}, {"anthropic-version", "2023-06-01"}},
                        .body = request.dump()});
  auto body = parse_body(response);
  if (!response.ok()) throw Error("Anthropic (" + status_text(response.status) + " ): " + error_message(body, "API-Fehler"));
  if (body.value("stop_reason", "") == "max_tokens")
    throw Error("Anthropic-Antwort wurde wegen der Ausgabelänge abgeschnitten. Es wurden keine unvollständigen Werkzeugaufrufe ausgeführt.");
  if (!body.contains("content") || !body["content"].is_array()) throw Error("Anthropic lieferte keine Antwort");
  for (auto& block : body["content"]) {
    auto type = block.value("type", "");
    if (type == "text" && block.contains("text") && block["text"].is_string()) {
      sink({Chunk::Kind::Text, block["text"].get<std::string>(), {}, {}});
    } else if (type == "tool_use") {
      if (!block.contains("id") || !block["id"].is_string()) throw Error("Tool-Aufruf ohne ID");
      if (!block.contains("name") || !block["name"].is_string()) throw Error("Tool-Aufruf ohne Namen");
      sink({Chunk::Kind::Call, {}, ToolCall{block["id"], block["name"], block.value("input", json::object())}, {}});
    }
  }
  sink({Chunk::Kind::Done, {}, {}, {}});
}

static json gemini_contents(const std::vector<Msg>& history) {
  json out = json::array();
  std::map<std::string, std::pair<std::string, bool>> calls;
  for (auto& m : history) {
    if (m.role == "user") {
      out.push_back({{"role", "user"}, {"parts", json::array({{{"text", m.content}}})}});
    } else if (m.role == "assistant") {
      if (m.tool_calls) {
        for (auto& c : *m.tool_calls) {
          bool has_id = false;
          if (m.provider_data && m.provider_data->is_array())
            for (auto& part : *m.provider_data)
              if (auto id = pointer(part, "/functionCall/id"); id && *id == c.id) has_id = true;
          calls[c.id] = {c.name, has_id};
        }
      }
      json parts;
      if (m.provider_data && m.provider_data->is_array()) {
        parts = *m.provider_data;
      } else {
        parts = json::array();
        if (!m.content.empty()) parts.push_back({{"text", m.content}});
        if (m.tool_calls)
          for (auto& c : *m.tool_calls) parts.push_back({{"functionCall", {{"name", c.name}, {"args", c.arguments}}}});
      }
      if (!parts.empty()) out.push_back({{"role", "model"}, {"parts", parts}});
    } else if (m.role == "tool") {
      auto id = m.tool_call_id.value_or("");
      auto known = calls.find(id);
      json part = {{"functionResponse", {{"name", known != calls.end() ? known->second.first : "unknown"}, {"response", {{"result", m.content}}}}}};
      if (known != calls.end() && known->second.second) part["functionResponse"]["id"] = id;
      if (!out.empty() && out.back()["role"] == "user" && !out.back()["parts"].empty() &&
          out.back()["parts"][0].contains("functionResponse"))
        out.back()["parts"].push_back(part);
      else
        out.push_back({{"role", "user"}, {"parts", json::array({part})}});
    }
  }
  return out;
}

void GeminiProvider::run(const Turn& turn, const Sink& sink) {
  json declarations = json::array();
  for (auto& t : turn.tools) {
    json declaration = {{"name", t.name}, {"description", t.description}};
    // Gemini lehnt ein Objekt-Schema ohne Felder ab.
    if (t.parameters.contains("properties") && !t.parameters["properties"].empty()) declaration["parameters"] = t.parameters;
    declarations.push_back(declaration);
  }
  json request = {{"systemInstruction", {{"parts", json::array({{{"text", turn.system}}})}}},
                  {"contents", gemini_contents(turn.messages)},
                  {"tools", json::array({{{"functionDeclarations", declarations}}})}};
  auto response = http({.method = "POST",
                        .url = "https://generativelanguage.googleapis.com/v1beta/models/" + url_encode(model_) + ":generateContent",
                        .headers = {{"Content-Type", "application/json"}, {"x-goog-api-key", key_}},
                        .body = request.dump()});
  auto body = parse_body(response);
  if (!response.ok()) throw Error("Gemini (" + status_text(response.status) + " ): " + error_message(body, "API-Fehler"));
  if (auto reason = pointer(body, "/candidates/0/finishReason"); reason && *reason == "MAX_TOKENS")
    throw Error("Gemini-Antwort wurde wegen der Ausgabelänge abgeschnitten. Es wurden keine unvollständigen Werkzeugaufrufe ausgeführt.");
  auto parts = pointer(body, "/candidates/0/content/parts");
  if (!parts || !parts->is_array()) {
    auto reason = pointer(body, "/candidates/0/finishReason");
    if (!reason) reason = pointer(body, "/promptFeedback/blockReason");
    throw Error("Gemini lieferte keine Antwort (" + (reason && reason->is_string() ? reason->get<std::string>() : "ohne Angabe eines Grundes") + ").");
  }
  sink({Chunk::Kind::ProviderData, {}, {}, *parts});
  for (auto& p : *parts) {
    if (p.value("thought", false) != true && p.contains("text") && p["text"].is_string())
      sink({Chunk::Kind::Text, p["text"].get<std::string>(), {}, {}});
    if (p.contains("functionCall")) {
      auto& call = p["functionCall"];
      if (!call.contains("name") || !call["name"].is_string()) throw Error("Tool-Aufruf ohne Namen");
      std::string id = call.contains("id") && call["id"].is_string() ? call["id"].get<std::string>() : uuid4();
      sink({Chunk::Kind::Call, {}, ToolCall{id, call["name"], call.value("args", json::object())}, {}});
    }
  }
  sink({Chunk::Kind::Done, {}, {}, {}});
}

}  // namespace james
