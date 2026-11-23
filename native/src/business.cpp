#include "business.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <ctime>
#include <format>
#include <regex>
#include <set>

#include "http.hpp"
#include "util.hpp"

namespace james {

namespace {

constexpr size_t kMaxJobs = 16;

struct Job {
  std::string title;
  long long seconds, payout, cost;
};

struct Selection {
  long long net = 0, seconds = 0;
  unsigned mask = 0;
};

/// Jeder Auftrag höchstens einmal; höchstens 2^16 Kombinationen, unabhängig vom Budget.
void choose(const std::vector<Job>& jobs, size_t index, long long budget, Selection current, Selection& best) {
  if (current.net > best.net || (current.net == best.net && current.seconds < best.seconds)) best = current;
  for (size_t i = index; i < jobs.size(); ++i) {
    long long net = jobs[i].payout - jobs[i].cost;
    if (net > 0 && jobs[i].seconds <= budget - current.seconds)
      choose(jobs, i + 1, budget, {current.net + net, current.seconds + jobs[i].seconds, current.mask | (1u << i)}, best);
  }
}

long long integer_field(const json& object, const char* key) {
  auto it = object.find(key);
  if (it == object.end() || !it->is_number_integer()) throw Error(std::string("Ganze Zahl erwartet: ") + key);
  return it->get<long long>();
}

/// Kleinbuchstaben inklusive deutscher Umlaute.
std::string lower_de(const std::string& text) {
  auto out = to_lower_ascii(text);
  for (auto [upper, lower] : {std::pair{"Ä", "ä"}, {"Ö", "ö"}, {"Ü", "ü"}}) {
    for (size_t at = out.find(upper); at != std::string::npos; at = out.find(upper, at)) out.replace(at, 2, lower);
  }
  return out;
}

bool word_char_at(const std::string& text, size_t position) {
  if (position >= text.size()) return false;
  auto c = static_cast<unsigned char>(text[position]);
  return std::isalnum(c) || c >= 0x80;
}

std::string new_call_id() { return "call_" + uuid4(); }

void call_tool(const Sink& sink, const std::string& name, json args) {
  sink({Chunk::Kind::Call, {}, {new_call_id(), name, std::move(args)}, {}});
  sink({Chunk::Kind::Done, {}, {}, {}});
}

void say(const Sink& sink, const std::string& text) {
  sink({Chunk::Kind::Text, text, {}, {}});
  sink({Chunk::Kind::Done, {}, {}, {}});
}

bool has_tool(const Turn& turn, const char* name) {
  return std::ranges::any_of(turn.tools, [&](const ToolSpec& spec) { return spec.name == name; });
}

const std::string kAskDuration =
    "Wie lange soll ich nach bezahlten Aufträgen suchen? Du kannst zum Beispiel „45 Minuten“ oder „2 Stunden und 15 Minuten“ "
    "sagen.";

class Direct final : public Provider {
 public:
  Direct(std::string name, json args) : name_(std::move(name)), args_(std::move(args)) {}
  std::string id() const override { return "direct"; }
  void run(const Turn& turn, const Sink& sink) override {
    if (!turn.messages.empty() && turn.messages.back().role == "tool") {
      // Trefferlisten und Adressen stehen vollständig im Panel.
      auto& content = turn.messages.back().content;
      say(sink, content.substr(0, content.find('\n')));
    } else {
      call_tool(sink, name_, args_);
    }
  }

