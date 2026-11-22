// Tests für den C++-Kern ohne Fenster und ohne Netz.
#include <windows.h>

#include <cmath>
#include <cstdio>
#include <functional>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "agent.hpp"
#include "app.hpp"
#include "calc.hpp"
#include "db.hpp"
#include "html.hpp"
#include "local_llm.hpp"
#include "providers.hpp"
#include "secrets.hpp"
#include "security.hpp"
#include "settings.hpp"
#include "tools.hpp"
#include "util.hpp"

using namespace james;

static int g_failed = 0, g_passed = 0;

#define CHECK(cond)                                                    \
  do {                                                                 \
    if (cond) {                                                        \
      ++g_passed;                                                      \
    } else {                                                           \
      ++g_failed;                                                      \
      std::printf("FEHLER %s:%d: %s\n", __FILE__, __LINE__, #cond);    \
    }                                                                  \
  } while (0)

template <class F>
static bool throws(F f) {
  try {
    f();
  } catch (...) {
    return true;
  }
  return false;
}

/// Test-Anbieter mit fest vorgegebenem Verhalten.
struct FakeProvider : Provider {
  std::function<void(const Turn&, const Sink&)> body;
  std::atomic<int> calls{0};
  std::string id() const override { return "test"; }
  void run(const Turn& turn, const Sink& sink) override {
    ++calls;
    body(turn, sink);
  }
};

static Chunk text(std::string t) { return {Chunk::Kind::Text, std::move(t), {}, {}}; }
static Chunk call(std::string id, std::string name, json args = json::object()) {
  return {Chunk::Kind::Call, {}, ToolCall{std::move(id), std::move(name), std::move(args)}, {}};
}
static Chunk done() { return {Chunk::Kind::Done, {}, {}, {}}; }

struct Log {
  std::mutex mutex;
  std::vector<json> events;
  Emitter emitter() {
    return [this](const json& e) {
      std::lock_guard lock(mutex);
      events.push_back(e);
    };
  }
  bool has(const std::string& type, const std::string& field = {}, const std::string& value = {}) {
    std::lock_guard lock(mutex);
    for (auto& e : events)
      if (e["type"] == type && (field.empty() || e[field] == value)) return true;
    return false;
  }
};

static void test_text_helpers() {
  CHECK(conversation_title("  Wie   wird\n das Wetter? ") == "Wie wird das Wetter?");
  CHECK(utf8_length(conversation_title(std::string(70, 'a'))) == 60);
  CHECK(utf8_prefix("äöü", 2) == "äö");
  CHECK(has_control("a\nb") && !has_control("Grüße"));
  CHECK(url_encode("a b&ä") == "a%20b%26%C3%A4");
  CHECK(base64_encode("Hallo") == "SGFsbG8=");
  CHECK(strip_thinking("<think>Hmm.</think>\n\nEs sind 4.") == "Es sind 4.");
  CHECK(strip_thinking("Plan…</think>Hallo!") == "Hallo!");
  CHECK(strip_thinking("Antwort <think>abgeschnitten") == "Antwort");
}

static void test_calc() {
  CHECK(format_number(evaluate("(3+4)*2")) == "14");
  CHECK(format_number(evaluate("2^3^2")) == "512");
  CHECK(format_number(evaluate("-2^2")) == "-4");
  CHECK(format_number(evaluate("10^20")) == "100000000000000000000");
  CHECK(format_number(evaluate("1/4")) == "0.25");
  CHECK(std::abs(evaluate("sqrt(2)*sqrt(2)") - 2) < 1e-9);
  CHECK(throws([] { evaluate("abc("); }));
  CHECK(throws([] { evaluate("2+"); }));
  CHECK(!std::isfinite(evaluate("1/0")));
}

static void test_html() {
  CHECK(decode_entities("a &amp; b &lt;c&gt; &#228; &#x41; &bogus;") == "a & b <c> ä A &bogus;");
  CHECK(html_to_text("<p>Hallo <b>Welt</b></p><script>x()</script><p>Zwei</p>") == "Hallo Welt\n\nZwei");
  CHECK(unwrap_redirect("//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa&rut=x") == "https://example.com/a");
  CHECK(!unwrap_redirect("javascript:alert(1)"));
  std::string page =
      "<a rel=\"nofollow\" class=\"result__a\" href=\"//duckduckgo.com/l/?uddg=https%3A%2F%2Fa.example%2F\">Erster &amp; Treffer</a>"
      "<a class=\"result__snippet\" href=\"x\">Ein <b>Ausschnitt</b></a>"
      "<a rel=\"nofollow\" class=\"result__a\" href=\"https://b.example/\">Zweiter</a>";
  auto hits = parse_search(page, 6);
  CHECK(hits.size() == 2);
  CHECK(hits.size() == 2 && hits[0].title == "Erster & Treffer" && hits[0].url == "https://a.example/" &&
        hits[0].snippet == "Ein Ausschnitt");
  CHECK(safe_browser_url("https://de.wikipedia.org/wiki/Wien"));
  CHECK(!safe_browser_url("https://user:pw@example.com/"));
  CHECK(!safe_browser_url("file:///C:/Windows"));
}

static void test_settings_and_security() {
  auto s = with_defaults(json::parse(R"({"city":"Wien","gibt_es_nicht":1,"tool_permissions":{"web":false}})"));
  CHECK(s["city"] == "Wien" && s["provider"] == "lmstudio" && model_for(s, "lmstudio") == "qwen/qwen3.5-4b");
  CHECK(s["tool_permissions"]["web"] == false && s["tool_permissions"]["notes"] == true);
  CHECK(!throws([&] { validate_settings(s); }));
  auto bad = s;
  bad["provider"] = "hacker";
  CHECK(throws([&] { validate_settings(bad); }));
  bad = s;
  bad["speech_pause_ms"] = 900;
  CHECK(throws([&] { validate_settings(bad); }));
  bad = s;
  bad["tool_permissions"]["shell"] = true;
  CHECK(throws([&] { validate_settings(bad); }));

  auto p = default_permissions();
  CHECK(!tool_allowed(p, "shell") && !tool_allowed(p, "send_gmail") && tool_allowed(p, "web_search"));
  p["notes"] = false;
  CHECK(!tool_allowed(p, "add_note") && tool_allowed(p, "clock"));
  auto schema = json::parse(R"({"properties":{"action":{"type":"string","enum":["stop"]},"id":{"type":"integer"}},"required":["action"]})");
  CHECK(!throws([&] { validate_arguments(json::parse(R"({"action":"stop","id":3})"), schema); }));
  CHECK(!throws([&] { validate_arguments(json::parse(R"({"action":"stop","id":null})"), schema); }));
  for (auto raw : {R"({})", R"({"action":null})", R"([])", R"({"action":"run"})", R"({"action":"stop","id":"3"})",
                   R"({"action":"stop","command":"cmd.exe"})"})
    CHECK(throws([&] { validate_arguments(json::parse(raw), schema); }));
  CHECK(throws([] { validate_message(" "); }));
  CHECK(throws([] { validate_message(std::string(kMaxMessageBytes + 1, 'x')); }));
}

static void test_local_llm() {
  CHECK(parse_port(R"({"port":1235})") == 1235);
  CHECK(!parse_port(R"({"port":0})") && !parse_port("kaputt"));
  CHECK((candidate_ports(1235, 1235) == std::vector<int>{1235, 1234}));
  CHECK((candidate_ports(std::nullopt, 4000) == std::vector<int>{4000, 1234, 1235}));
  auto models = chat_models(json::parse(R"({"data":[{"id":"qwen/qwen3.5-4b"},{"id":"text-embedding-nomic"},{"id":"a"},{"id":"a"}]})"));
  CHECK(models && (*models == std::vector<std::string>{"a", "qwen/qwen3.5-4b"}));
  CHECK(valid_model_id("qwen/qwen3.5-4b") && valid_model_id("qwen3.5:4b"));
  CHECK(!valid_model_id("--help") && !valid_model_id("a b") && !valid_model_id("a;rm"));

  // Installierte Modelle ohne laufenden Server finden.
  auto root = std::filesystem::temp_directory_path() / ("james-models-" + uuid4());
  auto put = [](const std::filesystem::path& file, const std::string& text) {
    std::filesystem::create_directories(file.parent_path());
    write_file_atomic(file, text);
  };
  auto lm = root / "lmstudio";
  put(lm / "models/lmstudio-community/Qwen3.5-9B-GGUF/Qwen3.5-9B-Q6_K.gguf", "x");
  put(lm / "models/lmstudio-community/Qwen3.5-9B-GGUF/mmproj-Qwen3.5-9B-BF16.gguf", "x");
  put(lm / "models/bartowski/Phi-4-GGUF/phi-4-Q4.gguf", "x");
  put(lm / "models/nomic-ai/nomic-embed-text-GGUF/nomic.gguf", "x");
  put(lm / "models/leer/OnlyProjector/mmproj.gguf", "x");
  put(lm / "hub/models/qwen/qwen3.5-9b/manifest.json",
      R"({"type":"model","dependencies":[{"type":"model","sources":[{"type":"huggingface","user":"lmstudio-community","repo":"Qwen3.5-9B-GGUF"}]}]})");
  put(lm / "hub/models/qwen/qwen3.5-4b/manifest.json",
      R"({"type":"model","dependencies":[{"sources":[{"user":"lmstudio-community","repo":"Qwen3.5-4B-GGUF"}]}]})");
  CHECK((installed_lmstudio(lm) == std::vector<std::string>{"bartowski/phi-4-gguf", "qwen/qwen3.5-9b"}));
  auto ol = root / "ollama";
  put(ol / "manifests/registry.ollama.ai/library/qwen3.5/2b", "{}");
  put(ol / "manifests/registry.ollama.ai/library/qwen3.5/latest", "{}");
  put(ol / "manifests/registry.ollama.ai/library/nomic-embed-text/latest", "{}");
  put(ol / "manifests/registry.ollama.ai/jane/helper/q4", "{}");
  put(ol / "manifests/hf.co/unsloth/Phi-4-GGUF/Q4_K_M", "{}");
  CHECK((installed_ollama(ol) ==
         std::vector<std::string>{"hf.co/unsloth/Phi-4-GGUF:Q4_K_M", "jane/helper:q4", "qwen3.5:2b", "qwen3.5:latest"}));
  CHECK(installed_lmstudio(root / "fehlt").empty() && installed_ollama(root / "fehlt").empty());
  std::filesystem::remove_all(root);
}

static void test_db_and_secrets() {
  Db db;
  db.add_text(Table::Notes, "Milch");
  CHECK(db.list_notes().size() == 1);
  CHECK(db.add_task_list("Eins\n\n Zwei \n") == 2);
  auto tasks = db.list_tasks();
  CHECK(tasks.size() == 2 && tasks[0]["text"] == "Eins");
  CHECK(throws([&] { db.add_task_list("  \n"); }));
  auto id = db.save_exchange(std::nullopt, "Erste Frage", "Antwort");
  CHECK(db.save_exchange(id, "Zweite", "Antwort 2") == id);
  CHECK(db.conversation_messages(id).size() == 4);
  CHECK(db.list_conversations()[0]["title"] == "Erste Frage");
  CHECK(throws([&] { db.save_exchange(id + 100, "x", "y"); }));
  CHECK(db.delete_conversation(id) && db.conversation_messages(id).empty());

  Secrets memory;
  memory.set("k", "v");
  CHECK(memory.get("k") == "v");
  memory.set("k", "");
  CHECK(!memory.has("k"));
  auto dir = std::filesystem::temp_directory_path() / widen("james-test-" + uuid4());
  auto path = dir / L"secrets.bin";
  {
    Secrets file(path);
    file.set("anthropic_api_key", "sk-geheim-12345");
  }
  CHECK(read_file(path).find("sk-geheim-12345") == std::string::npos);
  CHECK(Secrets(path).get("anthropic_api_key") == "sk-geheim-12345");
  write_file_atomic(path, "nicht verschlüsselt");
  CHECK(throws([&] { Secrets broken(path); }));
  CHECK(read_file(path) == "nicht verschlüsselt");
  std::filesystem::remove_all(dir);
}

static void test_history() {
  std::vector<Msg> history{Msg::user("früher"), Msg::assistant("ok"), Msg::user("sende"), Msg::assistant(""),
                           Msg::tool_result("1", "gesendet")};
  CHECK(recover_failed_turn(history, 2));
  CHECK(history.back().content.find("nicht automatisch erneut") != std::string::npos);

  auto assistant = Msg::assistant("");
  assistant.tool_calls = std::vector<ToolCall>{{"a", "send_gmail", json::object()}};
  history = {Msg::user("alt"), Msg::user("sende"), assistant};
  CHECK(recover_failed_turn(history, 1));
  CHECK(history[3].tool_call_id == "a" && history[3].content.find("Status ist unklar") != std::string::npos);

  history = {Msg::user("früher"), Msg::assistant("ok"), Msg::user("erneut")};
  CHECK(!recover_failed_turn(history, 2) && history.size() == 2);

  auto with_call = Msg::assistant("");
  with_call.tool_calls = std::vector<ToolCall>{{"a", "clock", json::object()}};
  history = {Msg::user(std::string(400, 'x')), with_call, Msg::tool_result("a", std::string(400, 'y')), Msg::assistant("fertig"),
             Msg::user("zweite Frage"), Msg::assistant("zweite Antwort"), Msg::user(std::string(900, 'z'))};
  trim_history(history, 10000);
  CHECK(history.size() == 7);
  trim_history(history, 950);
  CHECK(history.size() == 3 && history[0].content == "zweite Frage");
  trim_history(history, 10);
  CHECK(history.size() == 1);

  auto clipped = clip("ääääää", 5);
  CHECK(starts_with(clipped, "ää\n") && clipped.find("[Ergebnis gekürzt]") != std::string::npos);
  CHECK(parse_arguments("") == json::object() && parse_arguments("{bad") == json("{bad"));
}

static void test_confirmations() {
  PendingConfirmations pending;
  std::vector<std::string> ids;
  Emitter emit = [&](const json& e) {
    if (e["type"] == "confirm") {
      auto id = e["id"].get<std::string>();
      ids.push_back(id);
      pending.resolve(id, true);
      CHECK(throws([&] { pending.resolve(id, true); }));
    }
  };
  CHECK(pending.ask("a", "b", emit, std::chrono::seconds(1)));
  CHECK(pending.ask("a", "b", emit, std::chrono::seconds(1)));
  CHECK(ids.size() == 2 && ids[0] != ids[1] && pending.open_count() == 0);
  Log log;
  CHECK(!pending.ask("a", "b", log.emitter(), std::chrono::milliseconds(5)));
  CHECK(log.has("confirm_resolved"));
  Emitter deny = [&](const json& e) {
    if (e["type"] == "confirm") pending.deny_all();
  };
  CHECK(!pending.ask("a", "b", deny, std::chrono::seconds(60)));
}

static void test_turns() {
  auto registry = Registry::standard();
  Db db;
  Secrets secrets;
  ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
  Confirmer yes = [](const std::string&, const std::string&) { return true; };

  // Werkzeug, dann Text.
  auto provider = std::make_shared<FakeProvider>();
  provider->body = [](const Turn& turn, const Sink& sink) {
    bool saw_tool = false;
    for (auto& m : turn.messages) saw_tool = saw_tool || m.role == "tool";
    sink(saw_tool ? text("Es ist soweit.") : call("c1", "clock"));
    sink(done());
  };
  Log log;
  std::vector<Msg> history{Msg::user("Wie spät ist es?")};
  run_turn(provider, registry, ctx, log.emitter(), yes, "", history, 1);
  CHECK(log.has("panel", "kind", "clock") && log.has("activity", "status", "done") && log.has("assistant_done") && log.has("speak"));
  CHECK(history.back().content == "Es ist soweit.");

  // Leere Antwort ist ein Fehler.
  auto silent = std::make_shared<FakeProvider>();
  silent->body = [](const Turn&, const Sink& sink) { sink(done()); };
  history = {Msg::user("Hallo")};
  CHECK(throws([&] { run_turn(silent, registry, ctx, log.emitter(), yes, "", history, 1); }));

  // Überlastung wird wiederholt, solange nichts angekommen ist.
  auto flaky = std::make_shared<FakeProvider>();
  flaky->body = [&](const Turn&, const Sink& sink) {
    if (flaky->calls < 3) throw Error("Test (503 ): überlastet");
    sink(text("Da bin ich."));
    sink(done());
  };
  history = {Msg::user("Hallo")};
  run_turn(flaky, registry, ctx, log.emitter(), yes, "", history, 1);
  CHECK(flaky->calls == 3 && history.back().content == "Da bin ich.");
  CHECK(!is_transient(Error("OpenAI (401 ): x")) && !is_transient(Error("OpenAI (429 ): x")));

  // Abgelehnte Freigabe: Werkzeug läuft nicht, zweiter Aufruf wird nicht mehr gefragt.
  auto notes = std::make_shared<FakeProvider>();
  notes->body = [](const Turn& turn, const Sink& sink) {
    int tools = 0;
    for (auto& m : turn.messages) tools += m.role == "tool";
    if (tools == 0) sink(call("n1", "add_note", {{"text", "Milch"}}));
    else if (tools == 1) sink(call("n2", "add_note", {{"text", "Brot"}}));
    else sink(text("Gut."));
    sink(done());
  };
  int asked = 0;
  Confirmer no = [&](const std::string&, const std::string&) {
    ++asked;
    return false;
  };
  history = {Msg::user("Notiere Milch")};
  run_turn(notes, registry, ctx, log.emitter(), no, "", history, 1);
  CHECK(asked == 1 && db.list_notes().empty());

  // Gesperrtes Werkzeug und unbekannte Felder werden abgelehnt.
  auto blocked = std::make_shared<FakeProvider>();
  blocked->body = [](const Turn& turn, const Sink& sink) {
    if (turn.messages.back().role == "tool") sink(text("ok"));
    else sink(call("w1", "get_weather", {{"city", "Wien"}, {"evil", 1}}));
    sink(done());
  };
  history = {Msg::user("Wetter")};
  Log blocked_log;
  run_turn(blocked, registry, ctx, blocked_log.emitter(), yes, "", history, 1);
  CHECK(blocked_log.has("activity", "status", "denied"));

  // Wiederverwendete Kennung wird abgelehnt.
  auto replay = std::make_shared<FakeProvider>();
  replay->body = [](const Turn&, const Sink& sink) {
    sink(call("same", "clock"));
    sink(done());
  };
  auto old = Msg::assistant("");
  old.tool_calls = std::vector<ToolCall>{{"same", "clock", json::object()}};
  history = {Msg::user("a"), old, Msg::tool_result("same", "x"), Msg::assistant("y"), Msg::user("b")};
  CHECK(throws([&] { run_turn(replay, registry, ctx, log.emitter(), yes, "", history, 1); }));

  // Stopp beendet das Warten auf das Modell sofort.
  auto never = std::make_shared<FakeProvider>();
  never->body = [](const Turn&, const Sink&) { std::this_thread::sleep_for(std::chrono::seconds(3)); };
  std::atomic<bool> cancel{false};
  std::thread stopper([&] {
    std::this_thread::sleep_for(std::chrono::milliseconds(50));
    cancel = true;
  });
  history = {Msg::user("Hallo")};
  auto start = std::chrono::steady_clock::now();
  bool cancelled = false;
  try {
    run_turn(never, registry, ctx, log.emitter(), yes, "", history, 1, &cancel);
  } catch (const Cancelled&) {
    cancelled = true;
  }
  stopper.join();
  CHECK(cancelled && std::chrono::steady_clock::now() - start < std::chrono::seconds(2));
}

static void test_tools() {
  auto registry = Registry::standard();
  Db db;
  Secrets secrets;
  ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
  auto calc = registry.get("calc");
  CHECK(calc && calc->run({{"expr", "(3+4)*2"}}, ctx).summary == "(3+4)*2 = 14");
  CHECK(throws([&] { calc->run({{"expr", "1/0"}}, ctx); }));
  auto remember = registry.get("remember");
  CHECK(remember->confirm);
  remember->run({{"fact", "  Trinkt Kaffee\n schwarz "}}, ctx);
  CHECK(db.list_memory().size() == 1 && db.list_memory()[0].second == "Trinkt Kaffee schwarz");
  CHECK(remember->run({{"fact", "trinkt kaffee schwarz"}}, ctx).summary == "Das ist bereits gespeichert.");
  CHECK(throws([&] { remember->run({{"fact", std::string(401, 'a')}}, ctx); }));
  CHECK(weather_text(95) == "Gewitter" && weather_icon(61) == "🌧️");
  CHECK(!registry.get("gibt_es_nicht") && !registry.get("get_weather")->confirm);
  auto prompt = memory_prompt({{1, "Heißt Fabio"}, {4, "Arbeitet an James"}});
  CHECK(prompt.find("- [1] Heißt Fabio\n- [4] Arbeitet an James") != std::string::npos);
  CHECK(memory_prompt({}).find("Noch ist nichts gespeichert.") != std::string::npos);
}

static void test_app() {
  Log log;
  App app({}, log.emitter());
  auto boot = app.invoke("get_bootstrap", json::object());
  CHECK(boot["settings"]["provider"] == "lmstudio" && boot["native"] == true);
  CHECK(throws([&] { app.invoke("set_secret", {{"key", "evil"}, {"value", "x"}}); }));
  CHECK(app.invoke("set_secret", {{"key", "openai_api_key"}, {"value", " sk-1 "}}) == true);
  auto settings = app.settings();
  settings["city"] = "Graz";
  app.invoke("save_settings", {{"settings", settings}});
  CHECK(app.settings()["city"] == "Graz" && log.has("settings_changed"));
  settings["provider"] = "unbekannt";
  CHECK(throws([&] { app.invoke("save_settings", {{"settings", settings}}); }));
  CHECK(throws([&] { app.invoke("open_url", {{"url", "file:///C:/"}}); }));
  CHECK(throws([&] { app.invoke("gibt_es_nicht", json::object()); }));
  CHECK(app.invoke("list_conversations", json::object()).empty());
}

int main() {
  SetConsoleOutputCP(65001);
  test_text_helpers();
  test_calc();
  test_html();
  test_settings_and_security();
  test_local_llm();
  test_db_and_secrets();
  test_history();
  test_confirmations();
  test_turns();
  test_tools();
  test_app();
  std::printf("%d bestanden, %d fehlgeschlagen\n", g_passed, g_failed);
  return g_failed ? 1 : 0;
}
