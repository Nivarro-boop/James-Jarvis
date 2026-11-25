// Tests für den C++-Kern ohne Fenster und ohne Netz.
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <bcrypt.h>
#include <sqlite3.h>

#include <cmath>
#include <cstdio>
#include <functional>
#include <mutex>
#include <string>
#include <iostream>
#include <thread>
#include <vector>

#include "agent.hpp"
#include "app.hpp"
#include "autopilot.hpp"
#include "business.hpp"
#include "calc.hpp"
#include "chatgpt.hpp"
#include "db.hpp"
#include "google.hpp"
#include "gumroad.hpp"
#include "gpu.hpp"
#include "html.hpp"
#include "http.hpp"
#include "learn.hpp"
#include "learning.hpp"
#include "local_llm.hpp"
#include "mcp.hpp"
#include "money_engine.hpp"
#include "oauth.hpp"
#include "ocr.hpp"
#include "providers.hpp"
#include "secrets.hpp"
#include "security.hpp"
#include "settings.hpp"
#include "speech.hpp"
#include "system_tools.hpp"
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
  // Webseiten im Hintergrund lesen: nie das eigene Netz.
  for (auto ip : {"127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.1.1", "100.64.0.1", "0.0.0.0", "::1", "fe80::1",
                  "fd00::1", "::ffff:192.168.0.1", "[::1]"})
    CHECK(is_blocked_ip(ip) == true);
  CHECK(is_blocked_ip("8.8.8.8") == false && is_blocked_ip("2606:4700::1111") == false && !is_blocked_ip("example.com"));
  CHECK(check_fetch_url(" https://de.wikipedia.org/wiki/Wien ") == "https://de.wikipedia.org/wiki/Wien");
  for (auto bad : {"http://example.com/", "https://user:pw@example.com/", "https://example.com:8443/", "https://localhost/",
                   "https://192.168.0.10/", "https://drucker.local/", "https://intranet/", "file:///C:/"})
    CHECK(throws([&] { check_fetch_url(bad); }));
  CHECK(resolve_url("https://a.example/x/y?z=1", "/neu") == "https://a.example/neu");
  CHECK(resolve_url("https://a.example/x/y?z=1", "weiter") == "https://a.example/x/weiter");
  CHECK(resolve_url("https://a.example/x/y", "//b.example/p") == "https://b.example/p");
  CHECK(resolve_url("https://a.example/x", "https://c.example/") == "https://c.example/");
  CHECK(url_host("https://De.Example.org/a") == "de.example.org");
  CHECK(page_title("<html><TITLE> Hallo &amp;\n Welt </title>") == "Hallo & Welt" && !page_title("<p>x</p>"));
  CHECK(clip_chars("äbcdef", 3) == "äbc\n[… gekürzt]" && clip_chars("abc", 3) == "abc");
  CHECK(plain_snippet("Die <span class=\"searchmatch\">Donau</span> ist &quot;lang&quot; &amp; breit ") ==
        "Die Donau ist \"lang\" & breit");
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
  bad["tool_permissions"]["admin"] = true;
  CHECK(throws([&] { validate_settings(bad); }));
  bad = s;
  bad["tool_permissions"]["shell"] = true;
  CHECK(!throws([&] { validate_settings(bad); }));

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

  // Download-Fortschritt von Ollama: erst ab einer großen Datei, nie rückwärts, 100 % erst bei Erfolg.
  PullProgress pull;
  const double mb = 1024.0 * 1024;
  auto layer = [&](const char* digest, double done, double total) {
    return json{{"status", "pulling"}, {"digest", digest}, {"completed", done}, {"total", total}}.dump();
  };
  CHECK(!pull.line(R"({"status":"pulling manifest"})"));
  CHECK(!pull.line(layer("klein", 10, 13)));
  auto quarter = pull.line(layer("modell", 500 * mb, 2000 * mb));
  CHECK(quarter && std::abs(*quarter - 500.0 / 2000) < 0.01);
  auto later = pull.line(layer("zweites", 0, 2000 * mb));
  CHECK(later && *later == *quarter);
  auto full = pull.line(layer("modell", 2000 * mb, 2000 * mb));
  CHECK(full && *full > 0.49 && *full < 1.0 && !pull.succeeded());
  CHECK(!pull.line("kaputt"));
  CHECK(pull.line(R"({"status":"success"})") == 1.0 && pull.succeeded());
  PullProgress failed;
  CHECK(throws([&] { failed.line(R"({"error":"pull model manifest: file does not exist"})"); }));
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

static json job(const char* title, long long seconds, long long payout, long long cost) {
  return {{"title", title}, {"seconds", seconds}, {"payout_cents", payout}, {"cost_cents", cost}};
}