 private:
  std::string name_;
  json args_;
};

class Demo final : public Provider {
 public:
  std::string id() const override { return "mock"; }
  void run(const Turn& turn, const Sink& sink) override {
    auto& messages = turn.messages;
    std::string last;
    for (auto it = messages.rbegin(); it != messages.rend(); ++it)
      if (it->role == "user") {
        last = lower_de(it->content);
        break;
      }
    auto previous = messages.size() >= 2 ? &messages[messages.size() - 2] : nullptr;
    // Antwort auf ein bereits ausgeführtes Werkzeug: kurz zusammenfassen.
    if (!messages.empty() && messages.back().role == "tool") {
      bool business = previous && previous->tool_calls && std::ranges::any_of(*previous->tool_calls, [](const ToolCall& call) {
                        return call.name == "earning_research" || call.name == "payout_options";
                      });
      say(sink, business ? messages.back().content : "Hier ist das Ergebnis.");
      return;
    }
    auto has = [&](const char* word) { return last.find(word) != std::string::npos; };
    bool money = has("geld") && (has("verdien") || has("ranhol") || has("ran hol") || has("so viel geld wie möglich"));
    if (has("auszahl") || (has("zahl") && has("geld") && has(" aus"))) {
      if (has_tool(turn, "payout_options")) return call_tool(sink, "payout_options", json::object());
      return say(sink, "Aktiviere Business und Web & Wetter für die Auszahlungswege.");
    }
    bool follow_up = previous && previous->role == "assistant" && previous->content == kAskDuration;
    bool topic = has("auftragsrecherche") || has("auftragssuche") || has("bezahlten aufträgen") || has("bezahlte aufträge");
    auto duration = spoken_duration(last);
    if (topic || money || (follow_up && duration)) {
      if (!has_tool(turn, "earning_research")) return say(sink, "Aktiviere Business in den Einstellungen für die Auftragssuche.");
      if (has("stopp") || has("beende") || has("abbrechen")) return call_tool(sink, "earning_research", {{"action", "stop"}});
      if (topic && (has("status") || has("stand") || has("zeig"))) return call_tool(sink, "earning_research", {{"action", "status"}});
      if (duration) return call_tool(sink, "earning_research", {{"action", "start"}, {"duration_seconds", *duration}});
      return say(sink, kAskDuration);
    }
    if (has("wetter") && has_tool(turn, "get_weather"))
      return call_tool(sink, "get_weather", {{"city", has("wien") ? "Wien" : ""}});
    // „Merk dir, dass …“ geht mit dem Rest des Satzes an das Gedächtnis.
    if (auto at = last.find("merk dir"); at != std::string::npos && has_tool(turn, "remember")) {
      auto fact = last.substr(at + 8);
      fact.erase(0, fact.find_first_not_of(",: "));
      if (starts_with(fact, "dass ")) fact.erase(0, 5);
      fact = trim(fact);
      if (!fact.empty()) return call_tool(sink, "remember", {{"fact", fact}});
    }
    say(sink, "Alles klar — Mock-Modus aktiv.");
  }
};

}  // namespace

json plan_paid_work(const json& request) {
  if (!request.is_object()) throw Error("Ungültige Anfrage.");
  long long budget = integer_field(request, "budget_seconds");
  if (budget <= 0) throw Error("Das Zeitbudget muss positiv sein.");
  auto currency = request.value("currency", "");
  if (currency != "EUR" && currency != "USD" && currency != "GBP" && currency != "CHF")
    throw Error("Alle Beträge müssen in derselben unterstützten Währung vorliegen.");
  auto list = request.value("jobs", json());
  if (!list.is_array() || list.empty() || list.size() > kMaxJobs) throw Error("Bitte 1 bis 16 unabhängige Aufträge angeben.");
  std::vector<Job> jobs;
  for (auto& item : list) {
    if (!item.is_object()) throw Error("Ungültiger Auftrag.");
    Job job{item.value("title", ""), integer_field(item, "seconds"), integer_field(item, "payout_cents"), integer_field(item, "cost_cents")};
    if (trim(job.title).empty() || utf8_length(job.title) > 200 || job.seconds <= 0)
      throw Error("Jeder Auftrag braucht einen Titel und einen positiven Zeitaufwand.");
    for (auto cents : {job.payout, job.cost})
      if (cents < 0 || cents > 1000000000000LL) throw Error("Vergütung und Kosten müssen gültige, nichtnegative Centbeträge sein.");
    jobs.push_back(std::move(job));
  }
  Selection best;
  choose(jobs, 0, budget, {}, best);
  json chosen = json::array();
  for (size_t i = 0; i < jobs.size(); ++i)
    if (best.mask & (1u << i))
      chosen.push_back({{"title", jobs[i].title}, {"seconds", jobs[i].seconds}, {"net_cents", jobs[i].payout - jobs[i].cost}});
  return {{"currency", currency},          {"net_cents", best.net},
          {"used_seconds", best.seconds},  {"budget_seconds", budget},
          {"remaining_seconds", budget - best.seconds}, {"chosen", chosen}};
}

std::vector<PaidIssue> paid_offers(const json& response) {
  static const std::regex reward(
      R"((?:\$|€|£)\s*[0-9]+(?:[.,][0-9]+)*k?\b(?:\s+USDC\b)?|\b(?:USD|EUR|GBP|CHF)\s*[0-9]+(?:[.,][0-9]+)*\b|\b[0-9]+(?:[.,][0-9]+)*\s*(?:USD\b|EUR\b|GBP\b|CHF\b|€|£))",
      std::regex::icase);
  static const std::regex issue_url(R"(^https://github\.com/[A-Za-z0-9_-]+/[A-Za-z0-9_.-]+/issues/[1-9][0-9]*$)");
  static const std::set<std::string> closed{"delivered",        "reward claimed",  "bounty claimed",
                                            "bounty paid",      "bounty cancelled", "bounty withdrawn"};
  auto items = response.is_object() ? response.value("items", json()) : json();
  if (!items.is_array()) throw Error("GitHub lieferte keine Trefferliste.");
  std::vector<PaidIssue> hits;
  std::set<std::string> seen;
  for (auto& item : items) {
    if (!item.is_object()) continue;
    auto url = item.value("html_url", "");
    auto title = item.value("title", "");
    if (!std::regex_match(url, issue_url) || trim(title).empty()) continue;
    std::vector<std::string> labels;
    for (auto& label : item.value("labels", json::array()))
      if (label.is_object() && label.contains("name") && label["name"].is_string()) labels.push_back(label["name"].get<std::string>());
    if (std::ranges::any_of(labels, [&](const std::string& l) { return closed.count(to_lower_ascii(l)) > 0; })) continue;
    // Eine markierte Prämie ist genauer als ein Preis im Titel.
    std::vector<std::string> sources;
    for (auto& l : labels) {
      auto lower = to_lower_ascii(l);
      if (lower.find("bounty") != std::string::npos || lower.find("reward") != std::string::npos) sources.push_back(l);
    }
    sources.push_back(title);
    sources.insert(sources.end(), labels.begin(), labels.end());
    std::optional<std::string> found;
    for (auto& source : sources) {
      std::smatch match;
      if (std::regex_search(source, match, reward)) {
        found = match.str();
        break;
      }
    }
    if (!found || !seen.insert(url).second) continue;
    hits.push_back({utf8_prefix(title, 200), url, *found});
  }
  return hits;
}

std::vector<PaidIssue> opire_offers(const json& response) {
  static const std::regex issue_url(R"(^https://github\.com/[A-Za-z0-9_-]+/[A-Za-z0-9_.-]+/issues/[1-9][0-9]*$)");
  std::vector<PaidIssue> out;
  if (!response.is_array()) return out;
  for (const auto& item : response) {
    if (!item.is_object() || item.value("platform", "") != "GitHub") continue;
    auto url = item.value("url", "");
    auto title = trim(item.value("title", ""));
    if (!std::regex_match(url, issue_url) || title.empty()) continue;
    auto busy = [&](const char* key) { return item.contains(key) && item[key].is_array() && !item[key].empty(); };
    if (busy("claimerUsers") || busy("tryingUsers")) continue;
    auto price = item.value("pendingPrice", json::object());
    if (!price.is_object() || price.value("unit", "") != "USD_CENT" || !price["value"].is_number_integer()) continue;
    auto cents = price["value"].get<long long>();
    if (cents <= 0) continue;
    out.push_back({utf8_prefix(title, 200), url, cents % 100 ? std::format("${}.{:02}", cents / 100, cents % 100) : std::format("${}", cents / 100),
                   "Opire", ""});
  }
  return out;
}

std::vector<PaidIssue> superteam_offers(const json& response, const std::string& now_iso) {
  static const std::regex slug(R"(^[a-z0-9-]{1,120}$)");
  std::vector<PaidIssue> out;
  if (!response.is_array()) return out;
  for (const auto& item : response) {
    if (!item.is_object() || item.value("type", "") != "bounty" || item.value("status", "") != "OPEN") continue;
    if (item.value("isWinnersAnnounced", false)) continue;
    auto deadline = item.contains("deadline") && item["deadline"].is_string() ? item["deadline"].get<std::string>() : "";
    if (deadline.size() < 10 || deadline <= now_iso) continue;
    auto name = item.value("slug", "");
    auto title = trim(item.value("title", ""));
    if (!std::regex_match(name, slug) || title.empty() || !item["rewardAmount"].is_number()) continue;
    auto amount = item["rewardAmount"].get<double>();
    auto token = item.value("token", "");
    if (amount <= 0 || token.empty() || token.size() > 12) continue;
    long long submissions = 0;
    if (item.contains("_count") && item["_count"].is_object() && item["_count"].contains("Submission") && item["_count"]["Submission"].is_number_integer())
      submissions = item["_count"]["Submission"].get<long long>();
    auto note = std::format("Wettbewerb, nur Gewinner werden bezahlt · {} Einreichungen · bis {}.{}.", submissions, deadline.substr(8, 2), deadline.substr(5, 2));
    out.push_back({utf8_prefix(title, 200), "https://superteam.fun/earn/listing/" + name,
                   std::format("{} {}", static_cast<long long>(std::llround(amount)), token), "Superteam Earn", note});
  }
  return out;
}

std::vector<PaidIssue> search_other_offers(int timeout_ms) {
  std::vector<PaidIssue> out;
  try {
    auto response = http({.url = "https://superteam.fun/api/listings?type=bounty&take=40",
                          .headers = {{"User-Agent", "James-Desktop"}, {"Accept", "application/json"}},
                          .timeout_ms = timeout_ms});
    if (response.ok()) {
      std::time_t now = std::time(nullptr);
      std::tm utc{};
      gmtime_s(&utc, &now);
      char iso[32];
      std::strftime(iso, sizeof iso, "%Y-%m-%dT%H:%M:%S", &utc);
      out = superteam_offers(json::parse(response.body, nullptr, false), iso);
    }
  } catch (const std::exception&) {
    // Quelle nicht erreichbar: die übrigen Treffer bleiben.
  }
  return out;
}

std::vector<PaidIssue> search_paid_issues(int timeout_ms) {
  // Mehrere Kennzeichnungen: allgemeine Prämien und die von Algora („💎 Bounty“). Eine fehlgeschlagene
  // Zusatzsuche verwirft die Treffer der anderen nicht.
  static const char* const queries[] = {"is:issue is:open no:assignee label:bounty", "is:issue is:open no:assignee label:\"💎 Bounty\""};
  std::vector<PaidIssue> hits;
  std::set<std::string> seen;
  std::optional<std::string> failure;
  for (auto query : queries) {
    auto response = http({.url = "https://api.github.com/search/issues" + query_string({{"q", query}, {"sort", "updated"}, {"per_page", "50"}}),
                          .headers = {{"User-Agent", "James-Desktop"}, {"Accept", "application/vnd.github+json"}},
                          .timeout_ms = timeout_ms});
    if (!response.ok()) {
      failure = "GitHub antwortet mit HTTP " + std::to_string(response.status) + ".";
      continue;
    }
    for (auto& hit : paid_offers(json::parse(response.body, nullptr, false)))
      if (seen.insert(hit.url).second) hits.push_back(std::move(hit));
  }
  // Opire: weitere GitHub-Prämien mit genauem Betrag, die nicht immer als „bounty“ markiert sind.
  try {
    auto response = http({.url = "https://api.opire.dev/rewards", .headers = {{"User-Agent", "James-Desktop"}, {"Accept", "application/json"}},
                          .timeout_ms = timeout_ms});
    if (response.ok())
      for (auto& hit : opire_offers(json::parse(response.body, nullptr, false)))
        if (seen.insert(hit.url).second) hits.push_back(std::move(hit));
  } catch (const std::exception&) {
  }
  if (hits.empty() && failure) throw Error(*failure);
  return hits;
}

std::string research_summary(const json& status) {
  auto state = status.value("state", "idle");
  std::string text = state == "running"    ? "läuft bei geöffnetem James"
                     : state == "paused"   ? "pausiert, weil die Websuche ausgeschaltet ist"
                     : state == "stopped"  ? "ist gestoppt"
                     : state == "finished" ? "ist beendet"
                                           : "";
  if (text.empty()) return "Bisher kein Rechercheauftrag.";
  std::string lines = "Die Auftragssuche " + text + ".";
  if (status.contains("deadline") && status["deadline"].is_number_integer()) {
    std::time_t end = status["deadline"].get<long long>();
    std::tm local{};
    if (localtime_s(&local, &end) == 0) {
      char buffer[64];
      std::strftime(buffer, sizeof buffer, "%d.%m.%Y um %H:%M:%S", &local);
      lines += std::string("\nGeplantes Ende am ") + buffer + ".";
    }
  }
  auto issue = status.value("issue", "");
  auto legacy = status.value("legacy_report", "");
  if (!issue.empty()) lines += "\n" + issue;
  if (!legacy.empty()) lines += "\n" + legacy;
  auto hits = status.value("hits", json::array());
  for (auto& hit : hits)
    lines += "\n" + hit.value("reward", "") + " · " + hit.value("title", "") + "\n" + hit.value("url", "");
  if (hits.empty() && legacy.empty() && issue.empty())
    lines += (!status.contains("checked") || status["checked"].is_null()) ? "\nBisher keine abgeschlossene Abfrage." : "\nKeine passenden Treffer in der letzten Abfrage.";
  return lines;
}

std::optional<long long> spoken_duration(const std::string& text) {
  static const std::regex part(
      "(-?[0-9]+(?:[.,][0-9]+)?|anderthalb|eineinhalb|dreiviertel|viertel|halbe[nrs]?|eine[nrm]?|eins?|zwei|drei|vier|"
      "fünfzehn|fünf|sechs|sieben|acht|neun|zehn|elf|zwölf|zwanzig|dreißig)\\s*"
      "(sekunden?|sek|stunden?|std|minuten?|min|tagen?|tag|wochen?|[smhw])");
  static const std::vector<std::pair<std::string, double>> words{
      {"zwei", 2},  {"drei", 3},     {"vier", 4},      {"fünfzehn", 15}, {"fünf", 5},       {"sechs", 6},  {"sieben", 7},
      {"acht", 8},  {"neun", 9},     {"zehn", 10},     {"elf", 11},      {"zwölf", 12},     {"zwanzig", 20}, {"dreißig", 30}};
  double total = 0;
  std::optional<size_t> previous;
  size_t cursor = 0;
  while (cursor < text.size()) {
    std::smatch match;
    auto begin = text.cbegin() + static_cast<std::ptrdiff_t>(cursor);
    if (!std::regex_search(begin, text.cend(), match, part)) break;
    size_t start = cursor + static_cast<size_t>(match.position(0));
    size_t end = start + static_cast<size_t>(match.length(0));
    if (word_char_at(text, end) && !std::isdigit(static_cast<unsigned char>(text[end]))) {
      // Eine kurze Einheit kann der Anfang des nächsten Worts sein, etwa das h in „eine halbe“.
      cursor = start + 1;
      while (cursor < text.size() && (static_cast<unsigned char>(text[cursor]) & 0xC0) == 0x80) ++cursor;
      continue;
    }
    cursor = end;
    if (previous) {
      auto between = trim(text.substr(*previous, start - *previous));
      if (!between.empty() && between != "und" && between != ",") return std::nullopt;
    } else {
      auto before = trim(text.substr(0, start));
      if (before.ends_with("minus")) return std::nullopt;
      if (start > 0 && word_char_at(text, start - 1)) continue;
    }
    auto number_text = match.str(1);
    double number = -1;
    if (number_text == "anderthalb" || number_text == "eineinhalb") number = 1.5;
    else if (number_text == "dreiviertel") number = 0.75;
    else if (number_text == "viertel") number = 0.25;
    else if (number_text.starts_with("halb")) number = 0.5;
    else if (number_text.starts_with("ein")) number = 1;
    else {
      for (auto& [word, value] : words)
        if (number_text == word) number = value;
      if (number < 0) {
        std::replace(number_text.begin(), number_text.end(), ',', '.');
        try {
          number = std::stod(number_text);
        } catch (...) {
          return std::nullopt;
        }
      }
    }
    if (number < 0) return std::nullopt;
    auto unit = match.str(2);
    double scale = unit[0] == 'w' ? 604800 : unit[0] == 't' ? 86400 : unit[0] == 'h' ? 3600 : unit.starts_with("st") ? 3600
                   : unit[0] == 'm' ? 60 : 1;
    total += number * scale;
    previous = end;
  }
  if (total < 1 || total >= 9.2e18) return std::nullopt;
  return static_cast<long long>(std::llround(total));
}

std::shared_ptr<Provider> direct_command(const std::string& text) {
  static const std::regex two_hours(
      "^(?:hol(?:e)?|verdien(?:e)?) in (?:den nächsten )?(?:2\\s*h|(?:2|zwei) stunden) so viel geld wie möglich(?: ran)?$");
  auto normalized = lower_de(collapse_spaces(trim(text)));
  while (!normalized.empty() && (normalized.back() == '.' || normalized.back() == '?' || normalized.back() == '!')) normalized.pop_back();
  normalized = trim(normalized);
  for (auto prefix : {"hey james, ", "james, "})
    if (normalized.starts_with(prefix)) {
      normalized = normalized.substr(std::string(prefix).size());
      break;
    }
  if (normalized == "status der auftragssuche" || normalized == "wie läuft die auftragssuche")
    return std::make_shared<Direct>("earning_research", json{{"action", "status"}});
  if (normalized == "stoppe die auftragssuche" || normalized == "auftragssuche stoppen" || normalized == "beende die auftragssuche")
    return std::make_shared<Direct>("earning_research", json{{"action", "stop"}});
  if (normalized == "money engine" || normalized == "zeig die money engine" || normalized == "geschäft" || normalized == "mein geschäft")
    return std::make_shared<Direct>("money_engine", json{{"action", "status"}});
  if (normalized == "money engine starten" || normalized == "starte die money engine" || normalized == "geschäft starten")
    return std::make_shared<Direct>("money_engine", json{{"action", "run"}});
  if (normalized == "wo ist mein geld" || normalized == "wie komme ich zu meinem geld" || normalized == "geld status" ||
      normalized == "geldstatus" || normalized == "wie komme ich an mein geld" || normalized == "wann bekomme ich mein geld")
    return std::make_shared<Direct>("money_status", json::object());
  if (normalized == "wie kann ich mein geld auszahlen" || normalized == "zahl mein geld aus" || normalized == "zahle mein geld aus")
    return std::make_shared<Direct>("payout_options", json::object());
  // „Autopilot 2h“, „Starte den Autopilot für 20 Minuten“: Start mit Freigabe, sonst Stand oder Stopp.
  if (normalized.find("autopilot") != std::string::npos) {
    if (normalized.find("stopp") != std::string::npos || normalized.find("beende") != std::string::npos)
      return std::make_shared<Direct>("autopilot_status", json{{"action", "stop"}});
    if (auto seconds = spoken_duration(normalized)) return std::make_shared<Direct>("start_autopilot", json{{"duration_seconds", *seconds}});
    if (normalized == "autopilot" || normalized.starts_with("status") || normalized.starts_with("wie läuft"))
      return std::make_shared<Direct>("autopilot_status", json{{"action", "status"}});
  }
  if (std::regex_match(normalized, two_hours))
    return std::make_shared<Direct>("earning_research", json{{"action", "start"}, {"duration_seconds", 7200}});
  return nullptr;
}

std::shared_ptr<Provider> demo_provider() { return std::make_shared<Demo>(); }

}  // namespace james