static void test_business() {
  for (auto [budget, net, count] : {std::tuple{7200, 13000, 2}, std::tuple{6600, 10000, 1}}) {
    auto plan = plan_paid_work({{"budget_seconds", budget}, {"currency", "EUR"},
                                {"jobs", {job("Layout", 5400, 10000, 0), job("Text", 3900, 7000, 0), job("Grafik", 3300, 6000, 0)}}});
    CHECK(plan["net_cents"] == net && plan["chosen"].size() == static_cast<size_t>(count));
  }
  auto best = plan_paid_work({{"budget_seconds", 60}, {"currency", "EUR"},
                              {"jobs", {job("A", 35, 3000, 200), job("B", 30, 2400, 100), job("C", 30, 2000, 0), job("D", 61, 10000, 0)}}});
  CHECK(best["net_cents"] == 4300 && best["chosen"][0]["title"] == "B" && best["chosen"][1]["title"] == "C" && best["remaining_seconds"] == 0);
  auto plan = [](long long budget) {
    return plan_paid_work({{"budget_seconds", budget}, {"currency", "USD"},
                           {"jobs", {job("Lang", 60, 100, 0), job("Kurz", 45, 100, 0), job("Verlust", 1, 20, 21)}}});
  };
  CHECK(plan(60)["chosen"][0]["title"] == "Kurz" && plan(40)["chosen"].empty() && plan(40)["remaining_seconds"] == 40);
  CHECK(throws([] { plan_paid_work({{"budget_seconds", 0}, {"currency", "EUR"}, {"jobs", json::array({job("A", 1, 1, 0)})}}); }));
  CHECK(throws([] { plan_paid_work({{"budget_seconds", 10}, {"currency", "JPY"}, {"jobs", json::array({job("A", 1, 1, 0)})}}); }));

  auto offers = paid_offers(json::parse(R"({"items":[
    {"title":"Version 3: documentation","labels":[{"name":"reward: 250 EUR"}],"html_url":"https://github.com/a/b/issues/1"},
    {"title":"Version 3 costs $ someday","html_url":"https://github.com/a/b/issues/2"},
    {"title":"$400","html_url":"https://example.com/job"},
    {"title":"$100","html_url":"https://github.com/a/b/issues/1"}]})"));
  CHECK(offers.size() == 1 && offers[0].reward == "250 EUR");
  offers = paid_offers(json::parse(R"({"items":[
    {"title":"Explain a $500 billing example","labels":[{"name":"bounty: €125"}],"html_url":"https://github.com/a/b/issues/1"},
    {"title":"$50","labels":[{"name":"Bounty Withdrawn"}],"html_url":"https://github.com/a/b/issues/2"},
    {"title":"$100","html_url":"https://github.com/login"}]})"));
  CHECK(offers.size() == 1 && offers[0].reward == "€125");

  for (auto [text, seconds] : {std::pair{"für sechs stunden", 21600LL}, {"1,5 tage", 129600LL}, {"zwei wochen", 1209600LL},
                               {"eine halbe stunde", 1800LL}, {"45 sekunden", 45LL}, {"1h30min", 5400LL}, {"2 stunden und 15 minuten", 8100LL}})
    CHECK(spoken_duration(text) == seconds);
  CHECK(!spoken_duration("-5 minuten") && !spoken_duration("minus fünf minuten") && !spoken_duration("hallo"));

  Db db;
  for (auto bad : {std::optional<long long>{}, std::optional<long long>{-1}, std::optional<long long>{0},
                   std::optional<long long>{std::numeric_limits<long long>::max()}})
    CHECK(throws([&] { db.research_command("start", bad, 10000, true); }));
  CHECK(throws([&] { db.research_command("start", 60, 10000, false); }));
  CHECK(db.research_command("start", 45, 10000, true)["deadline"] == 10045);
  CHECK(db.research_command("start", 1800, 10001, true)["deadline"] == 10045);
  auto old = db.due_research(10000)->first;
  db.research_command("stop", std::nullopt, 10000, false);
  auto restarted = db.research_command("start", 7200, 10000, true);
  auto [fresh, end] = *db.due_research(10000);
  CHECK(restarted["generation"] == fresh && old != fresh);
  db.finish_research(old, 10001, std::nullopt, "veraltet");
  CHECK((db.due_research(10001) == std::pair{fresh, end}));
  db.finish_research(fresh, 10001, json::parse(R"([{"title":"Test","url":"https://github.com/a/b/issues/1","reward":"€200"}])"), "");
  CHECK(!db.due_research(10900) && db.due_research(10901));
  db.finish_research(fresh, 10901, std::nullopt, "Netzwerkfehler");
  auto paused = db.research_command("status", std::nullopt, 10902, false);
  CHECK(paused["state"] == "paused" && paused["hits"][0]["reward"] == "€200");
  CHECK(!db.due_research(end) && db.research_command("status", std::nullopt, end, true)["state"] == "finished");
  CHECK(research_summary(paused).find("€200 · Test") != std::string::npos);
  CHECK(research_summary({{"state", "idle"}}) == "Bisher kein Rechercheauftrag.");
  // Fehlende Felder dürfen nicht abstürzen.
  CHECK(research_summary({{"state", "running"}}).ends_with("Bisher keine abgeschlossene Abfrage."));

  // Feste Sprachbefehle und Demo-Modus.
  CHECK(direct_command("Hey James, wie läuft die Auftragssuche?") && direct_command("Zahl mein Geld aus.") &&
        direct_command("verdiene in den nächsten 2 stunden so viel geld wie möglich") && !direct_command("Wie spät ist es?"));
  auto tools = Registry::standard().specs_for(default_permissions());
  std::string system;
  auto run = [&](const std::shared_ptr<Provider>& provider, const std::vector<Msg>& messages) {
    std::vector<Chunk> out;
    provider->run(Turn{system, messages, tools}, [&](Chunk c) { out.push_back(std::move(c)); });
    return out;
  };
  auto direct = run(direct_command("Stoppe die Auftragssuche"), {Msg::user("Stoppe die Auftragssuche")});
  CHECK(direct[0].kind == Chunk::Kind::Call && direct[0].call.name == "earning_research" && direct[0].call.arguments["action"] == "stop");
  auto demo = demo_provider();
  auto ask = run(demo, {Msg::user("Verdiene so viel Geld wie möglich")});
  CHECK(ask[0].kind == Chunk::Kind::Text && ask[0].text.starts_with("Wie lange soll ich"));
  auto start = run(demo, {Msg::user("Verdiene so viel Geld wie möglich"), Msg::assistant(ask[0].text), Msg::user("1h30min")});
  CHECK(start[0].kind == Chunk::Kind::Call && start[0].call.arguments["duration_seconds"] == 5400);
  auto payout = run(demo, {Msg::user("Zahl mein Geld aus")});
  CHECK(payout[0].kind == Chunk::Kind::Call && payout[0].call.name == "payout_options");
  auto remember = run(demo, {Msg::user("Merk dir, dass ich Tee mag")});
  CHECK(remember[0].call.name == "remember" && remember[0].call.arguments["fact"] == "ich tee mag");

  // Werkzeuge über die Registrierung, mit Listenprüfung im Schema.
  auto registry = Registry::standard();
  auto planner = registry.get("plan_paid_work");
  json args = {{"budget_seconds", 60}, {"currency", "EUR"}, {"jobs", json::array({job("A", 30, 100, 0)})}};
  validate_arguments(args, planner->parameters);
  json too_many = args;
  for (int i = 0; i < 16; ++i) too_many["jobs"].push_back(job("B", 1, 1, 0));
  CHECK(throws([&] { validate_arguments(too_many, planner->parameters); }));
  CHECK(throws([&] { validate_arguments({{"budget_seconds", 1}, {"currency", "EUR"}, {"jobs", json::array({{{"title", "x"}}})}}, planner->parameters); }));
  Secrets secrets;
  ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
  CHECK(registry.get("payout_options")->run(json::object(), ctx).panel->kind == "payout_options");
  CHECK(planner->run(args, ctx).panel->data["net_cents"] == 100);
}

/// Signiert wie ein Anmeldeserver: neues RSA-Schlüsselpaar, JWT mit RS256.
struct TestSigner {
  BCRYPT_ALG_HANDLE alg = nullptr;
  BCRYPT_KEY_HANDLE key = nullptr;
  std::string n, e;
  TestSigner() {
    BCryptOpenAlgorithmProvider(&alg, BCRYPT_RSA_ALGORITHM, nullptr, 0);
    BCryptGenerateKeyPair(alg, &key, 2048, 0);
    BCryptFinalizeKeyPair(key, 0);
    ULONG size = 0;
    BCryptExportKey(key, nullptr, BCRYPT_RSAPUBLIC_BLOB, nullptr, 0, &size, 0);
    std::string blob(size, '\0');
    BCryptExportKey(key, nullptr, BCRYPT_RSAPUBLIC_BLOB, reinterpret_cast<PUCHAR>(blob.data()), size, &size, 0);
    auto* header = reinterpret_cast<BCRYPT_RSAKEY_BLOB*>(blob.data());
    e = blob.substr(sizeof(BCRYPT_RSAKEY_BLOB), header->cbPublicExp);
    n = blob.substr(sizeof(BCRYPT_RSAKEY_BLOB) + header->cbPublicExp, header->cbModulus);
  }
  ~TestSigner() {
    BCryptDestroyKey(key);
    BCryptCloseAlgorithmProvider(alg, 0);
  }
  std::string sign(const std::string& message) {
    auto digest = sha256(message);
    BCRYPT_PKCS1_PADDING_INFO padding{BCRYPT_SHA256_ALGORITHM};
    ULONG size = 0;
    BCryptSignHash(key, &padding, reinterpret_cast<PUCHAR>(digest.data()), 32, nullptr, 0, &size, BCRYPT_PAD_PKCS1);
    std::string signature(size, '\0');
    BCryptSignHash(key, &padding, reinterpret_cast<PUCHAR>(digest.data()), 32, reinterpret_cast<PUCHAR>(signature.data()), size, &size,
                   BCRYPT_PAD_PKCS1);
    return signature;
  }
  std::string jwt(const json& claims, const std::string& kid = "k1") {
    auto signed_part = base64url_encode(json{{"alg", "RS256"}, {"kid", kid}}.dump()) + "." + base64url_encode(claims.dump());
    return signed_part + "." + base64url_encode(sign(signed_part));
  }
  json jwks() { return {{"keys", {{{"kid", "k1"}, {"kty", "RSA"}, {"alg", "RS256"}, {"n", base64url_encode(n)}, {"e", base64url_encode(e)}}}}}; }
};

static void test_oauth_and_chatgpt() {
  CHECK(base64url_encode("\xfb\xff") == "-_8" && base64url_decode("-_8") == "\xfb\xff" && !base64url_decode("a+b=") && !base64url_decode("a"));
  CHECK(base64url_encode(sha256("abc")) == "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0");
  CHECK(random_token().size() == 43 && random_token() != random_token());
  CHECK(form_body({{"a b", "c&d"}, {"e", "f"}}) == "a%20b=c%26d&e=f");

  auto params = parse_callback("GET /auth/callback?state=abc&code=hello%2Bworld HTTP/1.1", "/auth/callback", "abc");
  CHECK(params && (*params)["code"] == "hello+world");
  CHECK(!parse_callback("GET /auth/callback?state=abc&code=x HTTP/1.1", "/wrong", "abc"));
  CHECK(!parse_callback("GET /auth/callback?state=abc&code=x HTTP/1.1", "/auth/callback", "wrong"));
  CHECK(!parse_callback("GET /auth/callback?state=abc&state=abc&code=x HTTP/1.1", "/auth/callback", "abc"));
  CHECK(!parse_callback("GET /auth/callback?state=abc&code=x&error=denied HTTP/1.1", "/auth/callback", "abc"));
  CHECK(!parse_callback("POST /auth/callback?state=abc HTTP/1.1", "/auth/callback", "abc"));
  CHECK(!parse_callback("GET //evil/auth/callback?state=abc HTTP/1.1", "/auth/callback", "abc"));

  // Rückruf-Server mit echtem Socket: liest den ganzen Kopf und antwortet vollständig.
  CallbackServer server;
  std::string browser_reply;
  std::thread browser([&] {
    SOCKET client = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    sockaddr_in address{};
    address.sin_family = AF_INET;
    address.sin_port = htons(static_cast<u_short>(server.port()));
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    connect(client, reinterpret_cast<sockaddr*>(&address), sizeof address);
    auto bad = std::string("GET /cb?state=falsch HTTP/1.1\r\n\r\n");
    send(client, bad.data(), static_cast<int>(bad.size()), 0);
    char buffer[4096];
    while (recv(client, buffer, sizeof buffer, 0) > 0) {
    }
    closesocket(client);
    client = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    connect(client, reinterpret_cast<sockaddr*>(&address), sizeof address);
    auto request = "GET /cb?state=s&code=c HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: " + std::string(6000, 'x') + "\r\n\r\n";
    send(client, request.data(), static_cast<int>(request.size()), 0);
    for (int n; (n = recv(client, buffer, sizeof buffer, 0)) > 0;) browser_reply.append(buffer, static_cast<size_t>(n));
    closesocket(client);
  });
  auto received = server.wait("/cb", "s", std::chrono::seconds(10));
  browser.join();
  CHECK(received["code"] == "c" && browser_reply.starts_with("HTTP/1.1 200 OK\r\n") && browser_reply.ends_with("zurückkehren."));

  // ID-Token: Signatur, Aussteller, Empfänger, Nonce und Ablauf.
  TestSigner signer;
  CHECK(rsa_sha256_verify(signer.n, signer.e, "hallo", signer.sign("hallo")) && !rsa_sha256_verify(signer.n, signer.e, "hallo!", signer.sign("hallo")));
  json claims = {{"iss", "https://auth.openai.com"}, {"aud", "client"}, {"nonce", "n1"}, {"exp", 2000}, {"sub", "user"}, {"email", "a@b.c"}};
  CHECK(verify_id_token(signer.jwt(claims), signer.jwks(), "client", "n1", 1000)["email"] == "a@b.c");
  CHECK(throws([&] { verify_id_token(signer.jwt(claims), signer.jwks(), "client", "n1", 2000); }));
  CHECK(throws([&] { verify_id_token(signer.jwt(claims), signer.jwks(), "anderer", "n1", 1000); }));
  CHECK(throws([&] { verify_id_token(signer.jwt(claims), signer.jwks(), "client", "n2", 1000); }));
  CHECK(throws([&] { verify_id_token(signer.jwt(claims, "k2"), signer.jwks(), "client", "n1", 1000); }));
  auto multi = claims;
  multi["aud"] = {"client", "other"};
  CHECK(throws([&] { verify_id_token(signer.jwt(multi), signer.jwks(), "client", "n1", 1000); }));
  multi["azp"] = "client";
  CHECK(verify_id_token(signer.jwt(multi), signer.jwks(), "client", "n1", 1000)["sub"] == "user");
  auto forged = signer.jwt(claims);
  forged[forged.find('.') + 2] ^= 1;
  CHECK(throws([&] { verify_id_token(forged, signer.jwks(), "client", "n1", 1000); }));

  auto assistant = Msg::assistant("Checking");
  assistant.provider_data = json::parse(
      R"([{"type":"reasoning","id":"rs_1","encrypted_content":"opaque"},{"type":"function_call","namespace":"jarvis","name":"clock","call_id":"call_1","arguments":"{}"}])");
  auto items = chatgpt_input({Msg::user("Wie spät?"), assistant, Msg::tool_result("call_1", "12:00")});
  CHECK(items.size() == 4 && items[1]["encrypted_content"] == "opaque" && items[3]["call_id"] == "call_1" && items[3]["output"] == "12:00");
  Secrets secrets;
  CHECK(throws([&] { chatgpt_access_token(secrets); }));
}

static void test_google() {
  CHECK(parse_rfc3339("1970-01-01T01:00:00+01:00") == 0 && parse_rfc3339("2000-03-01T00:00:00Z") == 951868800LL);
  CHECK(parse_rfc3339("2026-11-20T08:00:00Z") == parse_rfc3339("2026-11-20T09:00:00+01:00"));
  CHECK(parse_rfc3339("2026-11-20T08:00:00.250Z") == parse_rfc3339("2026-11-20T08:00:00Z"));
  for (auto bad : {"2026-11-20 08:00", "2026-11-20T08:00:00", "2026-02-30T08:00:00Z", "2026-11-20T25:00:00Z", "gestern"})
    CHECK(!parse_rfc3339(bad));
  std::string original;
  for (int i = 0; i < 12; ++i) original += "Angebot für 🦊 und Grüße — ";
  auto encoded = encode_mail_subject(original);
  std::string decoded;
  bool short_words = true;
  for (size_t start = 0; start < encoded.size();) {
    auto end = encoded.find("\r\n ", start);
    if (end == std::string::npos) end = encoded.size();
    auto word = encoded.substr(start, end - start);
    short_words = short_words && word.size() <= 75 && word.starts_with("=?UTF-8?B?") && word.ends_with("?=");
    decoded += base64_decode(word.substr(10, word.size() - 12)).value_or("?");
    start = end + 3;
  }
  CHECK(short_words && decoded == original);
  CHECK(valid_mail_address("anna.muster+james@example.at"));
  for (auto bad : {"", "a@b@c", "@example.at", "anna@", "anna müller@x.at", "a,b@x.at"}) CHECK(!valid_mail_address(bad));
  CHECK(drive_query("Rechnung") == "(name contains 'Rechnung' or fullText contains 'Rechnung') and trashed = false");
  CHECK(drive_query("x' or name contains 'y").find("x\\' or name contains \\'y") != std::string::npos);
  CHECK(drive_query("a\\b").find("a\\\\b") != std::string::npos);
  CHECK(valid_drive_id("1AbC-def_GHI234567890") && !valid_drive_id("kurz") && !valid_drive_id("../../etc/passwd") &&
        !valid_drive_id(std::string(101, 'a')));
  auto permissions = default_permissions();
  CHECK(tool_allowed(permissions, "drive_read") && !tool_allowed(permissions, "send_gmail") && tool_allowed(permissions, "mcp_notion_search"));
  permissions["google_read"] = false;
  CHECK(!tool_allowed(permissions, "search_gmail"));
  auto registry = Registry::standard();
  for (auto name : {"search_gmail", "list_calendar_events", "send_gmail", "create_calendar_event", "drive_search", "drive_read",
                    "tasks_list", "tasks_add", "contacts_search"})
    CHECK(registry.get(name) && registry.get(name)->confirm);
  Db db;
  Secrets secrets;
  ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
  CHECK(throws([&] { registry.get("tasks_list")->run(json::object(), ctx); }));
  CHECK(throws([&] { registry.get("send_gmail")->run({{"to", "a@b@c"}, {"subject", "x"}, {"body", "y"}}, ctx); }));
}

/// Kleiner MCP-Server für den Test: `james_tests --mcp-server` spricht JSON-Zeilen über stdin/stdout.
static int mcp_test_server() {
  std::string line;
  while (std::getline(std::cin, line)) {
    auto message = json::parse(line, nullptr, false);
    if (!message.is_object() || !message.contains("id")) continue;
    auto method = message.value("method", "");
    json result;
    if (method == "initialize") {
      result = {{"protocolVersion", kMcpProtocol}, {"capabilities", {{"tools", json::object()}}}, {"serverInfo", {{"name", "Test"}}}};
    } else if (method == "tools/list") {
      result = {{"tools",
                 {{{"name", "echo"}, {"description", "Gibt Text zurück"},
                   {"inputSchema", {{"$schema", "x"}, {"type", "object"}, {"properties", {{"text", {{"type", "string"}}}}}}}},
                  {{"name", "kaputt.werkzeug"}, {"description", "Meldet Fehler"}}}}};
    } else if (method == "tools/call") {
      auto params = message["params"];
      if (params.value("name", "") == "echo")
        result = {{"content", {{{"type", "text"}, {"text", "Echo: " + params["arguments"].value("text", "")}}}}};
      else
        result = {{"isError", true}, {"content", {{{"type", "text"}, {"text", "geht nicht"}}}}};
    } else {
      std::cout << json{{"jsonrpc", "2.0"}, {"id", message["id"]}, {"error", {{"code", -32601}, {"message", "unbekannt"}}}}.dump() << "\n" << std::flush;
      continue;
    }
    // Eine Benachrichtigung zwischendurch darf die Antwort nicht stören.
    std::cout << json{{"jsonrpc", "2.0"}, {"method", "notifications/message"}}.dump() << "\n";
    std::cout << json{{"jsonrpc", "2.0"}, {"id", message["id"]}, {"result", result}}.dump() << "\n" << std::flush;
  }
  return 0;
}

static void test_mcp() {
  json good = json::parse(R"([{"id":"notion","name":"Notion","kind":"http","url":"https://mcp.notion.com/mcp","enabled":true},
                              {"id":"files","name":"Dateien","kind":"stdio","command":"npx","args":["-y","server"]}])");
  validate_connectors(good);
  for (auto bad : {R"([{"id":"Gross","name":"x","command":"a"}])", R"([{"id":"a","name":"","command":"a"}])",
                   R"([{"id":"a","name":"x","kind":"http","url":"http://example.com/mcp"}])", R"([{"id":"a","name":"x","kind":"ftp"}])",
                   R"([{"id":"a","name":"x","command":"a","evil":1}])", R"([{"id":"a","name":"x","command":"a"},{"id":"a","name":"y","command":"b"}])"})
    CHECK(throws([&] { validate_connectors(json::parse(bad)); }));
  validate_connectors(json::parse(R"([{"id":"lokal","name":"Lokal","kind":"http","url":"http://127.0.0.1:8080/mcp"}])"));
  CHECK(connector_token_key("notion") == "connector_notion_token" && connector_token_owner("connector_notion_token") == "notion" &&
        connector_token_owner("openai_api_key").empty() && connector_token_owner("connector_Böse_token").empty());
  CHECK(exposed_tool_name("notion", "search pages!") == "mcp_notion_search_pages_" && exposed_tool_name("a", std::string(100, 'x')).size() == 64);
  auto schema = clean_tool_schema({{"$schema", "x"}, {"type", "array"}});
  CHECK(schema == json({{"type", "object"}, {"properties", json::object()}}));
  CHECK(mcp_call_text(json::parse(R"({"content":[{"type":"text","text":"A"},{"type":"image"},{"type":"resource","resource":{"text":"B"}}]})")) ==
        "A\n[image-Inhalt nicht dargestellt]\nB");
  CHECK(mcp_call_text(json::parse(R"({"structuredContent":{"x":1}})")) == R"({"x":1})");
  CHECK(throws([] { mcp_call_text(json::parse(R"({"isError":true,"content":[]})")); }));
  auto reply = mcp_event_reply("event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":1}\r\n\r\ndata: {\"jsonrpc\":\"2.0\",\r\ndata: \"id\":2}\r\n\r\n", 2);
  CHECK(reply && (*reply)["id"] == 2 && !mcp_event_reply("data: {}\n\n", 3));

  // Echter Ablauf mit einem lokalen Programm.
  wchar_t self[MAX_PATH];
  GetModuleFileNameW(nullptr, self, MAX_PATH);
  json local = {{"id", "test"}, {"name", "Test"}, {"kind", "stdio"}, {"command", narrow(self)}, {"args", {"--mcp-server"}}, {"enabled", true}};
  auto hub = std::make_shared<McpHub>();
  CHECK((hub->check(local, std::nullopt) == std::vector<std::string>{"echo", "kaputt.werkzeug"}));
  Secrets secrets;
  auto status = hub->refresh(json::array({local}), secrets);
  CHECK(status.size() == 1 && status[0]["ok"] == true && status[0]["tools"].size() == 2);
  auto registry = Registry::standard().with_connectors(hub);
  auto echo = registry.get("mcp_test_echo");
  CHECK(echo && echo->confirm && !echo->parameters.contains("$schema"));
  Db db;
  ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
  CHECK(echo && echo->run({{"text", "Hallo"}}, ctx).summary.ends_with("Echo: Hallo"));
  CHECK(throws([&] { registry.get("mcp_test_kaputt_werkzeug")->run(json::object(), ctx); }));
  auto permissions = default_permissions();
  CHECK(std::ranges::any_of(registry.specs_for(permissions), [](const ToolSpec& s) { return s.name == "mcp_test_echo"; }));
  permissions["connectors"] = false;
  CHECK(!std::ranges::any_of(registry.specs_for(permissions), [](const ToolSpec& s) { return s.name.starts_with("mcp_"); }));
  CHECK(hub->refresh(json::array(), secrets).empty() && !registry.get("mcp_test_echo"));
  json missing = {{"id", "weg"}, {"name", "Weg"}, {"command", "gibt-es-nicht-xyz"}};
  CHECK(hub->refresh(json::array({missing}), secrets)[0]["ok"] == false);
}

/// Winziger HTTP-Server für einen Aufruf: liest die Anfrage und schickt die Antwort in Stücken mit Pausen.
struct OneShotServer {
  SOCKET listener = INVALID_SOCKET;
  int port = 0;
  std::string request;
  std::thread worker;
  explicit OneShotServer(std::vector<std::string> pieces) {
    WSADATA data;
    WSAStartup(MAKEWORD(2, 2), &data);
    listener = ::socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    sockaddr_in address{};
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int length = sizeof address;
    bind(listener, reinterpret_cast<sockaddr*>(&address), sizeof address);
    listen(listener, 1);
    getsockname(listener, reinterpret_cast<sockaddr*>(&address), &length);
    port = ntohs(address.sin_port);
    worker = std::thread([this, pieces = std::move(pieces)] {
      SOCKET client = accept(listener, nullptr, nullptr);
      if (client == INVALID_SOCKET) return;
      char buffer[4096];
      size_t expected = std::string::npos;
      while (expected == std::string::npos || request.size() < expected) {
        int n = recv(client, buffer, sizeof buffer, 0);
        if (n <= 0) break;
        request.append(buffer, n);
        auto head = request.find("\r\n\r\n");
        if (head != std::string::npos && expected == std::string::npos) {
          auto lower = to_lower_ascii(request.substr(0, head));
          auto at = lower.find("content-length:");
          expected = head + 4 + (at == std::string::npos ? 0 : std::stoul(lower.substr(at + 15)));
        }
      }
      for (auto& piece : pieces) {
        send(client, piece.data(), static_cast<int>(piece.size()), 0);
        std::this_thread::sleep_for(std::chrono::milliseconds(30));
      }
      shutdown(client, SD_SEND);
      closesocket(client);
    });
  }
  ~OneShotServer() {
    if (worker.joinable()) worker.join();
    closesocket(listener);
  }
};

static void test_streaming() {
  std::vector<std::string> events;
  SseParser parser([&](const std::string& e) { events.push_back(e); });
  for (auto piece : {"data: a\n\nda", "ta: b\r\ndata: c\r", "\n\r\n: kommentar\n\ndata: letzt", "es"}) parser.feed(piece);
  parser.finish();
  CHECK((events == std::vector<std::string>{"a", "b\nc", "letztes"}));

  auto filtered = [](std::vector<std::string> pieces) {
    std::string out;
    ThinkFilter filter([&](const std::string& t) { out += t; });
    for (auto& piece : pieces) filter.feed(piece);
    filter.finish();
    return out;
  };
  CHECK(filtered({"  <thi", "nk>geheim</th", "ink>\n\nHal", "lo <", "b>!"}) == "Hallo <b>!");
  CHECK(filtered({"Plan…</think>", " Hi"}) == "Hi");
  CHECK(filtered({"Antwort <think>abgeschnitten"}) == "Antwort ");
  CHECK(filtered({"Kein Tag, nur <"}) == "Kein Tag, nur <");

  // Ollama-Datenstrom mit Nachdenken, Text in Stücken und einem geteilten Werkzeugaufruf.
  std::string head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
  auto event = [](const json& delta, const json& finish = nullptr) {
    return "data: " + json{{"choices", json::array({{{"index", 0}, {"delta", delta}, {"finish_reason", finish}}})}}.dump() + "\n\n";
  };
  OneShotServer server({head, event({{"content", "<think>hm"}}), event({{"content", "</think>Hal"}}), event({{"content", "lo"}}),
                        event({{"tool_calls", json::array({{{"index", 0}, {"id", "c1"}, {"function", {{"name", "calc"}, {"arguments", "{\"expr"}}}}})}}),
                        event({{"tool_calls", json::array({{{"index", 0}, {"function", {{"arguments", "ession\":\"1+1\"}"}}}}})}}),
                        event(json::object(), "tool_calls") + "data: [DONE]\n\n"});
  OpenAiProvider local("qwen", std::nullopt, "ollama", server.port);
  std::string system = "S";
  std::vector<Msg> history{{"user", "Hallo"}};
  std::vector<ToolSpec> specs;
  std::vector<std::string> texts;
  std::vector<ToolCall> calls;
  bool done = false;
  local.run({system, history, specs}, [&](Chunk c) {
    if (c.kind == Chunk::Kind::Text) texts.push_back(c.text);
    if (c.kind == Chunk::Kind::Call) calls.push_back(c.call);
    if (c.kind == Chunk::Kind::Done) done = true;
  });
  std::string joined;
  for (auto& t : texts) joined += t;
  CHECK(joined == "Hallo" && texts.size() >= 2);
  CHECK(calls.size() == 1 && calls[0].id == "c1" && calls[0].name == "calc" && calls[0].arguments == json({{"expression", "1+1"}}) && done);
  CHECK(server.request.find("\"stream\":true") != std::string::npos);

  CHECK(server.request.find("\"include_usage\":true") != std::string::npos);

  // Verbrauch: Tokens laut Server, sonst aus der Textlänge geschätzt; Rechenzeit immer gemessen.
  {
    std::string usage_event = "data: " + json{{"choices", json::array()}, {"usage", {{"prompt_tokens", 120}, {"completion_tokens", 7}}}}.dump() + "\n\n";
    OneShotServer counted({head, event({{"content", "Hallo"}}), event(json::object(), "stop") + usage_event + "data: [DONE]\n\n"});
    std::vector<LocalUsage> seen;
    OpenAiProvider meter("qwen", std::nullopt, "lmstudio", counted.port, [&](const LocalUsage& u) { seen.push_back(u); });
    meter.run({system, history, specs}, [](Chunk) {});
    CHECK(seen.size() == 1 && seen[0].prompt_tokens == 120 && seen[0].completion_tokens == 7 && !seen[0].estimated && seen[0].ms >= 0);

    OneShotServer silent({head, event({{"content", "Eine Antwort mit genau vierzig Zeichen!!"}}), event(json::object(), "stop") + "data: [DONE]\n\n"});
    seen.clear();
    OpenAiProvider guess("qwen", std::nullopt, "ollama", silent.port, [&](const LocalUsage& u) { seen.push_back(u); });
    guess.measure_energy_with({});
    guess.run({system, history, specs}, [](Chunk) {});
    CHECK(seen.size() == 1 && seen[0].estimated && seen[0].completion_tokens == estimate_tokens(40) && seen[0].prompt_tokens > 0);
    CHECK(!seen[0].gpu_mj);
    CHECK(estimate_tokens(0) == 0 && estimate_tokens(35) == 10);

    // Gemessene Energie: Differenz des Zählers vor und nach der Anfrage.
    OneShotServer measured({head, event({{"content", "Hi"}}), event(json::object(), "stop") + "data: [DONE]\n\n"});
    seen.clear();
    OpenAiProvider gpu("qwen", std::nullopt, "ollama", measured.port, [&](const LocalUsage& u) { seen.push_back(u); });
    unsigned long long counter = 5'000'000;
    gpu.measure_energy_with([&]() -> std::optional<unsigned long long> { return counter += 450; });
    gpu.run({system, history, specs}, [](Chunk) {});
    CHECK(seen.size() == 1 && seen[0].gpu_mj == 450);
    // Ein Zähler, der zurückspringt (Treiber neu gestartet), liefert keine Messung.
    OneShotServer reset_counter({head, event({{"content", "Hi"}}), event(json::object(), "stop") + "data: [DONE]\n\n"});
    seen.clear();
    OpenAiProvider jumped("qwen", std::nullopt, "ollama", reset_counter.port, [&](const LocalUsage& u) { seen.push_back(u); });
    counter = 9'000;
    jumped.measure_energy_with([&]() -> std::optional<unsigned long long> { return counter -= 1'000; });
    jumped.run({system, history, specs}, [](Chunk) {});
    CHECK(seen.size() == 1 && !seen[0].gpu_mj);

    // Echte Grafikkarte, falls vorhanden: der Zähler läuft nie rückwärts.
    if (auto first = gpu_energy_mj()) {
      Sleep(150);
      auto second = gpu_energy_mj();
      CHECK(second && *second >= *first);
      std::printf("Grafikkarte misst Energie: %llu mJ seit Treiberstart\n", *first);
    }

    Db db;
    db.add_local_usage("2026-11-01", 100, 10, 2000, false);
    db.add_local_usage("2026-11-22", 50, 5, 1000, true, 36'000);
    db.add_local_usage("2026-11-22", 50, 5, 500, false);
    auto summary = db.local_usage("2026-11-22");
    CHECK(summary["today"]["requests"] == 2 && summary["today"]["prompt_tokens"] == 100 && summary["today"]["ms"] == 1500);
    CHECK(summary["today"]["estimated"] == 1 && summary["month"]["completion_tokens"] == 20 && summary["total"]["since"] == "2026-11-01");
    CHECK(summary["today"]["gpu_mj"] == 36'000 && summary["today"]["gpu_ms"] == 1000 && summary["total"]["gpu_ms"] == 1000);
    db.reset_local_usage();
    CHECK(db.local_usage("2026-11-22")["total"]["requests"] == 0);

    // Eine Datenbank aus der ersten Version ohne Messspalten wird ergänzt, Werte bleiben erhalten.
    auto dir = std::filesystem::temp_directory_path() / widen("james-usage-" + uuid4());
    std::filesystem::create_directories(dir);
    auto file = dir / L"jarvis.db";
    sqlite3* raw = nullptr;
    sqlite3_open(narrow(file.wstring()).c_str(), &raw);
    sqlite3_exec(raw,
                 "CREATE TABLE local_usage (day TEXT PRIMARY KEY, requests INTEGER NOT NULL DEFAULT 0, prompt_tokens INTEGER NOT NULL DEFAULT 0, "
                 "completion_tokens INTEGER NOT NULL DEFAULT 0, ms INTEGER NOT NULL DEFAULT 0, estimated INTEGER NOT NULL DEFAULT 0);"
                 "INSERT INTO local_usage VALUES ('2026-11-20', 3, 300, 30, 900, 0);",
                 nullptr, nullptr, nullptr);
    sqlite3_close(raw);
    {
      Db upgraded(file);
      upgraded.add_local_usage("2026-11-22", 1, 1, 100, false, 7);
      auto after = upgraded.local_usage("2026-11-22");
      CHECK(after["total"]["requests"] == 4 && after["total"]["ms"] == 1000 && after["total"]["gpu_mj"] == 7 && after["total"]["gpu_ms"] == 100);
    }
    std::filesystem::remove_all(dir);
  }

  // Server ohne Datenstrom: gewöhnliche JSON-Antwort.
  OneShotServer plain({"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
                       R"({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"<think>x</think> Fertig."}}]})"});
  OpenAiProvider fallback("qwen", std::nullopt, "lmstudio", plain.port);
  std::string text;
  fallback.run({system, history, specs}, [&](Chunk c) {
    if (c.kind == Chunk::Kind::Text) text += c.text;
  });
  CHECK(text == "Fertig.");

  // Abgeschnittene Antwort: keine halben Werkzeugaufrufe.
  OneShotServer cut({head, event({{"tool_calls", json::array({{{"index", 0}, {"id", "c2"}, {"function", {{"name", "calc"}, {"arguments", "{"}}}}})}}),
                     event(json::object(), "length")});
  OpenAiProvider truncated("qwen", std::nullopt, "ollama", cut.port);
  bool called = false;
  CHECK(throws([&] { truncated.run({system, history, specs}, [&](Chunk c) { called = called || c.kind == Chunk::Kind::Call; }); }) && !called);

  // Fehler des Servers kommen als Meldung an.
  OneShotServer failing({"HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
                         R"({"error":{"message":"Modell fehlt"}})"});
  OpenAiProvider broken("qwen", std::nullopt, "ollama", failing.port);
  std::string message;
  try {
    broken.run({system, history, specs}, [](Chunk) {});
  } catch (const std::exception& e) {
    message = e.what();
  }
  CHECK(message.find("Modell fehlt") != std::string::npos);

  // Mit Stopp-Möglichkeit kommt Text an, bevor der Anbieter fertig ist; ein Stopp bricht den Anbieter ab.
  struct Waiting : Provider {
    std::atomic<bool>& seen;
    std::atomic<bool> aborted{false};
    explicit Waiting(std::atomic<bool>& s) : seen(s) {}
    std::string id() const override { return "test"; }
    void run(const Turn&, const Sink& sink) override {
      sink({Chunk::Kind::Text, "a", {}, {}});
      for (int i = 0; i < 100 && !seen; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(20));
      if (!seen) throw Error("Text kam nicht rechtzeitig an.");
      try {
        for (int i = 0; i < 100; ++i) {
          sink({Chunk::Kind::Text, "b", {}, {}});
          std::this_thread::sleep_for(std::chrono::milliseconds(20));
        }
      } catch (const Cancelled&) {
        aborted = true;
        throw;
      }
      sink({Chunk::Kind::Done, {}, {}, {}});
    }
  };
  std::atomic<bool> seen{false}, cancel{false};
  auto waiting = std::make_shared<Waiting>(seen);
  std::string got;
  CHECK(throws([&] {
    run_cancellable(waiting, {system, history, specs}, [&](Chunk c) {
      if (c.kind != Chunk::Kind::Text) return;
      got += c.text;
      seen = true;
      if (got.size() >= 3) cancel = true;
    }, &cancel);
  }));
  for (int i = 0; i < 100 && !waiting->aborted; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(20));
  CHECK(got.starts_with("ab") && waiting->aborted);

  // Echtes Ollama, nur auf Wunsch: JAMES_OLLAMA_MODEL=qwen3.5:4b
  if (auto model = env_path(L"JAMES_OLLAMA_MODEL")) {
    OpenAiProvider real(narrow(model->wstring()), std::nullopt, "ollama", kOllamaPort);
    std::vector<Msg> question{Msg::user("Zähle von eins bis zehn, als Wörter, durch Kommas getrennt.")};
    std::vector<std::string> parts;
    auto started = std::chrono::steady_clock::now();
    std::chrono::milliseconds first{0};
    real.run({system, question, specs}, [&](Chunk c) {
      if (c.kind != Chunk::Kind::Text) return;
      if (parts.empty()) first = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - started);
      parts.push_back(c.text);
    });
    std::string all;
    for (auto& part : parts) all += part;
    auto total = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - started);
    std::printf("Ollama: %zu Stücke, erstes nach %lld ms, alles nach %lld ms: %s\n", parts.size(), (long long)first.count(),
                (long long)total.count(), all.c_str());
    CHECK(parts.size() > 3 && all.find("<think>") == std::string::npos && !trim(all).empty());
    // Werkzeugaufruf im Datenstrom.
    std::vector<ToolSpec> calc{{"calculate", "Rechnet einen Ausdruck aus", json::parse(R"({"type":"object","properties":{"expression":{"type":"string"}},"required":["expression"]})")}};
    std::vector<Msg> math{Msg::user("Was ist 17*23? Benutze das Werkzeug calculate.")};
    std::vector<ToolCall> made;
    real.run({system, math, calc}, [&](Chunk c) {
      if (c.kind == Chunk::Kind::Call) made.push_back(c.call);
    });
    std::printf("Ollama-Werkzeug: %zu Aufrufe, %s\n", made.size(), made.empty() ? "-" : (made[0].name + " " + made[0].arguments.dump()).c_str());
    CHECK(made.size() == 1 && made[0].name == "calculate" && made[0].arguments.contains("expression") && !made[0].id.empty());
  }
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
  for (auto name : {"system_info", "search_web", "read_wikipedia", "read_webpage", "music_search", "add_income", "list_income"})
    CHECK(registry.get(name) != nullptr);
  CHECK(registry.get("read_webpage")->confirm && registry.get("system_info")->confirm);
  auto info = registry.get("system_info")->run(json::object(), ctx).summary;
  CHECK(info.find("Windows") != std::string::npos && info.find("Arbeitsspeicher") != std::string::npos);
  auto income = registry.get("add_income");
  auto added = income->run({{"amount", 250.5}, {"source", "Kunde A"}, {"date", "2026-11-10"}}, ctx);
  CHECK(added.summary == "Einnahme 1 gespeichert: 250.50, Kunde A, 2026-11-10." && added.panel &&
        added.panel->data["since"] == "2026-11-01" && added.panel->data["total"] == 250.5);
  income->run({{"amount", 100}, {"source", "Kunde B"}, {"date", "2026-10-01"}}, ctx);
  CHECK(throws([&] { income->run({{"amount", -1}, {"source", "x"}, {"date", "2026-10-01"}}, ctx); }));
  CHECK(throws([&] { income->run({{"amount", 1}, {"source", "x"}, {"date", "2026-02-30"}}, ctx); }));
  auto listed = registry.get("list_income")->run({{"since", "2026-11-01"}}, ctx);
  CHECK(listed.panel && listed.panel->data["entries"].size() == 1);
  CHECK(throws([&] { registry.get("read_webpage")->run({{"url", "https://127.0.0.1/"}}, ctx); }));
  auto prompt = memory_prompt({{1, "Heißt Fabio"}, {4, "Arbeitet an James"}});
  CHECK(prompt.find("- [1] Heißt Fabio\n- [4] Arbeitet an James") != std::string::npos);
  CHECK(memory_prompt({}).find("Noch ist nichts gespeichert.") != std::string::npos);
}

static void test_speech_and_ocr() {
  auto body = tts_request_body("  Hallo  ", "", "");
  CHECK(body["voice"] == "marin" && body["input"] == "Hallo" && body["model"] == kTtsModel && body["response_format"] == "mp3");
  CHECK(tts_request_body("Hallo", "", "male")["voice"] == "cedar" && tts_request_body("Hallo", "cedar", "female")["voice"] == "cedar");
  CHECK(throws([] { tts_request_body(" ", "", ""); }) && throws([] { tts_request_body("Hallo", "robot", ""); }));
  CHECK(throws([] { tts_request_body(std::string(kTtsMaxChars + 1, 'a'), "", ""); }));
  CHECK(audio_extension("audio/webm;codecs=opus") == "webm" && audio_extension("audio/wav") == "wav");
  CHECK(throws([] { audio_extension("video/mp4"); }));
  auto [form, type] = multipart_form({{"model", "whisper-1"}}, "file", "a.wav", "audio/wav", "RIFF");
  auto boundary = type.substr(type.find("boundary=") + 9);
  CHECK(starts_with(type, "multipart/form-data; boundary=----James") &&
        form.find("name=\"model\"\r\n\r\nwhisper-1\r\n") != std::string::npos &&
        form.find("filename=\"a.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF\r\n--" + boundary + "--") != std::string::npos);
  CHECK(valid_sdp("v=0\r\nm=audio 9 UDP\r\n") && !valid_sdp("x") && !valid_sdp("v=0\r\nm=video "));
  CHECK(base64_decode("SGFsbG8=") == "Hallo" && !base64_decode("***"));
  CHECK(throws([] { check_ocr_image("GIF89a"); }) && throws([] { check_ocr_image(std::string(8 * 1024 * 1024 + 1, 'x')); }));
  // Echtes Windows-OCR mit einem leeren 1x1-PNG: liefert keinen Text, aber keinen Fehler.
  auto png = base64_decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=");
  CHECK(png && recognize_text(*png).empty());
}

static void test_learning() {
  // Wiederholungsplan: gut = 1, 3, dann Abstand × Leichtigkeit; nochmal setzt zurück.
  auto day = *day_number("2026-11-22");
  CHECK(day_text(day) == "2026-11-22" && !day_number("2026-02-30") && *day_number("1970-01-02") == 1);
  CardState card{.due = day};
  card = schedule(card, Grade::Good, day);
  CHECK(card.interval == 1 && card.reps == 1 && card.due == day + 1);
  card = schedule(card, Grade::Good, day + 1);
  CHECK(card.interval == 3 && card.due == day + 4);
  card = schedule(card, Grade::Good, day + 4);
  CHECK(card.interval == 8 && card.ease == 2.5);
  card = schedule(card, Grade::Again, day + 12);
  CHECK(card.interval == 0 && card.reps == 0 && card.lapses == 1 && card.due == day + 12 && std::abs(card.ease - 2.3) < 1e-9);
  CHECK(schedule({}, Grade::Easy, day).interval == 4 && schedule({}, Grade::Easy, day).ease > 2.5);
  CardState hard{.ease = 1.35, .interval = 10, .reps = 3};
  hard = schedule(hard, Grade::Hard, day);
  CHECK(hard.interval == 12 && hard.ease == kMinEase);
  CHECK(schedule({.ease = 3, .interval = 3000, .reps = 9}, Grade::Easy, day).interval == kMaxInterval);
  CHECK(due_phrase(day, day) == "heute" && due_phrase(day + 1, day) == "morgen" && due_phrase(day + 5, day) == "in 5 Tagen");
  CHECK(parse_grade("good") == Grade::Good && !parse_grade("super") && grade_word(Grade::Again) == "nochmal");

  // Datenbank: doppelte Vorderseiten überspringen, fällige Karten, Bewertung, Serie.
  Db db;
  CHECK(db.add_cards("Spanisch", {{"hola", "hallo"}, {"adiós", "tschüss"}, {"HOLA", "hallo"}}, day) == 2);
  CHECK(db.add_cards("Bio", {{"Mitochondrium", "Kraftwerk der Zelle"}}, day + 1) == 1);
  CHECK(db.due_cards(day, "", 30).size() == 2 && db.due_cards(day + 1, "", 30).size() == 3);
  CHECK(db.due_cards(day + 1, "Bio", 30).size() == 1 && db.due_cards(day, "Spanisch", 1).size() == 1);
  auto first = db.due_cards(day, "Spanisch", 30)[0];
  CHECK(first["front"] == "hola" && first["fresh"] == true && first["due"] == "2026-11-22");
  auto graded = db.grade_card(first["id"].get<long long>(), Grade::Good, day);
  CHECK(graded && (*graded)["next"] == "morgen" && (*graded)["fresh"] == false);
  CHECK(!db.grade_card(999, Grade::Good, day));
  db.grade_card(db.due_cards(day, "Spanisch", 30)[0]["id"].get<long long>(), Grade::Again, day);
  auto stats = db.study_stats(day);
  CHECK(stats["total"] == 3 && stats["due"] == 1 && stats["reviewed_today"] == 2 && stats["correct_today"] == 1);
  CHECK(stats["streak"] == 1 && stats["decks"].size() == 2 && stats["decks"][0]["deck"] == "Spanisch");
  // Serie: gestern gelernt zählt weiter, solange heute noch nicht gelernt wurde; eine Lücke beendet sie.
  db.grade_card(first["id"].get<long long>(), Grade::Good, day + 1);
  CHECK(db.study_stats(day + 1)["streak"] == 2 && db.study_stats(day + 2)["streak"] == 2 && db.study_stats(day + 3)["streak"] == 0);
  CHECK(db.delete_deck("Bio") == 1 && db.delete_deck("Bio") == 0 && db.study_stats(day)["total"] == 2);

  // Werkzeuge mit Schema-Prüfung wie im Agenten.
  auto registry = Registry::standard();
  Secrets secrets;
  ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
  auto add = registry.get("flashcards_add");
  CHECK(add && add->confirm && !registry.get("flashcards_review")->confirm && !registry.get("flashcards_grade")->confirm);
  json cards = {{"deck", " Englisch "}, {"cards", {{{"front", "dog"}, {"back", "Hund"}}, {{"front", "cat"}, {"back", "Katze"}}}}};
  validate_arguments(cards, add->parameters);
  CHECK(add->label(cards) == "2 Lernkarten für „Englisch“");
  auto added = add->run(cards, ctx);
  CHECK(added.summary.starts_with("2 neue Lernkarten im Stapel „Englisch“.") && added.panel && added.panel->kind == "flashcards" &&
        added.panel->data["cards"].size() == 2 && added.panel->data["deck"] == "Englisch");
  CHECK(add->run(cards, ctx).summary.find("2 schon vorhanden") != std::string::npos);
  CHECK(throws([&] { add->run({{"deck", ""}, {"cards", cards["cards"]}}, ctx); }));
  CHECK(throws([&] { add->run({{"deck", "X"}, {"cards", {{{"front", std::string(301, 'a')}, {"back", "b"}}}}}, ctx); }));
  CHECK(throws([&] { validate_arguments({{"deck", "X"}, {"cards", json::array({json::object()})}}, add->parameters); }));
  auto review = registry.get("flashcards_review")->run({{"deck", "Englisch"}}, ctx);
  CHECK(review.summary.find("Karte(n) fällig") != std::string::npos && review.summary.find("→ Hund") != std::string::npos);
  auto id = review.panel->data["cards"][0]["id"];
  auto grade_tool = registry.get("flashcards_grade");
  validate_arguments({{"id", id}, {"grade", "easy"}}, grade_tool->parameters);
  CHECK(throws([&] { validate_arguments({{"id", id}, {"grade", "super"}}, grade_tool->parameters); }));
  CHECK(grade_tool->run({{"id", id}, {"grade", "easy"}}, ctx).summary.find("Nächste Wiederholung in 4 Tagen") != std::string::npos);

  auto quiz = registry.get("quiz");
  json questions = {{"topic", "Hauptstädte"},
                    {"questions", {{{"question", "Hauptstadt von Österreich?"}, {"options", {"Graz", "Wien", "Linz"}}, {"answer", 1},
                                    {"explanation", "Wien ist seit Jahrhunderten Hauptstadt."}}}}};
  validate_arguments(questions, quiz->parameters);
  auto shown = quiz->run(questions, ctx);
  CHECK(!quiz->confirm && shown.panel && shown.panel->kind == "quiz" && shown.panel->data["questions"][0]["answer"] == 1 &&
        shown.summary.find("Verrate die Lösungen nicht") != std::string::npos);
  auto bad = questions;
  bad["questions"][0]["answer"] = 3;
  CHECK(throws([&] { quiz->run(bad, ctx); }));
  bad["questions"][0]["options"] = {"nur eine"};
  CHECK(throws([&] { quiz->run(bad, ctx); }));
  bad["questions"][0]["options"] = {1, 2};
  CHECK(throws([&] { validate_arguments(bad, quiz->parameters); }));
  bad["questions"][0]["options"] = {"a", "b", "c", "d", "e", "f", "g"};
  CHECK(throws([&] { validate_arguments(bad, quiz->parameters); }));

  auto timer = registry.get("study_timer");
  auto started = timer->run({{"minutes", 25}, {"rounds", 4}, {"label", "Vokabeln"}}, ctx);
  CHECK(started.panel && started.panel->kind == "timer" && started.panel->data["break_minutes"] == 5 &&
        started.summary == "Lern-Timer läuft im Fenster: 25 Minuten, 4 Runden mit 5 Minuten Pause für „Vokabeln“.");
  CHECK(throws([&] { timer->run({{"minutes", 0}}, ctx); }) && throws([&] { timer->run({{"minutes", 25}, {"rounds", 9}}, ctx); }));

  // Rechte: Quiz und Timer immer, Lernkarten mit „Notizen & Aufgaben“.
  json none = {{"notes", false}};
  CHECK(tool_allowed(none, "quiz") && tool_allowed(none, "study_timer") && !tool_allowed(none, "flashcards_add") &&
        tool_allowed(default_permissions(), "flashcards_grade"));

  // Panel-Befehle der Oberfläche.
  Log log;
  App app({}, log.emitter());
  auto session = app.invoke("flashcards_session", json::object());
  CHECK(session["cards"].empty() && session["stats"]["total"] == 0);
  CHECK(throws([&] { app.invoke("flashcards_grade", {{"id", 1}, {"grade", "good"}}); }));
  CHECK(throws([&] { app.invoke("flashcards_grade", {{"id", 1}, {"grade", "toll"}}); }));
}

static void test_self_learning() {
  // Fähigkeiten: gesäubert, ohne Geheimes, Grenzen eingehalten.
  auto skill = clean_skill({{"name", " Wetter\nbericht "}, {"use_when", "Wenn der Nutzer morgens fragt"}, {"steps", "1. get_weather\n2. Kleidungstipp"}});
  CHECK(skill.name == "Wetter bericht" && skill.steps == "1. get_weather\n2. Kleidungstipp");
  CHECK(throws([] { clean_skill({{"name", "x"}, {"use_when", ""}, {"steps", "a"}}); }));
  CHECK(throws([] { clean_skill({{"name", "Login"}, {"use_when", "immer"}, {"steps", "Passwort ist hunter2"}}); }));
  CHECK(throws([] { clean_skill({{"name", std::string(61, 'a')}, {"use_when", "a"}, {"steps", "a"}}); }));
  CHECK(looks_secret("mein API-Key ist sk-abcdefghij") && looks_secret("Karte 4111111111111111") && !looks_secret("Trinkt Kaffee schwarz."));

  // Datenbank: gleicher Name (ohne Groß/klein) verbessert, Nutzung wird gezählt.
  Db db;
  auto [first, created] = db.upsert_skill("Wetterbericht", "morgens", "1. get_weather", "James");
  auto [same, again] = db.upsert_skill("wetterbericht", "morgens", "1. get_weather\n2. Schirm?", "gelernt");
  CHECK(created && !again && first == same && db.list_skills().size() == 1);
  CHECK(db.use_skill("WETTERBERICHT").value()["steps"] == "1. get_weather\n2. Schirm?" && db.list_skills()[0]["uses"] == 1);
  CHECK(!db.use_skill("Unbekannt"));
  auto prompt = skills_prompt(db.list_skills());
  CHECK(prompt.find("- wetterbericht: morgens") != std::string::npos && prompt.find("use_skill") != std::string::npos);
  CHECK(skills_prompt(json::array()).find("Noch keine Fähigkeiten") != std::string::npos);
  CHECK(db.delete_skill(first) && !db.delete_skill(first));

  // Selbstprüfung: wann, was und wie viel.
  CHECK(should_reflect(2, 1, "Wie wird das Wetter?") && should_reflect(0, kLearnEveryTurns, "Hallo") &&
        should_reflect(0, 1, "Nein, antworte bitte kürzer") && should_reflect(0, 1, "Merk dir das") && !should_reflect(1, 1, "Danke dir"));
  std::vector<Msg> history{Msg::user("Alt"), Msg::assistant("Alte Antwort"), Msg::user("Wetter in Wien?")};
  Msg call = Msg::assistant("");
  call.tool_calls = std::vector<ToolCall>{{"c1", "get_weather", {{"city", "Wien"}}}};
  history.push_back(call);
  history.push_back(Msg::tool_result("c1", "Sonnig, 21 Grad"));
  history.push_back(Msg::assistant("In Wien ist es sonnig."));
  auto transcript = learning_transcript(history, 2, 4000);
  CHECK(transcript.starts_with("Nutzer: Wetter in Wien?") && transcript.find("James nutzt get_weather") != std::string::npos &&
        transcript.find("Ergebnis: Sonnig") != std::string::npos && transcript.find("Alte Antwort") == std::string::npos);
  CHECK(learning_transcript(history, 0, 40).find("In Wien ist es sonnig.") != std::string::npos);
  CHECK(reflection_prompt(transcript, json::array(), {{1, "Wohnt in Wien."}}).find("- Wohnt in Wien.") != std::string::npos);
  auto learned = parse_reflection({{"facts", {"Mag kurze Antworten.", "Passwort: geheim", "", 5, "a", "b", "c"}},
                                   {"skills", {{{"name", "Wetter"}, {"use_when", "morgens"}, {"steps", "1. get_weather"}},
                                               {{"name", ""}}, {{"name", "B"}, {"use_when", "x"}, {"steps", "y"}},
                                               {{"name", "C"}, {"use_when", "x"}, {"steps", "y"}}}}});
  CHECK(learned.facts.size() == 3 && learned.facts[0] == "Mag kurze Antworten." && learned.facts[1] == "a");
  CHECK(learned.skills.size() == 2 && learned.skills[0].name == "Wetter");
  CHECK(parse_reflection(json(nullptr)).facts.empty());
  db.add_text(Table::Memory, "Mag kurze Antworten.");
  auto applied = apply_learning(db, learned);
  CHECK(applied["facts"] == json::array({"a", "b"}) && applied["skills"].size() == 2 && applied["skills"][0]["created"] == true);
  CHECK(apply_learning(db, learned)["facts"].empty() && apply_learning(db, learned)["skills"][0]["created"] == false);

  // Frühere Gespräche durchsuchen.
  CHECK(search_words("Was hast du über Urlaub in Italien gesagt?") == std::vector<std::string>({"urlaub", "italien"}));
  CHECK(search_words("a b").empty());
  auto conversation = db.save_exchange(std::nullopt, "Plane meinen Urlaub in Italien", "Rom und Florenz passen gut zusammen.");
  db.save_exchange(conversation, "Und das Hotel?", "Nimm das Hotel nahe Termini.");
  db.save_exchange(std::nullopt, "100% sicher_?", "Ja.");
  auto found = db.search_messages({"urlaub", "italien"}, 8);
  CHECK(found.size() == 1 && found[0]["role"] == "user" && found[0]["title"].get<std::string>().starts_with("Plane meinen Urlaub"));
  CHECK(db.search_messages({"hotel"}, 8).size() == 2 && db.search_messages({"100%"}, 8).size() == 1 && db.search_messages({"0%s"}, 8).empty());
  auto cut = snippet(std::string(300, 'x') + " Urlaub in Italien " + std::string(300, 'y'), {"urlaub"}, 20);
  CHECK(cut.starts_with("…") && cut.ends_with("…") && cut.find("Urlaub") != std::string::npos && cut.size() < 80);

  // Routinen: Tage, nächster Termin in Ortszeit.
  CHECK(parse_days("täglich") == 127 && parse_days("werktags") == 31 && parse_days("Wochenende") == 96 && parse_days("") == 127);
  CHECK(parse_days("mo, mi und fr") == (1 | 4 | 16) && parse_days("Montag,Sonntag") == (1 | 64));
  CHECK(throws([] { parse_days("blau"); }) && days_text(31) == "werktags" && days_text(1 | 4) == "Mo, Mi");
  std::tm base{};
  base.tm_year = 2026 - 1900; base.tm_mon = 10; base.tm_mday = 23; base.tm_hour = 8; base.tm_min = 0; base.tm_isdst = -1;  // Montag
  long long monday8 = std::mktime(&base);
  auto next = next_routine_run("07:30", 127, monday8);
  std::time_t nt = next;
  std::tm got{};
  localtime_s(&got, &nt);
  CHECK(got.tm_mday == 24 && got.tm_hour == 7 && got.tm_min == 30);
  nt = next_routine_run("9:00", 127, monday8);
  localtime_s(&got, &nt);
  CHECK(got.tm_mday == 23 && got.tm_hour == 9);
  nt = next_routine_run("07:00", 96, monday8);  // nur Wochenende: Samstag, 28.
  localtime_s(&got, &nt);
  CHECK(got.tm_mday == 28 && got.tm_wday == 6);
  CHECK(throws([&] { next_routine_run("25:00", 127, monday8); }) && throws([&] { next_routine_run("07:00", 0, monday8); }));
  auto routine = db.add_routine("Wie wird das Wetter?", "07:30", 31, monday8);
  CHECK(db.due_routines(monday8 - 1).empty() && db.due_routines(monday8).size() == 1);
  db.routine_done(routine, monday8, monday8 + 86400, "Sonnig.");
  CHECK(db.due_routines(monday8 + 10).empty() && db.list_routines()[0]["last_result"] == "Sonnig.");

  // Werkzeuge mit Rechten und Freigaben.
  auto registry = Registry::standard();
  Secrets secrets;
  ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
  auto saved = registry.get("save_skill")->run({{"name", "Tagesplan"}, {"use_when", "morgens"}, {"steps", "1. list_tasks"}}, ctx);
  CHECK(saved.summary == "Fähigkeit „Tagesplan“ gelernt." && saved.panel && saved.panel->kind == "skills");
  CHECK(registry.get("use_skill")->run({{"name", "tagesplan"}}, ctx).summary.find("1. list_tasks") != std::string::npos);
  CHECK(throws([&] { registry.get("use_skill")->run({{"name", "nix"}}, ctx); }));
  CHECK(registry.get("search_conversations")->run({{"query", "Hotel Termini"}}, ctx).summary.find("Hotel nahe Termini") != std::string::npos);
  auto added = registry.get("add_routine")->run({{"prompt", "Termine heute?"}, {"at", "6:45"}, {"days", "werktags"}}, ctx);
  CHECK(added.summary.find("werktags um 06:45 Uhr") != std::string::npos && added.panel && added.panel->kind == "routines");
  CHECK(registry.get("add_routine")->confirm && registry.get("forget_skill")->confirm && !registry.get("save_skill")->confirm);
  json no_memory = default_permissions();
  no_memory["memory"] = false;
  CHECK(!tool_allowed(no_memory, "save_skill") && !tool_allowed(no_memory, "search_conversations") && tool_allowed(default_permissions(), "use_skill"));
  json no_notes = default_permissions();
  no_notes["notes"] = false;
  CHECK(!tool_allowed(no_notes, "add_routine") && tool_allowed(default_permissions(), "list_routines"));

  // App: Befehle fürs Fenster, Einstellung „Selbst dazulernen“ standardmäßig an.
  Log log;
  App app({}, log.emitter());
  CHECK(app.settings()["self_learning"] == true);
  CHECK(app.invoke("list_skills", json::object()).empty() && app.invoke("list_routines", json::object()).empty());
  CHECK(app.invoke("delete_skill", {{"id", 99}}) == false);
}

static void test_money_engine() {
  // Hilfsfunktionen: Dateinamen, Recherche-Urteil, Finanzen ohne erfundene Zahlen.
  CHECK(engine_slug("Welpen-Checkliste für Anfänger!") == "welpen-checkliste-fuer-anfaenger" && engine_slug("???") == "produkt");
  CHECK(throws([] { parse_product_files(json::object()); }) &&
        throws([] { parse_product_files({{"files", {{{"name", "../boese.md"}, {"content", "x"}}}}}); }) &&
        throws([] { parse_product_files({{"files", {{{"name", "programm.exe"}, {"content", "x"}}}}}); }) &&
        throws([] { parse_product_files({{"files", {{{"name", "leer.md"}, {"content", ""}}}}}); }));
  auto files = parse_product_files({{"files", {{{"name", "Checkliste.html"}, {"content", "<h1>Hi</h1>"}}, {{"name", "checkliste.HTML"}, {"content", "doppelt"}},
                                                {{"name", "LIESMICH.md"}, {"content", "Anleitung"}}}}});
  CHECK(files.size() == 2 && files[1].first == "LIESMICH.md");
  auto judged = judge_research({{"demand", 4}, {"competition", 3.4}, {"price_low", 3}, {"price_high", 9.99},
                                {"evidence", {{{"url", "https://etsy.com/x"}, {"note", "12 Treffer"}}, {{"url", "ftp://x"}, {"note", "weg"}}}}});
  CHECK(judged["verdict"] == "go" && judged["score"] == 7 && judged["evidence"].size() == 1 && judged["price_high"] == 9.99);
  CHECK(judge_research({{"demand", 5}, {"competition", 5}})["verdict"] == "no");  // ohne Beleg kein „go“
  CHECK(judge_research({{"demand", 9}, {"competition", -2}, {"evidence", {{{"url", "https://a.at"}}}}})["demand"] == 5);
  auto fin = engine_finance(json::array({{{"kind", "einnahme"}, {"cents", 900}, {"currency", "EUR"}},
                                         {{"kind", "ausgabe"}, {"cents", 300}, {"currency", "EUR"}},
                                         {{"kind", "ausgabe"}, {"cents", 40}, {"currency", "USD"}, {"estimated", true}}}));
  CHECK(fin["income"]["EUR"] == 900 && fin["profit"]["EUR"] == 600 && fin["estimated_costs"]["USD"] == 40 && !fin["expenses"].contains("USD"));

  // Ganzer Zyklus mit simulierter KI: Ideen, Recherche, Produkt, Prüfung, Verkaufstext, Freigabe.
  Db db;
  auto folder = std::filesystem::temp_directory_path() / L"james-engine-cycle-test";
  std::filesystem::remove_all(folder);
  std::vector<std::string> notes;
  MoneyEngine engine(db, folder, {.notify = [&](const std::string& t, const std::string&) { notes.push_back(t); }});
  int asks = 0;
  bool first_review = true;
  EngineAI ai;
  ai.research = [&](const std::string&, const std::string& prompt) -> std::string {
    if (prompt.find("Opportunity Scanner") != std::string::npos)
      return R"({"ideas": [{"title": "Welpen-Checkliste", "niche": "Hundebesitzer", "format": "html", "buyer": "Neue Hundebesitzer", "why": "gefragt"},
                           {"title": "Umzugsplaner", "niche": "Umzug", "format": "csv", "buyer": "Familien", "why": "Stress"}]})";
    if (prompt.find("Welpen") != std::string::npos)
      return R"(Ergebnis: {"demand": 4, "competition": 4, "price_low": 3, "price_high": 8, "evidence": [{"url": "https://www.etsy.com/search?q=welpen", "note": "wenige deutsche"}], "reasons": "Nische"})";
    return R"({"demand": 2, "competition": 1, "evidence": []})";
  };
  ai.ask = [&](const std::string&, const std::string& prompt) -> std::string {
    ++asks;
    if (prompt.find("Produktentwicklung") != std::string::npos)
      return R"({"name": "Welpen-Start-Checkliste", "description": "Druckbare Checkliste", "files": [{"name": "checkliste.html", "content": "<h1>Welpen</h1>"}, {"name": "LIESMICH.md", "content": "Öffnen und drucken."}]})";
    if (prompt.find("Qualitätsprüfung") != std::string::npos) {
      bool ok = !first_review;
      first_review = false;
      return ok ? R"({"ok": true})" : R"({"ok": false, "problems": "Impfplan fehlt"})";
    }
    if (prompt.find("Überarbeite") != std::string::npos)
      return R"({"files": [{"name": "checkliste.html", "content": "<h1>Welpen</h1><p>Impfplan</p>"}, {"name": "LIESMICH.md", "content": "Öffnen und drucken."}]})";
    if (prompt.find("Marketing") != std::string::npos)
      return R"({"title": "Welpen-Checkliste zum Ausdrucken", "description": "Alles für die ersten Wochen.", "tags": ["welpe", "hund"], "price_eur": 4.9, "platform": "Etsy"})";
    return "{}";
  };
  ai.characters = [] { return 400000LL; };
  ai.price_per_million = 0;
  auto now = 1795000000LL;
  // Zyklus 1: zwei Ideen, Welpen „go“, Produkt erstellt, Prüfung findet Problem und überarbeitet.
  auto st = engine.run_cycle(ai, now, nullptr);
  CHECK(st["pipeline"]["ideas"] == 2 && st["pipeline"]["researched"] == 1 && st["pipeline"]["products"] == 1 && !st["running"].get<bool>());
  auto product = st["products"][0];
  CHECK(product["status"] == "entwurf" && product["data"]["revisions"] == 1);
  CHECK(read_file(folder / widen(std::format("{}-welpen-start-checkliste", product["id"].get<long long>())) / L"checkliste.html").find("Impfplan") != std::string::npos);
  // Zyklus 2: Umzugsplaner verworfen, Prüfung bestanden, Verkaufstext und Freigabe.
  st = engine.run_cycle(ai, now + 100, nullptr);
  CHECK(st["pipeline"]["rejected"] == 1 && st["pipeline"]["approvals_open"] == 1 && st["approvals"][0]["data"]["price_eur"] == 4.9);
  CHECK(std::ranges::find(notes, "Money Engine: Freigabe nötig") != notes.end() && st["report"].get<std::string>().find("1 warten auf Freigabe") != std::string::npos);
  auto product_id = st["products"][0]["id"].get<long long>();
  CHECK(read_file(folder / widen(std::format("{}-welpen-start-checkliste", product_id)) / L"VERKAUFSTEXT.md").find("Vorschlag der KI") != std::string::npos);
  // Ohne Freigabe nicht veröffentlichen; nach dem Ja nur mit https-Adresse.
  CHECK(throws([&] { engine.mark_published(product_id, "https://etsy.com/listing/1", now); }));
  auto approval = st["approvals"][0]["id"].get<long long>();
  // Die Freigabe kennt ihr Produkt; ein Produkt selbst ist keine Freigabe.
  CHECK(engine.approval_product(approval) == product_id && engine.approval_product(product_id) == 0 && engine.approval_product(999999) == 0);
  st = engine.decide(approval, true, now + 200);
  CHECK(st["pipeline"]["approvals_open"] == 0 && st["products"][0]["status"] == "freigegeben" && throws([&] { engine.decide(approval, true, now); }));
  CHECK(throws([&] { engine.mark_published(product_id, "etsy.com", now); }));
  st = engine.mark_published(product_id, "https://www.etsy.com/listing/123", now + 300);
  CHECK(st["pipeline"]["published"] == 1);
  // Echte Zahlen kommen nur vom Menschen.
  CHECK(st["finance"]["income"].empty());
  st = engine.record_sale(product_id, 490, "EUR", "Etsy", now + 400);
  st = engine.record_expense(120, "EUR", "Etsy-Gebühr", now + 500);
  CHECK(st["finance"]["profit"]["EUR"] == 370 && throws([&] { engine.record_sale(product_id, 0, "EUR", "", now); }) &&
        throws([&] { engine.record_expense(100, "EUR", "", now); }));
  CHECK(engine_lessons(db.engine_items("product", 10), db.engine_money_list(10)).find("Bisher verkauft") != std::string::npos);
  // Täglich arbeiten: eingeschaltet und letzter Zyklus lange her.
  engine.set_daily(true, now);
  CHECK(!engine.wants_daily_cycle(now + 600) && engine.wants_daily_cycle(now + 25 * 3600));
  // Fehler eines Moduls stoppt den Zyklus nicht; Stopp bricht ab.
  ai.ask = [](const std::string&, const std::string&) -> std::string { throw Error("KI nicht erreichbar"); };
  db.engine_put("idea", "recherchiert", {{"title", "X"}, {"research", {{"score", 9}}}}, now);
  st = engine.run_cycle(ai, now + 700, nullptr);
  CHECK(std::ranges::any_of(st["log"], [](const json& l) { return l["level"] == "fehler"; }) && !st["running"].get<bool>());
  std::atomic<bool> stop{true};
  st = engine.run_cycle(ai, now + 800, &stop);
  CHECK(st["log"][0]["text"] == "Zyklus gestoppt.");
  std::filesystem::remove_all(folder);

  // Gumroad: Formular, Beschreibung als HTML, Fehler, Verkaufszahlen.
  auto form = form_encode({{"tags[]", "a b"}, {"name", "Ä&x"}});
  CHECK(form.starts_with("tags[]=a") && form.find("&name=") != std::string::npos && form.find("&x") == std::string::npos);
  CHECK(paragraphs_html("A<b>\n\nZeile1\nZeile2\r\n") == "<p>A&lt;b&gt;</p><p>Zeile1<br>Zeile2</p>" && paragraphs_html("").empty());
  CHECK(throws([] { gumroad_check({{"success", false}, {"message", "The product could not be found."}}, 404); }) &&
        throws([] { gumroad_check(json(nullptr), 401); }) && !throws([] { gumroad_check({{"success", true}}, 200); }));
  auto sales = gumroad_sales_of({{"success", true}, {"products", {{{"id", "g1"}, {"sales_count", 2}, {"sales_usd_cents", 980}, {"published", true},
                                                                  {"short_url", "https://x.gumroad.com/l/a"}},
                                                                 {{"id", "g2"}, {"short_url", nullptr}}, {{"name", "ohne id"}}}}});
  CHECK(sales.size() == 2 && sales["g1"]["sales_usd_cents"] == 980 && sales["g2"]["short_url"] == "" && sales["g2"]["published"] == false);
  // Engine: freigegebenes Gumroad-Produkt → Entwurf merken → Gumroad meldet Veröffentlichung und Verkäufe, ohne Doppelbuchung.
  auto gfolder = std::filesystem::temp_directory_path() / L"james-gumroad-test";
  std::filesystem::create_directories(gfolder);
  write_file_atomic(gfolder / L"liste.html", "<h1>Liste</h1>");
  Db gdb;
  MoneyEngine gengine(gdb, gfolder, {});
  auto gid = gdb.engine_put("product", "freigegeben",
                            {{"name", "Liste"}, {"folder", narrow(gfolder.wstring())}, {"files", {"liste.html"}},
                             {"listing", {{"platform", "Gumroad"}, {"price_eur", 4.9}, {"title", "Liste zum Ausdrucken"}, {"description", "Text"}, {"tags", {"liste"}}}}},
                            now);
  auto job = gengine.gumroad_job(gid);
  CHECK(job && (*job)["price_cents"] == 490 && (*job)["files"].size() == 1 && (*job)["name"] == "Liste zum Ausdrucken");
  gengine.attach_gumroad(gid, {{"id", "g1"}, {"short_url", "https://x.gumroad.com/l/a"}}, now);
  CHECK(!gengine.gumroad_job(gid));
  auto synced = gengine.sync_gumroad(sales, now + 10);
  CHECK(synced["products"][0]["status"] == "veröffentlicht" && synced["finance"]["income"]["USD"] == 980);
  synced = gengine.sync_gumroad(sales, now + 20);
  CHECK(synced["finance"]["income"]["USD"] == 980);
  sales["g1"]["sales_usd_cents"] = 1470;
  CHECK(gengine.sync_gumroad(sales, now + 30)["finance"]["income"]["USD"] == 1470);
  std::filesystem::remove_all(gfolder);

  // App: Befehle, Rechte, Demo ohne KI.
  Log log;
  App app({}, log.emitter());
  CHECK(app.invoke("manage_money_engine", {{"action", "status"}}).contains("pipeline"));
  CHECK(throws([&] { app.invoke("manage_money_engine", {{"action", "fly"}}); }));
  CHECK(tool_allowed(default_permissions(), "money_engine") && Registry::standard().get("money_engine"));
  CHECK(throws([&] { app.invoke("manage_money_engine", {{"action", "gumroad_sync"}}); }));
  CHECK(app.invoke("get_bootstrap", json::object())["secrets"]["gumroad"] == false);
  auto research_only = Registry::standard().only({"web_search", "read_webpage"});
  CHECK(research_only.specs_for(default_permissions()).size() == 2 && !research_only.get("clock"));
  CHECK(ollama_context_name("qwen3.5:4b") == "qwen3.5:4b-james" && ollama_context_name("llama3") == "llama3:latest-james" &&
        ollama_context_name("qwen3.5:4b-james") == "qwen3.5:4b-james" && is_context_variant("x:y-james") && !is_context_variant("james"));
  CHECK(chat_models({{"data", {{{"id", "qwen3.5:4b"}}, {{"id", "qwen3.5:4b-james"}}}}}).value() == std::vector<std::string>{"qwen3.5:4b"});
}

static void test_autopilot() {
  // Issue-Adressen: nur echte GitHub-Issues.
  auto ref = parse_issue_url("https://github.com/acme/web-app/issues/42");
  CHECK(ref && ref->owner == "acme" && ref->repo == "web-app" && ref->number == 42);
  CHECK(!parse_issue_url("https://github.com/acme/web-app/pull/42") && !parse_issue_url("http://github.com/a/b/issues/1") &&
        !parse_issue_url("https://github.com/a/../issues/1") && !parse_issue_url("https://evil.com/a/b/issues/1"));

  // JSON aus Modellantworten, auch mit Text und Codeblock drumherum.
  CHECK(extract_json("Klar:\n```json\n{\"doable\": true, \"files\": [\"a.md\"]}\n```")["doable"] == true);
  CHECK(extract_json("{\"a\": {\"b\": 1}} danach }")["a"]["b"] == 1);
  CHECK(throws([] { extract_json("keine Ahnung"); }) && throws([] { extract_json("{kaputt"); }));

  // Änderungen: nur freigegebene Dateien, keine Workflows, Suchtext genau einmal.
  std::set<std::string> allowed{"README.md", "src/app.js"};
  auto edits = parse_edits({{"edits", {{{"path", "README.md"}, {"find", "teh"}, {"replace", "the"}}}}}, allowed);
  CHECK(edits.size() == 1 && apply_edits("Fix teh typo.", edits) == "Fix the typo.");
  CHECK(throws([&] { parse_edits({{"edits", {{{"path", "other.md"}, {"find", "a"}, {"replace", "b"}}}}}, allowed); }));
  CHECK(throws([&] { parse_edits({{"edits", {{{"path", ".github/workflows/ci.yml"}, {"find", "a"}, {"replace", "b"}}}}}, {".github/workflows/ci.yml"}); }));
  CHECK(throws([&] { parse_edits({{"edits", {{{"path", "../secret"}, {"find", "a"}, {"replace", "b"}}}}}, {"../secret"}); }));
  CHECK(throws([&] { parse_edits({{"edits", {{{"path", "README.md"}, {"find", ""}, {"replace", "b"}}}}}, allowed); }));
  CHECK(throws([&] { parse_edits(json::object(), allowed); }));
  CHECK(parse_edits({{"edits", json::array()}}, allowed).empty());
  CHECK(throws([] { apply_edits("a a", {{"x", "a", "b"}}); }) && throws([] { apply_edits("abc", {{"x", "z", "b"}}); }));
  json many = json::array();
  for (int i = 0; i < 13; ++i) many.push_back({{"path", "README.md"}, {"find", "x" + std::to_string(i)}, {"replace", "y"}});
  CHECK(throws([&] { parse_edits({{"edits", many}}, allowed); }));

  CHECK(encode_repo_path("docs/Mein Text.md") == "docs/Mein%20Text.md");
  auto body = pr_body(*ref, " Fixes the typo. ");
  CHECK(body.starts_with("Fixes the typo.") && body.find("Fixes #42") != std::string::npos && body.find("/claim #42") != std::string::npos &&
        body.find("AI assistance") != std::string::npos);
  CHECK(someone_working(json::array({{{"body", "/attempt #42"}}})) && someone_working(json::array({{{"body", "I'm working on this!"}}})) &&
        !someone_working(json::array({{{"body", "Any update?"}}})) && !someone_working(json(nullptr)));

  // Start nur mit gültiger Dauer, Anbieter und GitHub-Schlüssel; Stopp und Zustand ohne Netz.
  std::vector<json> changes;
  Autopilot pilot({}, {.changed = [&](const json& s) { changes.push_back(s); }});
  auto provider = std::make_shared<FakeProvider>();
  CHECK(throws([&] { pilot.start(30, provider, "token", 1000); }) && throws([&] { pilot.start(9 * 3600, provider, "token", 1000); }));
  CHECK(throws([&] { pilot.start(600, nullptr, "token", 1000); }) && throws([&] { pilot.start(600, provider, " ", 1000); }));
  CHECK(pilot.status()["state"] == "idle" && pilot.status()["limit"] == kAutopilotMaxSubmissions);
  CHECK(pilot.stop()["state"] == "idle");
  CHECK(autopilot_summary(pilot.status()).starts_with("Der Autopilot lief noch nicht."));
  CHECK(autopilot_summary({{"state", "finished"}, {"submitted", 1}, {"limit", 3},
                           {"results", {{{"status", "eingereicht"}, {"title", "Typo"}, {"reward", "$50"}, {"pr", "https://x"}}}}})
            .find("Typo ($50): https://x") != std::string::npos);

  // Sprachbefehle: „Autopilot 2h“ startet (mit Freigabe), Stopp und Stand ohne Modell.
  auto direct_call = [](const std::string& text) -> std::pair<std::string, json> {
    auto provider = direct_command(text);
    if (!provider) return {"", nullptr};
    std::string system;
    std::vector<Msg> messages{Msg::user(text)};
    std::vector<ToolSpec> tools;
    std::pair<std::string, json> call;
    provider->run({system, messages, tools}, [&](Chunk c) {
      if (c.kind == Chunk::Kind::Call) call = {c.call.name, c.call.arguments};
    });
    return call;
  };
  auto started = direct_call("Hey James, starte den Autopilot für 2 Stunden!");
  CHECK(started.first == "start_autopilot" && started.second["duration_seconds"] == 7200);
  CHECK(direct_call("Autopilot 20 min").second["duration_seconds"] == 1200);
  CHECK(direct_call("Autopilot stoppen").second["action"] == "stop" && direct_call("Autopilot").second["action"] == "status");
  CHECK(direct_call("Was ist ein Autopilot im Flugzeug").first.empty());

  auto registry = Registry::standard();
  // Geld-Weg: Pull Request offen, angenommen, von Algora bezahlt oder abgelehnt.
  auto pull = parse_pull_url("https://github.com/acme/web-app/pull/7");
  CHECK(pull && pull->number == 7 && !parse_pull_url("https://github.com/acme/web-app/issues/7"));
  CHECK(payment_stage({{"state", "open"}, {"merged", false}}, json::array(), "me") == "offen");
  CHECK(payment_stage({{"state", "closed"}, {"merged", false}}, json::array(), "me") == "abgelehnt");
  json bot = {{"user", {{"login", "algora-pbc[bot]"}}}, {"body", "🎉 @Me has been awarded $50! 🎉"}};
  json other = {{"user", {{"login", "algora-pbc[bot]"}}}, {"body", "🎉 @someone has been awarded $50!"}};
  json fake = {{"user", {{"login", "trickster"}}}, {"body", "@me has been awarded $50"}};
  CHECK(payment_stage({{"state", "closed"}, {"merged", true}}, json::array({other, fake}), "me") == "angenommen");
  CHECK(payment_stage({{"state", "closed"}, {"merged", true}}, json::array({bot}), "me") == "bezahlt");
  CHECK(payment_stage({{"state", "closed"}, {"merged_at", "2026-11-20T10:00:00Z"}}, json::array({bot}), "me") == "bezahlt");
  CHECK(money_summary(pilot.status()).starts_with("Noch ist kein Geld unterwegs"));
  auto money = money_summary({{"results", {{{"status", "eingereicht"}, {"title", "Typo"}, {"reward", "$50"}, {"pay", "bezahlt"}},
                                           {{"status", "eingereicht"}, {"title", "Bug"}, {"reward", "$150"}, {"pay", "offen"}},
                                           {{"status", "übersprungen"}, {"title", "Groß"}}}}});
  CHECK(money.starts_with("Eingereicht: 2. Bezahlt: 1, angenommen: 0, wartet: 1") && money.find("Typo ($50): bezahlt") != std::string::npos &&
        money.find("algora.io unter Transaktionen") != std::string::npos);
  // Weitere Quellen: Opire (GitHub-Prämien mit Betrag) und Superteam Earn (Wettbewerbe zum Selbermachen).
  json opire = json::array({
      {{"platform", "GitHub"}, {"url", "https://github.com/a/b/issues/3"}, {"title", "Fix crash"}, {"claimerUsers", json::array()},
       {"tryingUsers", json::array()}, {"pendingPrice", {{"value", 4250}, {"unit", "USD_CENT"}}}},
      {{"platform", "GitHub"}, {"url", "https://github.com/a/b/issues/4"}, {"title", "Taken"}, {"claimerUsers", json::array({"x"})},
       {"tryingUsers", json::array()}, {"pendingPrice", {{"value", 1000}, {"unit", "USD_CENT"}}}},
      {{"platform", "GitLab"}, {"url", "https://gitlab.com/a/b/-/issues/1"}, {"title", "Other"}, {"pendingPrice", {{"value", 1000}, {"unit", "USD_CENT"}}}},
      {{"platform", "GitHub"}, {"url", "https://github.com/a/b/issues/5"}, {"title", "Even"}, {"pendingPrice", {{"value", 10000}, {"unit", "USD_CENT"}}}}});
  auto fromOpire = opire_offers(opire);
  CHECK(fromOpire.size() == 2 && fromOpire[0].reward == "$42.50" && fromOpire[0].source == "Opire" && fromOpire[1].reward == "$100");
  CHECK(opire_offers(json::object()).empty());
  json superteam = json::array({
      {{"type", "bounty"}, {"status", "OPEN"}, {"deadline", "2026-12-13T22:59:59.000Z"}, {"slug", "write-an-article"}, {"title", "Write an article"},
       {"rewardAmount", 500}, {"token", "USDC"}, {"isWinnersAnnounced", false}, {"_count", {{"Submission", 42}}}},
      {{"type", "bounty"}, {"status", "OPEN"}, {"deadline", "2026-11-01T00:00:00.000Z"}, {"slug", "late"}, {"title", "Too late"},
       {"rewardAmount", 100}, {"token", "USDC"}},
      {{"type", "project"}, {"status", "OPEN"}, {"deadline", "2026-12-13T00:00:00.000Z"}, {"slug", "job"}, {"title", "Job"}, {"rewardAmount", 100}, {"token", "USDC"}},
      {{"type", "bounty"}, {"status", "OPEN"}, {"deadline", "2026-12-13T00:00:00.000Z"}, {"slug", "../evil"}, {"title", "Evil"}, {"rewardAmount", 100}, {"token", "USDC"}}});
  auto fromSuperteam = superteam_offers(superteam, "2026-11-23T18:00:00");
  CHECK(fromSuperteam.size() == 1 && fromSuperteam[0].url == "https://superteam.fun/earn/listing/write-an-article" &&
        fromSuperteam[0].reward == "500 USDC" && fromSuperteam[0].source == "Superteam Earn" &&
        fromSuperteam[0].note == "Wettbewerb, nur Gewinner werden bezahlt · 42 Einreichungen · bis 13.12.");
  CHECK(!parse_issue_url(fromSuperteam[0].url));  // Der Autopilot reicht dort nichts ein.

  // Kasse: Beträge erkennen, Kosten schätzen, Topf für selbstfinanzierte Läufe.
  auto money_of = [](const char* text) { auto m = parse_money(text); return m ? std::to_string(m->first) + " " + m->second : std::string("-"); };
  CHECK(money_of("$42.50") == "4250 USD" && money_of("500 USDC") == "50000 USD" && money_of("€30") == "3000 EUR" &&
        money_of("1.5k USD") == "150000 USD" && money_of("$1,200") == "120000 USD" && money_of("USD 75") == "7500 USD" &&
        money_of("£20") == "2000 GBP" && money_of("ein Dankeschön") == "-" && money_of("660 NOS") == "-");
  CHECK(estimate_cost_cents(0, 5) == 0 && estimate_cost_cents(400000, 0) == 0 && estimate_cost_cents(400000, 5) == 50 &&
        estimate_cost_cents(1, 5) == 1);
  json ledger = json::array({{{"kind", "einnahme"}, {"cents", 5000}, {"currency", "USD"}},
                             {{"kind", "einnahme"}, {"cents", 3000}, {"currency", "EUR"}},
                             {{"kind", "kosten"}, {"cents", 300}, {"currency", "USD"}}});
  auto cash = ledger_summary(ledger, 50);
  CHECK(cash["income"]["USD"] == 5000 && cash["income"]["EUR"] == 3000 && cash["costs_usd"] == 300 && cash["pool_usd"] == 2200);
  CHECK(should_self_fund(cash, true, 0, 100000) && !should_self_fund(cash, false, 0, 100000) &&
        !should_self_fund(cash, true, 100000 - 3600, 100000) && !should_self_fund(ledger_summary(json::array(), 50), true, 0, 100000));
  CHECK(!should_self_fund(ledger_summary(ledger, 0), true, 0, 100000));  // 0 % reinvestieren: nichts im Topf
  CHECK(pilot.status()["ledger"]["pool_usd"] == 0 && pilot.status()["ledger"]["self_funded"] == false);
  auto configured = pilot.configure(true, 70, 3.0);
  CHECK(configured["ledger"]["self_funded"] == true && configured["ledger"]["percent"] == 70 && !pilot.wants_funded_run(1000000));
  CHECK(throws([&] { pilot.configure(true, 120, 3.0); }) && throws([&] { pilot.configure(true, 50, -1.0); }));
  pilot.configure(false, 50, 5.0);

  // Strategie-Gedächtnis: Was angenommen oder bezahlt wurde, kommt zuerst; reine Ablehner fallen weg.
  json history = json::array({
      {{"status", "eingereicht"}, {"url", "https://github.com/Good/app/issues/1"}, {"pay", "bezahlt"}, {"kind", "docs"}},
      {{"status", "eingereicht"}, {"url", "https://github.com/good/app/issues/2"}, {"pay", "angenommen"}, {"kind", "docs"}},
      {{"status", "eingereicht"}, {"url", "https://github.com/bad/lib/issues/3"}, {"pay", "abgelehnt"}, {"kind", "feature"}},
      {{"status", "eingereicht"}, {"url", "https://github.com/bad/lib/issues/4"}, {"pay", "abgelehnt"}, {"kind", "feature"}},
      {{"status", "übersprungen"}, {"url", "https://github.com/x/y/issues/5"}}});
  auto strategy = learn_strategy(history);
  CHECK(strategy.repos["good/app"].paid == 1 && strategy.repos["good/app"].accepted == 1 && strategy.repos["bad/lib"].rejected == 2 &&
        strategy.repos.size() == 2 && strategy.kinds["docs"].score() == 8);
  std::vector<PaidIssue> offers{{"Neu", "https://github.com/new/one/issues/9", "$20"},
                                {"Schlecht", "https://github.com/bad/lib/issues/8", "$500"},
                                {"Bewährt", "https://github.com/GOOD/app/issues/7", "$30"}};
  auto ranked = rank_offers(offers, strategy);
  CHECK(ranked.size() == 2 && ranked[0].title == "Bewährt" && ranked[1].title == "Neu");
  auto hint = strategy_hint(strategy);
  CHECK(hint.find("accepted kinds: docs (2 von 2 angenommen)") != std::string::npos && hint.find("rejected kinds: feature (2 abgelehnt)") != std::string::npos);
  CHECK(strategy_hint(learn_strategy(json::array())).empty() && rank_offers(offers, {}).size() == 3);
  CHECK(pilot.status()["strategy"]["works"].empty() && pilot.status()["strategy"]["hint"] == "");

  CHECK(direct_call("Wo ist mein Geld?").first == "money_status" && direct_call("Hey James, wie komme ich zu meinem Geld").first == "money_status");
  CHECK(tool_allowed(default_permissions(), "money_status") && registry.get("money_status") && !registry.get("money_status")->confirm);

  // Rechte: wie die Auszahlung an Business und Web gebunden.
  CHECK(tool_allowed(default_permissions(), "start_autopilot") && !tool_allowed({{"business", true}, {"web", false}}, "start_autopilot") &&
        !tool_allowed({{"business", false}, {"web", true}}, "autopilot_status"));
  CHECK(registry.get("start_autopilot") && registry.get("start_autopilot")->confirm && !registry.get("autopilot_status")->confirm);

  // App: lokale KI ist zu schwach, ohne GitHub-Schlüssel kein Start.
  Log log;
  App app({}, log.emitter());
  CHECK(app.invoke("manage_autopilot", {{"action", "status"}})["state"] == "idle");
  try {
    app.invoke("manage_autopilot", {{"action", "start"}, {"durationSeconds", 7200}});
    CHECK(false);
  } catch (const std::exception& error) {
    CHECK(std::string(error.what()).find("zu schwach") != std::string::npos);
  }
  CHECK(app.invoke("get_bootstrap", json::object())["secrets"]["github"] == false);
  CHECK(throws([&] { app.invoke("manage_autopilot", {{"action", "fly"}}); }));
  CHECK(throws([&] { app.invoke("manage_autopilot", {{"action", "check"}}); }));
  CHECK(app.invoke("manage_autopilot", {{"action", "config"}, {"selfFunded", true}, {"percent", 40}, {"price", 2.5}})["ledger"]["percent"] == 40);
}

static void test_agents() {
  auto registry = Registry::standard();
  Db db;
  Secrets secrets;
  Confirmer yes = [](const std::string&, const std::string&) { return true; };

  // Mehrere Werkzeuge in einer Antwort: alle laufen, Ergebnisse in Aufrufreihenfolge.
  {
    ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
    auto provider = std::make_shared<FakeProvider>();
    provider->body = [](const Turn& turn, const Sink& sink) {
      if (turn.messages.back().role == "tool") {
        sink(text("Fertig."));
      } else {
        sink(call("p1", "calc", {{"expr", "2+2"}}));
        sink(call("p2", "clock"));
        sink(call("p3", "calc", {{"expr", "3*3"}}));
      }
      sink(done());
    };
    Log log;
    std::vector<Msg> history{Msg::user("Rechne")};
    run_turn(provider, registry, ctx, log.emitter(), yes, "", history, 1);
    CHECK(history.size() == 6 && history[2].tool_call_id == "p1" && history[3].tool_call_id == "p2" && history[4].tool_call_id == "p3");
    CHECK(history[2].content == "2+2 = 4" && history[4].content == "3*3 = 9" && history.back().content == "Fertig.");
  }

  // Hilfsagenten: laufen gleichzeitig, sehen delegate_tasks nicht, liefern Ergebnisse und ein Live-Panel.
  {
    std::atomic<int> saw_delegate{0};
    auto provider = std::make_shared<FakeProvider>();
    provider->body = [&](const Turn& turn, const Sink& sink) {
      if (turn.system == "SUB") {
        for (auto& spec : turn.tools) saw_delegate += spec.name == kDelegateTool;
        bool used_tool = turn.messages.back().role == "tool";
        if (!used_tool) {
          sink(call("s-" + uuid4(), "calc", {{"expr", "1+1"}}));
        } else {
          std::this_thread::sleep_for(std::chrono::milliseconds(300));
          auto& task = turn.messages.front().content;
          sink(text("Ergebnis zu " + task.substr(task.find(' ') + 1, task.find('\n') - task.find(' ') - 1)));
        }
      } else if (turn.messages.back().role == "tool") {
        sink(text("Zusammenfassung"));
      } else {
        sink(call("d1", kDelegateTool,
                  {{"tasks", {{{"title", "Wien"}, {"instructions", "Recherchiere Wien"}},
                              {{"title", "Graz"}, {"instructions", "Recherchiere Graz"}},
                              {{"title", "Linz"}, {"instructions", "Recherchiere Linz"}}}}}));
      }
      sink(done());
    };
    Log log;
    ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
    ctx.delegate = [&, base = ctx](const std::vector<SubTask>& tasks) {
      return run_subagents(provider, registry, base, log.emitter(), yes, "SUB", tasks);
    };
    std::vector<Msg> history{Msg::user("Vergleiche drei Städte")};
    auto start = std::chrono::steady_clock::now();
    run_turn(provider, registry, ctx, log.emitter(), yes, "MAIN", history, 1);
    auto elapsed = std::chrono::steady_clock::now() - start;
    CHECK(elapsed < std::chrono::milliseconds(800));  // drei × 300 ms nacheinander wären 900 ms
    CHECK(saw_delegate == 0 && history.back().content == "Zusammenfassung");
    auto& result = history[2].content;
    CHECK(result.find("## 1. Wien\nErgebnis zu Wien") != std::string::npos && result.find("## 3. Linz\nErgebnis zu Linz") != std::string::npos);
    bool live = false, finished = false, sub_activity = false;
    for (auto& e : log.events) {
      if (e["type"] == "panel" && e["kind"] == "agents") {
        live = live || e["data"]["tasks"][0]["status"] == "running";
        finished = finished || (e["data"]["tasks"].size() == 3 && std::ranges::all_of(e["data"]["tasks"], [](const json& t) {
                                  return t["status"] == "done" && !t["steps"].empty();
                                }));
      }
      if (e["type"] == "activity" && e["label"].get<std::string>().starts_with("Teilaufgabe 2: ")) sub_activity = true;
    }
    CHECK(live && finished && sub_activity && !log.has("assistant_delta", "text", "Ergebnis zu Wien"));

    // Ein Hilfsagent kann delegate_tasks auch nicht direkt aufrufen.
    auto sneaky = std::make_shared<FakeProvider>();
    sneaky->body = [](const Turn& turn, const Sink& sink) {
      if (turn.messages.back().role == "tool") sink(text(turn.messages.back().content));
      else sink(call("x1", kDelegateTool, {{"tasks", json::array({{{"title", "a"}, {"instructions", "b"}}})}}));
      sink(done());
    };
    auto results = run_subagents(sneaky, registry, ctx, log.emitter(), yes, "SUB", {{"a", "b"}});
    CHECK(results.size() == 1 && results[0].text == "Unbekanntes Tool: delegate_tasks");
  }

  // Kosten: alte Werkzeugergebnisse kürzen, Anthropic-Anfrage mit Cache-Marken.
  std::vector<Msg> long_history{Msg::user("a"), Msg::tool_result("t", std::string(5000, 'x')), Msg::tool_result("u", "kurz")};
  compact_tool_results(long_history, kOldToolResultBytes);
  CHECK(long_history[1].content.size() < kOldToolResultBytes + 40 && long_history[1].content.ends_with("[Ergebnis gekürzt]"));
  auto again = long_history[1].content;
  compact_tool_results(long_history, kOldToolResultBytes);
  CHECK(long_history[1].content == again && long_history[2].content == "kurz");
  std::vector<Msg> messages{Msg::user("Hallo")};
  std::vector<ToolSpec> specs{{"clock", "Uhr", {{"type", "object"}, {"properties", json::object()}}}};
  auto request = anthropic_request("claude-test", {"System", messages, specs});
  CHECK(request["system"][0]["cache_control"]["type"] == "ephemeral" && request["system"][0]["text"] == "System");
  CHECK(request["messages"][0]["content"][0]["text"] == "Hallo" && request["messages"][0]["content"][0]["cache_control"]["type"] == "ephemeral");
  CHECK(!anthropic_request("m", {"", messages, specs}).contains("system") &&
        anthropic_request("m", {"", messages, specs})["tools"][0].contains("cache_control"));

  // Neue Werkzeuge.
  ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
  auto run = [&](const char* name, const json& args) {
    auto tool = registry.get(name);
    validate_arguments(args, tool->parameters);
    return tool->run(args, ctx);
  };
  CHECK(run("unit_convert", {{"value", 1}, {"from", "mi"}, {"to", "km"}}).summary == "1 mi = 1,6093 km" ||
        run("unit_convert", {{"value", 1}, {"from", "mi"}, {"to", "km"}}).summary == "1 mi = 1.6093 km");
  CHECK(run("unit_convert", {{"value", 100}, {"from", "°C"}, {"to", "fahrenheit"}}).summary.find("= 212") != std::string::npos);
  CHECK(throws([&] { run("unit_convert", {{"value", 1}, {"from", "kg"}, {"to", "km"}}); }));
  CHECK(throws([&] { run("unit_convert", {{"value", -300}, {"from", "c"}, {"to", "k"}}); }));
  CHECK(run("date_calc", {{"action", "between"}, {"date", "2026-11-22"}, {"date2", "2026-12-24"}}).summary.find("32 Tage") != std::string::npos);
  CHECK(run("date_calc", {{"action", "add"}, {"date", "2026-12-30"}, {"days", 3}}).summary.find("Samstag, 02.01.2027") != std::string::npos);
  CHECK(run("date_calc", {{"action", "weekday"}, {"date", "2026-11-22"}}).summary == "Der 22.11.2026 ist ein Sonntag.");
  auto pick = run("random_pick", {{"action", "choice"}, {"options", {"Pizza", "Sushi"}}}).summary;
  CHECK(pick == "Gewählt: Pizza." || pick == "Gewählt: Sushi.");
  auto dice = run("random_pick", {{"action", "dice"}}).summary;
  CHECK(dice.starts_with("Gewürfelt: ") && dice[dice.size() - 2] >= '1' && dice[dice.size() - 2] <= '6');
  auto timer = run("set_timer", {{"minutes", 1}, {"label", "Tee"}});
  CHECK(timer.summary == "Timer läuft: 1 Minute für „Tee“." && timer.panel && timer.panel->data["mode"] == "timer");
  CHECK(throws([&] { run("read_text_file", {{"path", "C:\\Windows\\win.ini"}}); }));
  CHECK(throws([&] { run("open_file", {{"path", "C:\\Windows\\notepad.exe"}}); }));
  CHECK(registry.get("clipboard_read")->confirm && registry.get("find_files")->confirm && registry.get("open_file")->confirm &&
        !registry.get(kDelegateTool)->confirm);
  json no_pc = default_permissions();
  no_pc["pc"] = false;
  no_pc["web"] = false;
  CHECK(!tool_allowed(no_pc, "clipboard_read") && !tool_allowed(no_pc, "find_files") && !tool_allowed(no_pc, "news_headlines") &&
        tool_allowed(no_pc, "unit_convert") && tool_allowed(no_pc, kDelegateTool));
  CHECK(subagent_prompt_text("22.11.2026").find("Heute ist der 22.11.2026.") != std::string::npos);
}

static void test_reminders() {
  Db db;
  auto a = db.add_reminder("Tee", 1000), b = db.add_reminder("Wäsche", 500);
  CHECK(db.list_reminders().size() == 2 && db.list_reminders()[0]["id"] == b);
  auto due = db.take_due_reminders(800);
  CHECK(due.size() == 1 && std::get<1>(due[0]) == "Wäsche" && db.take_due_reminders(800).empty());
  CHECK(db.list_reminders().size() == 1 && !db.cancel_reminder(b) && db.cancel_reminder(a) && db.list_reminders().empty());

  auto registry = Registry::standard();
  Secrets secrets;
  ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
  auto set = registry.get("set_reminder");
  CHECK(set && !set->confirm);
  auto before = std::chrono::duration_cast<std::chrono::seconds>(std::chrono::system_clock::now().time_since_epoch()).count();
  json args = {{"text", "Nudeln abgießen"}, {"in_minutes", 10}};
  validate_arguments(args, set->parameters);
  auto made = set->run(args, ctx);
  CHECK(made.summary.find("„Nudeln abgießen“ am ") != std::string::npos && made.panel && made.panel->kind == "reminders");
  auto stored = db.list_reminders();
  CHECK(stored.size() == 1 && stored[0]["due"].get<long long>() >= before + 600 && stored[0]["due"].get<long long>() <= before + 602);
  // Eine Uhrzeit ohne Datum liegt immer in den nächsten 24 Stunden.
  set->run({{"text", "Uhrzeit"}, {"at", "00:00"}}, ctx);
  auto at = db.list_reminders().back()["due"].get<long long>();
  CHECK(at > before && at <= before + 86400);
  CHECK(throws([&] { set->run({{"text", "x"}, {"at", "2020-01-01 10:00"}}, ctx); }));
  CHECK(throws([&] { set->run({{"text", "x"}, {"at", "25:00"}}, ctx); }));
  CHECK(throws([&] { set->run({{"text", "x"}}, ctx); }));
  auto listed = registry.get("list_reminders")->run(json::object(), ctx);
  CHECK(listed.summary.find("Nudeln abgießen") != std::string::npos && listed.panel->data["reminders"].size() == 2);
  CHECK(registry.get("cancel_reminder")->run({{"id", stored[0]["id"]}}, ctx).summary.find("gelöscht") != std::string::npos);
  CHECK(!tool_allowed({{"notes", false}}, "set_reminder") && tool_allowed(default_permissions(), "set_reminder"));
  CHECK(reminder_time_text(0).find("01.01.") != std::string::npos);
}

static void test_app() {
  // Der Prompt enthält das Datum, aber keine Uhrzeit: Lokale Modelle behalten so ihren Zwischenspeicher.
  auto prompt = system_prompt_text("Anna", "22.11.2026");
  CHECK(prompt.find("Heute ist der 22.11.2026.") != std::string::npos && prompt.find("clock") != std::string::npos);
  CHECK(prompt.find(" Uhr Ortszeit") == std::string::npos);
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
  // OpenAI-Dienste nur mit passender Einstellung.
  CHECK(throws([&] { app.invoke("synthesize_speech", {{"text", "Hallo"}}); }));
  CHECK(throws([&] { app.invoke("transcribe_audio", {{"audio", "AAAA"}, {"mime", "audio/webm"}}); }));
  CHECK(throws([&] { app.invoke("start_live", {{"sdp", "v=0\r\nm=audio 9\r\n"}}); }));
  CHECK(throws([&] { app.invoke("screenshot_text", {{"image", "R0lGODlh"}}); }));
}

/// Nur mit JAMES_LIVE=1: echte Netzwerkaufrufe der Werkzeuge.
static void test_live() {
  if (!env_path(L"JAMES_LIVE")) return;
  auto registry = Registry::standard();
  Db db;
  Secrets secrets;
  ToolCtx ctx{db, secrets, "Wien", default_permissions(), "test"};
  auto page = registry.get("read_webpage")->run({{"url", "https://example.com/"}}, ctx);
  CHECK(page.panel && page.panel->data["title"] == "Example Domain");
  auto redirected = registry.get("read_webpage")->run({{"url", "https://de.wikipedia.org/wiki/Spezial:Zuf%C3%A4llige_Seite"}}, ctx);
  CHECK(redirected.summary.find("wikipedia.org/wiki/") != std::string::npos);
  CHECK(registry.get("search_web")->run({{"query", "Donau"}}, ctx).summary.find("curid=") != std::string::npos);
  CHECK(registry.get("read_wikipedia")->run({{"title", "Wien"}}, ctx).summary.find("Wien") != std::string::npos);
  auto money = registry.get("currency_convert")->run({{"amount", 10}, {"from", "eur"}, {"to", "USD"}}, ctx);
  std::printf("%s\n", money.summary.c_str());
  CHECK(money.summary.starts_with("10.00 EUR = ") && money.summary.find("EZB-Referenzkurs") != std::string::npos);
  auto news = registry.get("news_headlines")->run({{"count", 3}}, ctx);
  CHECK(news.panel && news.panel->data["hits"].size() == 3);
  std::printf("%s\n", news.summary.substr(0, 300).c_str());
}

/// Handprüfung mit echtem Ollama: `james_tests.exe --live-usage qwen3.5:4b`.
/// Stellt eine Frage über die ganze App und zeigt den gezählten Verbrauch.
static int live_usage(const std::string& model) {
  Log log;
  App app({}, log.emitter());
  auto settings = app.settings();
  settings["provider"] = "ollama";
  settings["models"]["ollama"] = model;
  app.invoke("save_settings", {{"settings", settings}});
  app.invoke("send_message", {{"text", "Erkläre in zwei Sätzen, was ein Token ist."}});
  app.wait_idle();
  for (auto& event : log.events)
    if (event["type"] == "error") std::printf("Fehler: %s\n", event["message"].dump().c_str());
  auto usage = app.invoke("local_usage", json::object());
  std::printf("%s\n", usage.dump(2).c_str());
  return usage["total"]["requests"].get<long long>() > 0 ? 0 : 1;
}

/// Handprüfung mit echtem Ollama und echter Websuche: `james_tests.exe --live-engine qwen3.5:4b`.
/// Ein ganzer Zyklus der Money Engine; zeigt Protokoll, Ideen, Produkte und Dateien.
static int live_engine(const std::string& model) {
  Log log;
  App app({}, log.emitter());
  auto settings = app.settings();
  settings["provider"] = "ollama";
  settings["models"]["ollama"] = model;
  app.invoke("save_settings", {{"settings", settings}});
  auto started = std::chrono::steady_clock::now();
  try {
    app.invoke("manage_money_engine", {{"action", "run"}});
  } catch (const std::exception& error) {
    std::printf("Start fehlgeschlagen: %s\n", error.what());
    return 1;
  }
  json status;
  std::string last;
  for (int i = 0; i < 900; ++i) {
    std::this_thread::sleep_for(std::chrono::seconds(2));
    status = app.invoke("manage_money_engine", {{"action", "status"}});
    auto step = status.value("step", "");
    if (step != last && !step.empty()) std::printf("[%llds] %s\n", static_cast<long long>(std::chrono::duration_cast<std::chrono::seconds>(std::chrono::steady_clock::now() - started).count()), step.c_str());
    last = step;
    if (!status.value("running", false) && i > 2) break;
  }
  std::printf("\nPROTOKOLL\n");
  for (auto it = status["log"].rbegin(); it != status["log"].rend(); ++it)
    std::printf("%s | %s | %s\n", (*it)["module"].get<std::string>().c_str(), (*it)["level"].get<std::string>().c_str(), (*it)["text"].get<std::string>().c_str());
  std::printf("\nIDEEN\n");
  for (auto& idea : status["ideas"]) std::printf("%s | %s\n", idea["status"].get<std::string>().c_str(), idea["data"].dump().substr(0, 600).c_str());
  std::printf("\nPRODUKTE\n");
  for (auto& p : status["products"]) {
    std::printf("%s | %s\n", p["status"].get<std::string>().c_str(), p["data"].dump().substr(0, 800).c_str());
    std::filesystem::path dir = widen(p["data"].value("folder", ""));
    std::error_code ec;
    for (auto& entry : std::filesystem::directory_iterator(dir, ec))
      std::printf("  %s (%llu Bytes)\n", narrow(entry.path().filename().wstring()).c_str(), static_cast<unsigned long long>(entry.file_size()));
  }
  std::printf("\nBERICHT\n%s\n", status.value("report", "").c_str());
  for (auto& event : log.events)
    if (event["type"] == "error") std::printf("Fehler: %s\n", event["message"].dump().c_str());
  return 0;
}

static void test_system_tools() {
  // Rechte: PowerShell nur mit eigenem Recht und PC; die übrigen neuen Werkzeuge hängen am Recht „PC“.
  auto p = default_permissions();
  CHECK(!tool_allowed(p, "run_powershell") && tool_allowed(p, "write_text_file") && tool_allowed(p, "look_at_screen") &&
        tool_allowed(p, "power_action"));
  p["shell"] = true;
  CHECK(tool_allowed(p, "run_powershell"));
  p["pc"] = false;
  CHECK(!tool_allowed(p, "run_powershell") && !tool_allowed(p, "delete_file") && !tool_allowed(p, "window_action"));
  auto registry = Registry::standard();
  for (auto name : {"list_folder", "write_text_file", "create_folder", "move_file", "delete_file", "list_windows", "window_action",
                    "set_volume", "set_brightness", "power_action", "look_at_screen", "run_powershell"}) {
    auto tool = registry.get(name);
    CHECK(tool && tool->confirm);
  }

  // Pfade: nur im Benutzerordner, nicht AppData, nicht versteckt, keine Tricks mit Endungen oder Datenströmen.
  auto home = std::filesystem::temp_directory_path() / L"james-home-test";
  std::filesystem::create_directories(home / L"Documents");
  auto at = [&](const std::wstring& rest) { return narrow((home / rest).wstring()); };
  CHECK(writable_user_path(at(L"Documents/neu/liste.md"), home) == std::filesystem::weakly_canonical(home / L"Documents/neu/liste.md"));
  CHECK(throws([&] { writable_user_path("Documents/liste.md", home); }));
  CHECK(throws([&] { writable_user_path(narrow(home.wstring()), home); }));
  CHECK(throws([&] { writable_user_path(at(L"../anderswo.txt"), home); }));
  CHECK(throws([&] { writable_user_path(at(L"AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup/x.txt"), home); }));
  CHECK(throws([&] { writable_user_path(at(L".ssh/config.txt"), home); }));
  CHECK(throws([&] { writable_user_path(at(L"Documents/notiz.txt:versteckt"), home); }));
  CHECK(throws([&] { writable_user_path(at(L"Documents/CON.txt"), home); }));
  CHECK(throws([&] { writable_user_path(at(L"Documents/start.bat."), home); }));
  CHECK(throws([&] { writable_user_path("C:/Windows/System32/x.txt", home); }));
  CHECK(writable_extension(L"a.MD") && writable_extension(L"tabelle.csv") && writable_extension(L"seite.html"));
  CHECK(!writable_extension(L"a.bat") && !writable_extension(L"a.PS1") && !writable_extension(L"a.js") && !writable_extension(L"a.exe") &&
        !writable_extension(L"a.lnk") && !writable_extension(L"ohne"));

  // Hilfen für PowerShell, Bildgröße und Konsolentext.
  CHECK(powershell_encoded("ab") == "YQBiAA==");
  CHECK(fit_size(3200, 1800, 1600) == std::pair(1600, 900) && fit_size(800, 600, 1600) == std::pair(800, 600) &&
        fit_size(100, 5000, 1600) == std::pair(32, 1600));
  CHECK(console_text("Grüße") == "Grüße" && !console_text("\x81").empty() && console_text("\x81") != "\x81");

  // Programme ohne Fenster: Ausgabe, Exit-Code und Zeitlimit samt Kindprozessen.
  auto echo = run_captured(L"cmd.exe /d /c echo hallo", home, 10000, 1000);
  CHECK(!echo.timed_out && echo.exit_code == 0 && echo.output.find("hallo") != std::string::npos);
  CHECK(run_captured(L"cmd.exe /d /c exit 3", home, 10000, 1000).exit_code == 3);
  auto started = std::chrono::steady_clock::now();
  auto slow = run_captured(L"cmd.exe /d /c ping -n 8 127.0.0.1", home, 400, 1000);
  CHECK(slow.timed_out && std::chrono::steady_clock::now() - started < std::chrono::seconds(5));
  CHECK(run_captured(L"cmd.exe /d /c echo 1234567890", home, 10000, 4).output == "1234");
  CHECK(throws([&] { run_captured(L"gibt-es-nicht-james.exe", home, 1000, 10); }));
  std::filesystem::remove_all(home);

  // Bilder aus Werkzeugergebnissen: jeder Anbieter in seiner Form, und nur in der laufenden Runde.
  std::vector<Msg> history{Msg::user("Was steht da?"), Msg::assistant("")};
  history[1].tool_calls = std::vector<ToolCall>{{"c1", "look_at_screen", json::object()}, {"c2", "clock", json::object()}};
  history.push_back(Msg::tool_result("c1", "Foto"));
  history.back().image = "QUJD";
  history.push_back(Msg::tool_result("c2", "12:00"));
  history.push_back(Msg::assistant("Da steht ABC."));
  std::string system = "s";
  std::vector<ToolSpec> none;
  Turn turn{system, history, none};
  auto openai = openai_messages(turn, true);
  CHECK(openai.size() == 7 && openai[3]["role"] == "tool" && openai[4]["role"] == "tool" && openai[5]["role"] == "user" &&
        openai[5]["content"][1]["image_url"]["url"] == "data:image/jpeg;base64,QUJD" && openai[6]["role"] == "assistant");
  CHECK(openai_messages(turn, false).size() == 6);
  auto anthropic = anthropic_request("claude", turn)["messages"];
  CHECK(anthropic[2]["content"][0]["content"][1]["source"]["data"] == "QUJD" && anthropic[2]["content"][1]["content"] == "12:00");
  auto gemini = gemini_contents(history);
  CHECK(gemini[2]["parts"].size() == 3 && gemini[2]["parts"][1].contains("functionResponse") && gemini[2]["parts"][2]["inlineData"]["data"] == "QUJD");
  auto chatgpt = chatgpt_input(history);
  bool image_after_outputs = false;
  for (size_t i = 1; i < chatgpt.size(); ++i)
    if (chatgpt[i].value("role", "") == "user" && chatgpt[i]["content"].is_array())
      image_after_outputs = chatgpt[i - 1]["type"] == "function_call_output" && chatgpt[i]["content"][1]["image_url"] == "data:image/jpeg;base64,QUJD";
  CHECK(image_after_outputs);
  compact_tool_results(history, kOldToolResultBytes);
  CHECK(!history[2].image && history[2].content.ends_with("[Bild entfernt]"));
}

int main(int argc, char** argv) {
  if (argc > 2 && std::string(argv[1]) == "--live-engine") {
    SetConsoleOutputCP(65001);
    return live_engine(argv[2]);
  }
  if (argc > 1 && std::string(argv[1]) == "--mcp-server") return mcp_test_server();
  if (argc > 2 && std::string(argv[1]) == "--live-usage") {
    SetConsoleOutputCP(65001);
    return live_usage(argv[2]);
  }
  // Handprüfung: `james_tests.exe --live-pull qwen3.5:2b` lädt über Ollama und zeigt die Fortschrittsereignisse.
  if (argc > 2 && std::string(argv[1]) == "--live-pull") {
    SetConsoleOutputCP(65001);
    Log log;
    App app({}, log.emitter());
    try {
      app.invoke("local_download", {{"provider", "ollama"}, {"model", argv[2]}});
    } catch (const std::exception& error) {
      std::printf("Fehler: %s\n", error.what());
    }
    for (auto& event : log.events)
      if (event["type"] == "download") std::printf("%s\n", event.dump().c_str());
    return 0;
  }
  SetConsoleOutputCP(65001);
  // Probelauf eines echten Werkzeugs am PC: james_tests --tool <name> <json> [anbieter]
  if (argc > 3 && std::string(argv[1]) == "--tool") {
    Db db;
    Secrets secrets;
    auto permissions = default_permissions();
    permissions["shell"] = true;
    ToolCtx ctx{db, secrets, "Wien", permissions, argc > 4 ? argv[4] : "openai"};
    auto registry = Registry::standard();
    auto tool = registry.get(argv[2]);
    if (!tool) return 2;
    try {
      auto outcome = tool->run(json::parse(argv[3]), ctx);
      std::printf("%s\n", outcome.summary.c_str());
      if (outcome.image_jpeg) {
        write_file_atomic(std::filesystem::temp_directory_path() / L"james-tool.jpg", *outcome.image_jpeg);
        std::printf("[Bild: %zu Bytes]\n", outcome.image_jpeg->size());
      }
      return 0;
    } catch (const std::exception& error) {
      std::printf("Fehler: %s\n", error.what());
      return 1;
    }
  }
  test_live();
  test_text_helpers();
  test_calc();
  test_html();
  test_settings_and_security();
  test_system_tools();
  test_local_llm();
  test_db_and_secrets();
  test_history();
  test_confirmations();
  test_turns();
  test_streaming();
  test_tools();
  test_business();
  test_oauth_and_chatgpt();
  test_google();
  test_mcp();
  test_speech_and_ocr();
  test_learning();
  test_agents();
  test_reminders();
  test_autopilot();
  test_self_learning();
  test_money_engine();
  test_app();
  std::printf("%d bestanden, %d fehlgeschlagen\n", g_passed, g_failed);
  return g_failed ? 1 : 0;
}
