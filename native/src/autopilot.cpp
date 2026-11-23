#include "autopilot.hpp"

#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <format>
#include <regex>

#include "http.hpp"
#include "util.hpp"

namespace james {

namespace {

long long unix_now() {
  using namespace std::chrono;
  return duration_cast<seconds>(system_clock::now().time_since_epoch()).count();
}

/// Ruft die GitHub-API mit dem Schlüssel des Nutzers. `target` = Pfad ab api.github.com oder volle URL.
HttpResponse github(const std::string& method, const std::string& target, const std::string& token, const json& body = nullptr,
                    const char* accept = "application/vnd.github+json", size_t max_bytes = 4 * 1024 * 1024) {
  HttpRequest request{.method = method,
                      .url = target.starts_with("https://") ? target : "https://api.github.com" + target,
                      .headers = {{"User-Agent", "James-Desktop"},
                                  {"Accept", accept},
                                  {"Authorization", "Bearer " + token},
                                  {"X-GitHub-Api-Version", "2022-11-28"}},
                      .timeout_ms = 30000,
                      .max_bytes = max_bytes};
  if (!body.is_null()) {
    request.headers.push_back({"Content-Type", "application/json"});
    request.body = body.dump();
  }
  return http(request);
}

json github_json(const std::string& method, const std::string& target, const std::string& token, const json& body = nullptr) {
  auto response = github(method, target, token, body);
  if (response.status == 401) throw Error("GitHub hat den Zugang abgelehnt. Bitte den GitHub-Schlüssel in den Einstellungen prüfen.");
  if (!response.ok()) {
    auto parsed = json::parse(response.body, nullptr, false);
    auto message = parsed.is_object() ? parsed.value("message", "") : "";
    throw Error("GitHub antwortet mit HTTP " + std::to_string(response.status) + (message.empty() ? "" : " (" + clip(message, 200) + ")") + ".");
  }
  auto parsed = json::parse(response.body, nullptr, false);
  if (parsed.is_discarded()) throw Error("GitHub hat keine gültige Antwort geliefert.");
  return parsed;
}

std::string text_field(const json& object, const char* key) {
  auto it = object.find(key);
  return it != object.end() && it->is_string() ? it->get<std::string>() : "";
}

bool safe_path(const std::string& path) {
  if (path.empty() || path.size() > 300 || path.front() == '/' || path.find('\\') != std::string::npos || has_control(path)) return false;
  if (path.starts_with(".github/") || path.starts_with(".git/")) return false;
  size_t start = 0;
  while (start <= path.size()) {
    auto end = path.find('/', start);
    auto part = path.substr(start, end == std::string::npos ? std::string::npos : end - start);
    if (part.empty() || part == "." || part == "..") return false;
    if (end == std::string::npos) break;
    start = end + 1;
  }
  return true;
}

size_t count_occurrences(const std::string& text, const std::string& needle) {
  size_t count = 0;
  for (size_t at = text.find(needle); at != std::string::npos; at = text.find(needle, at + 1)) ++count;
  return count;
}

const char* const kSystem =
    "You are a careful, experienced open-source developer. You only propose changes you are sure about. "
    "Reply with exactly one JSON object and nothing else.";

std::string issue_block(const IssueRef& ref, const std::string& title, const std::string& reward, const std::string& body) {
  return std::format("Repository: {}/{}\nIssue #{}: {}\nReward: {}\n\nIssue text:\n{}\n", ref.owner, ref.repo, ref.number, title,
                     reward.empty() ? "unknown" : reward, clip(body.empty() ? "(empty)" : body, 6000));
}

}  // namespace

std::optional<IssueRef> parse_issue_url(const std::string& url) {
  static const std::regex pattern(R"(^https://github\.com/([A-Za-z0-9-]{1,39})/([A-Za-z0-9._-]{1,100})/issues/([0-9]{1,9})/?$)");
  std::smatch match;
  if (!std::regex_match(url, match, pattern)) return std::nullopt;
  if (match[2].str() == "." || match[2].str() == "..") return std::nullopt;
  return IssueRef{match[1].str(), match[2].str(), std::stoll(match[3].str())};
}

json extract_json(const std::string& text) {
  auto open = text.find('{');
  if (open == std::string::npos) throw Error("Die KI hat kein JSON geliefert.");
  // Vom ersten „{“ an das längste gültige Objekt suchen; Text danach (etwa ```) wird ignoriert.
  for (auto close = text.rfind('}'); close != std::string::npos && close > open; close = text.rfind('}', close - 1)) {
    auto parsed = json::parse(text.substr(open, close - open + 1), nullptr, false);
    if (parsed.is_object()) return parsed;
    if (close == 0) break;
  }
  throw Error("Die KI hat kein gültiges JSON geliefert.");
}

std::vector<Edit> parse_edits(const json& plan, const std::set<std::string>& allowed) {
  auto it = plan.find("edits");
  if (it == plan.end() || !it->is_array()) throw Error("Die KI hat keine Änderungen geliefert.");
  if (it->size() > kAutopilotMaxEdits) throw Error("Zu viele Änderungen für einen kleinen Auftrag.");
  std::vector<Edit> edits;
  std::set<std::string> files;
  for (const auto& item : *it) {
    if (!item.is_object()) throw Error("Ungültige Änderung.");
    Edit edit{text_field(item, "path"), text_field(item, "find"), text_field(item, "replace")};
    if (!safe_path(edit.path) || !allowed.contains(edit.path)) throw Error("Die KI wollte eine nicht freigegebene Datei ändern: " + clip(edit.path, 120));
    if (edit.find.empty()) throw Error("Eine Änderung hat keinen Suchtext.");
    if (edit.find == edit.replace) continue;
    files.insert(edit.path);
    edits.push_back(std::move(edit));
  }
  if (files.size() > kAutopilotMaxFiles) throw Error("Zu viele Dateien für einen kleinen Auftrag.");
  return edits;
}

std::string apply_edits(std::string content, const std::vector<Edit>& edits) {
  for (const auto& edit : edits) {
    auto found = count_occurrences(content, edit.find);
    if (found != 1) throw Error(found == 0 ? "Ein Suchtext kommt in " + edit.path + " nicht vor." : "Ein Suchtext ist in " + edit.path + " nicht eindeutig.");
    content.replace(content.find(edit.find), edit.find.size(), edit.replace);
  }
  return content;
}

std::string encode_repo_path(const std::string& path) {
  std::string out;
  size_t start = 0;
  while (true) {
    auto end = path.find('/', start);
    out += url_encode(path.substr(start, end == std::string::npos ? std::string::npos : end - start));
    if (end == std::string::npos) break;
    out += '/';
    start = end + 1;
  }
  return out;
}

std::string pr_body(const IssueRef& issue, const std::string& summary) {
  return std::format(
      "{}\n\nFixes #{}\n\n/claim #{}\n\n---\n"
      "This pull request was prepared with AI assistance by James (autopilot) and checked automatically before submission. "
      "Please review it carefully; feedback is welcome.",
      trim(summary), issue.number, issue.number);
}

std::string autopilot_summary(const json& status) {
  auto state = status.value("state", "idle");
  std::string text = state == "running"    ? "Der Autopilot arbeitet."
                     : state == "stopped"  ? "Der Autopilot ist gestoppt."
                     : state == "finished" ? "Der Autopilot ist fertig."
                                           : "Der Autopilot lief noch nicht.";
  if (state == "running" && status.contains("deadline") && status["deadline"].is_number_integer()) {
    auto left = std::max<long long>(0, status["deadline"].get<long long>() - unix_now());
    text += std::format(" Noch {} Minuten.", (left + 59) / 60);
  }
  auto step = status.value("step", "");
  if (!step.empty()) text += " Aktuell: " + step;
  text += std::format(" Eingereicht: {} von höchstens {}.", status.value("submitted", 0), status.value("limit", kAutopilotMaxSubmissions));
  for (const auto& r : status.value("results", json::array())) {
    if (!r.is_object() || r.value("status", "") != "eingereicht") continue;
    text += "\n- " + r.value("title", "") + " (" + r.value("reward", "") + "): " + r.value("pr", "");
  }
  return text;
}

std::optional<std::pair<long long, std::string>> parse_money(const std::string& reward) {
  static const std::regex prefixed(R"((\$|€|£)\s*([0-9]+(?:[.,][0-9]+)?)\s*(k)?)", std::regex::icase);
  static const std::regex suffixed(R"(([0-9]+(?:[.,][0-9]+)?)\s*(k)?\s*(USDC|USDG|USDT|USD|EUR|GBP|CHF|€|£))", std::regex::icase);
  static const std::regex leading(R"((USD|EUR|GBP|CHF)\s*([0-9]+(?:[.,][0-9]+)?))", std::regex::icase);
  std::smatch m;
  std::string number, unit;
  bool thousand = false;
  if (std::regex_search(reward, m, prefixed)) {
    unit = m[1].str(); number = m[2].str(); thousand = m[3].matched;
  } else if (std::regex_search(reward, m, leading)) {
    unit = m[1].str(); number = m[2].str();
  } else if (std::regex_search(reward, m, suffixed)) {
    number = m[1].str(); thousand = m[2].matched; unit = m[3].str();
  } else {
    return std::nullopt;
  }
  // „1,234“ und „1.234“ mit drei Nachkommastellen sind Tausender, sonst Dezimalstellen.
  auto sep = number.find_first_of(".,");
  if (sep != std::string::npos && number.size() - sep - 1 == 3) number.erase(sep, 1);
  else if (sep != std::string::npos) number[sep] = '.';
  double value = std::stod(number) * (thousand ? 1000 : 1);
  auto upper = to_lower_ascii(unit);
  std::string currency = unit == "$" || upper.starts_with("usd") ? "USD" : unit == "€" || upper == "eur" ? "EUR" : unit == "£" || upper == "gbp" ? "GBP"
                         : upper == "chf"                                       ? "CHF" : "";
  if (currency.empty() || value <= 0 || value > 1e7) return std::nullopt;
  return std::pair{static_cast<long long>(std::llround(value * 100)), currency};
}

json ledger_summary(const json& entries, int percent) {
  json income = json::object();
  long long costs = 0;
  if (entries.is_array())
    for (const auto& e : entries) {
      if (!e.is_object()) continue;
      auto cents = e.value("cents", 0LL);
      if (cents <= 0) continue;
      if (e.value("kind", "") == "einnahme") income[e.value("currency", "USD")] = income.value(e.value("currency", "USD"), 0LL) + cents;
      else if (e.value("kind", "") == "kosten") costs += cents;
    }
  long long usd = income.value("USD", 0LL);
  return {{"income", income}, {"costs_usd", costs}, {"pool_usd", usd * std::clamp(percent, 0, 100) / 100 - costs}};
}

bool should_self_fund(const json& summary, bool enabled, long long last_start, long long now) {
  if (!enabled || !summary.is_object()) return false;
  auto income = summary.value("income", json::object());
  bool earned = income.is_object() && std::ranges::any_of(income.items(), [](const auto& item) { return item.value().is_number_integer() && item.value().template get<long long>() > 0; });
  return earned && summary.value("pool_usd", 0LL) > 0 && now - last_start >= 20 * 3600;
}

long long estimate_cost_cents(long long characters, double price_per_million) {
  if (characters <= 0 || price_per_million <= 0) return 0;
  return static_cast<long long>(std::ceil(static_cast<double>(characters) / 4.0 / 1e6 * price_per_million * 100.0));
}

Strategy learn_strategy(const json& results) {
  Strategy strategy;
  if (!results.is_array()) return strategy;
  for (const auto& r : results) {
    if (!r.is_object() || r.value("status", "") != "eingereicht") continue;
    auto issue = parse_issue_url(r.value("url", ""));
    auto pay = r.value("pay", "");
    auto add = [&](Track& t) {
      ++t.sent;
      if (pay == "angenommen") ++t.accepted;
      if (pay == "bezahlt") ++t.paid;
      if (pay == "abgelehnt") ++t.rejected;
    };
    if (issue) add(strategy.repos[to_lower_ascii(issue->owner + "/" + issue->repo)]);
    if (auto kind = r.value("kind", ""); !kind.empty()) add(strategy.kinds[kind]);
  }
  return strategy;
}

std::vector<PaidIssue> rank_offers(std::vector<PaidIssue> offers, const Strategy& strategy) {
  auto track = [&](const PaidIssue& offer) -> Track {
    auto issue = parse_issue_url(offer.url);
    if (!issue) return {};
    auto it = strategy.repos.find(to_lower_ascii(issue->owner + "/" + issue->repo));
    return it == strategy.repos.end() ? Track{} : it->second;
  };
  std::erase_if(offers, [&](const PaidIssue& offer) {
    auto t = track(offer);
    return t.rejected >= 2 && t.accepted + t.paid == 0;
  });
  std::ranges::stable_sort(offers, [&](const PaidIssue& a, const PaidIssue& b) { return track(a).score() > track(b).score(); });
  return offers;
}

std::string strategy_hint(const Strategy& strategy) {
  std::string good, bad;
  for (const auto& [kind, t] : strategy.kinds) {
    if (t.accepted + t.paid > 0) good += std::format("{}{} ({} von {} angenommen)", good.empty() ? "" : ", ", kind, t.accepted + t.paid, t.sent);
    else if (t.rejected > 0) bad += std::format("{}{} ({} abgelehnt)", bad.empty() ? "" : ", ", kind, t.rejected);
  }
  if (good.empty() && bad.empty()) return "";
  std::string text = "\nExperience from earlier submissions:";
  if (!good.empty()) text += " accepted kinds: " + good + ".";
  if (!bad.empty()) text += " rejected kinds: " + bad + ". Be extra strict with these.";
  return text + "\n";
}

std::optional<IssueRef> parse_pull_url(const std::string& url) {
  static const std::regex pattern(R"(^https://github\.com/([A-Za-z0-9-]{1,39})/([A-Za-z0-9._-]{1,100})/pull/([0-9]{1,9})/?$)");
  std::smatch match;
  if (!std::regex_match(url, match, pattern) || match[2].str() == "." || match[2].str() == "..") return std::nullopt;
  return IssueRef{match[1].str(), match[2].str(), std::stoll(match[3].str())};
}

std::string payment_stage(const json& pull, const json& issue_comments, const std::string& login) {
  if (!pull.is_object()) return "offen";
  bool merged = pull.value("merged", false) || (pull.contains("merged_at") && pull["merged_at"].is_string());
  if (!merged) return pull.value("state", "open") == "closed" ? "abgelehnt" : "offen";
  // Algora meldet eine Auszahlung als Kommentar seines Bots im Issue und nennt den Empfänger.
  static const std::regex paid(R"(award|reward|paid|payout|ausgezahlt)", std::regex::icase);
  auto who = "@" + to_lower_ascii(login);
  if (!login.empty() && issue_comments.is_array())
    for (const auto& comment : issue_comments) {
      if (!comment.is_object() || !comment.contains("user") || !comment["user"].is_object()) continue;
      auto author = to_lower_ascii(text_field(comment["user"], "login"));
      auto body = text_field(comment, "body");
      if (author.find("algora") != std::string::npos && std::regex_search(body, paid) && to_lower_ascii(body).find(who) != std::string::npos)
        return "bezahlt";
    }
  return "angenommen";
}

std::string money_summary(const json& status) {
  std::vector<json> sent;
  for (const auto& r : status.value("results", json::array()))
    if (r.is_object() && r.value("status", "") == "eingereicht") sent.push_back(r);
  if (sent.empty())
    return "Noch ist kein Geld unterwegs, weil noch kein Auftrag eingereicht wurde. So kommst du zu Geld: 1. In den Einstellungen "
           "ChatGPT oder einen API-Schlüssel wählen. 2. Im Fenster „Bezahlte Aufträge“ den GitHub-Schlüssel speichern. 3. Auf "
           "algora.io mit GitHub anmelden und die Auszahlung (Bankkonto über Stripe) einrichten. 4. „Autopilot 2h“ sagen. 5. Nimmt "
           "ein Projekt den Pull Request an, zahlt Algora die Prämie; du überweist sie dort auf dein Bankkonto.";
  int counts[4] = {0, 0, 0, 0};
  std::string lines;
  for (const auto& r : sent) {
    auto pay = r.value("pay", "");
    auto stage = pay == "bezahlt" ? "bezahlt, liegt bei Algora" : pay == "angenommen" ? "angenommen, Zahlung steht noch aus"
                 : pay == "abgelehnt" ? "abgelehnt, kein Geld" : "wartet auf das Projekt";
    counts[pay == "bezahlt" ? 0 : pay == "angenommen" ? 1 : pay == "abgelehnt" ? 3 : 2]++;
    lines += "\n- " + r.value("title", "") + (r.value("reward", "").empty() ? "" : " (" + r.value("reward", "") + ")") + ": " + stage;
  }
  auto text = std::format("Eingereicht: {}. Bezahlt: {}, angenommen: {}, wartet: {}, abgelehnt: {}.", sent.size(), counts[0], counts[1],
                          counts[2], counts[3]);
  text += lines;
  text += counts[0] ? "\nNächster Schritt: Auf algora.io unter Transaktionen die Auszahlung auf dein Bankkonto starten."
          : counts[1] ? "\nNächster Schritt: Warten, bis Algora zahlt. Prüfe, ob dein Algora-Konto mit GitHub verbunden und die Auszahlung eingerichtet ist."
                      : "\nNächster Schritt: Warten, bis die Projekte die Pull Requests prüfen. Das dauert oft Tage.";
  return text;
}

json Autopilot::check_payments(const std::string& token) {
  struct Item {
    std::string pr, url;
  };
  std::vector<Item> items;
  std::string login;
  {
    std::lock_guard lock(mutex_);
    login = login_;
    for (auto it = results_.rbegin(); it != results_.rend() && items.size() < 10; ++it)
      if (it->status == "eingereicht" && !it->pr.empty() && it->pay != "bezahlt" && it->pay != "abgelehnt") items.push_back({it->pr, it->url});
  }
  if (!items.empty() && login.empty()) {
    login = text_field(github_json("GET", "/user", token), "login");
    std::lock_guard lock(mutex_);
    login_ = login;
  }
  std::vector<std::pair<std::string, std::string>> stages;
  for (const auto& item : items) {
    auto pull = parse_pull_url(item.pr);
    if (!pull) continue;
    auto data = github_json("GET", std::format("/repos/{}/{}/pulls/{}", pull->owner, pull->repo, pull->number), token);
    json comments = json::array();
    bool merged = data.value("merged", false);
    if (auto issue = parse_issue_url(item.url); merged && issue)
      comments = github_json("GET", std::format("/repos/{}/{}/issues/{}/comments?per_page=100", issue->owner, issue->repo, issue->number), token);
    stages.emplace_back(item.pr, payment_stage(data, comments, login));
  }
  json snapshot;
  {
    std::lock_guard lock(mutex_);
    for (auto& r : results_)
      for (const auto& [pr, stage] : stages)
        if (r.pr == pr) {
          if (stage == "bezahlt" && r.pay != "bezahlt")
            if (auto money = parse_money(r.reward))
              add_entry_locked({std::chrono::duration_cast<std::chrono::seconds>(std::chrono::system_clock::now().time_since_epoch()).count(),
                                money->first, "einnahme", money->second, "Prämie: " + r.title, r.pr});
          r.pay = stage;
        }
    last_check_ = std::chrono::duration_cast<std::chrono::seconds>(std::chrono::system_clock::now().time_since_epoch()).count();
    if (!stages.empty()) persist_locked();
    snapshot = status_locked();
  }
  hooks_.changed(snapshot);
  return snapshot;
}

bool someone_working(const json& comments) {
  static const std::regex claim(R"((^|\s)/(attempt|claim)\b|i('m| am) working on (this|it)|assign (this|it) to me)", std::regex::icase);
  if (!comments.is_array()) return false;
  return std::ranges::any_of(comments, [](const json& comment) {
    auto body = comment.is_object() ? text_field(comment, "body") : "";
    return std::regex_search(body, claim);
  });
}

Autopilot::Autopilot(std::filesystem::path store, Hooks hooks) : store_(std::move(store)), hooks_(std::move(hooks)) {
  if (store_.empty()) return;
  try {
    auto saved = json::parse(read_file(store_), nullptr, false);
    if (!saved.is_object()) return;
    for (const auto& url : saved.value("done", json::array()))
      if (url.is_string()) done_urls_.insert(url.get<std::string>());
    for (const auto& item : saved.value("results", json::array()))
      if (item.is_object())
        results_.push_back({text_field(item, "title"), text_field(item, "url"), text_field(item, "reward"), text_field(item, "status"),
                            text_field(item, "detail"), text_field(item, "pr"), text_field(item, "pay"), text_field(item, "kind")});
    for (const auto& item : saved.value("ledger", json::array()))
      if (item.is_object() && item.value("cents", 0LL) > 0)
        ledger_.push_back({item.value("time", 0LL), item.value("cents", 0LL), text_field(item, "kind"), text_field(item, "currency"),
                           text_field(item, "text"), text_field(item, "ref")});
    auto config = saved.value("config", json::object());
    if (config.is_object()) {
      self_funded_ = config.value("self_funded", false);
      reinvest_percent_ = std::clamp(config.value("percent", 50), 0, 100);
      price_per_million_ = std::clamp(config.value("price_per_million", 5.0), 0.0, 200.0);
      last_funded_start_ = config.value("last_funded_start", 0LL);
    }
  } catch (const std::exception&) {
    // Keine oder kaputte Datei: frisch beginnen.
  }
}

Autopilot::~Autopilot() { worker_.request_stop(); }

json Autopilot::results_locked(size_t newest) {
  json results = json::array();
  for (auto it = results_.rbegin(); it != results_.rend() && results.size() < newest; ++it)
    results.push_back({{"title", it->title}, {"url", it->url}, {"reward", it->reward}, {"status", it->status}, {"detail", it->detail}, {"pr", it->pr},
                       {"pay", it->pay}, {"kind", it->kind}});
  return results;
}

json Autopilot::ledger_locked() {
  json entries = json::array();
  for (const auto& e : ledger_)
    entries.push_back({{"time", e.time}, {"cents", e.cents}, {"kind", e.kind}, {"currency", e.currency}, {"text", e.text}, {"ref", e.ref}});
  auto summary = ledger_summary(entries, reinvest_percent_);
  json recent = json::array();
  for (auto it = entries.rbegin(); it != entries.rend() && recent.size() < 15; ++it) recent.push_back(*it);
  summary["entries"] = recent;
  summary["self_funded"] = self_funded_;
  summary["percent"] = reinvest_percent_;
  summary["price_per_million"] = price_per_million_;
  summary["last_funded_start"] = last_funded_start_ ? json(last_funded_start_) : json(nullptr);
  return summary;
}

void Autopilot::add_entry_locked(Entry entry) {
  if (!entry.ref.empty() && std::ranges::any_of(ledger_, [&](const Entry& e) { return e.kind == entry.kind && e.ref == entry.ref; })) return;
  ledger_.push_back(std::move(entry));
}

json Autopilot::configure(bool self_funded, int percent, double price_per_million) {
  if (percent < 0 || percent > 100) throw Error("Der Anteil muss zwischen 0 und 100 Prozent liegen.");
  if (!(price_per_million >= 0 && price_per_million <= 200)) throw Error("Der KI-Preis muss zwischen 0 und 200 US-Dollar je Million Tokens liegen.");
  json snapshot;
  {
    std::lock_guard lock(mutex_);
    self_funded_ = self_funded;
    reinvest_percent_ = percent;
    price_per_million_ = price_per_million;
    persist_locked();
    snapshot = status_locked();
  }
  hooks_.changed(snapshot);
  return snapshot;
}

bool Autopilot::wants_funded_run(long long now) {
  std::lock_guard lock(mutex_);
  if (state_ == "running") return false;
  return should_self_fund(ledger_locked(), self_funded_, last_funded_start_, now);
}

long long Autopilot::last_check() {
  std::lock_guard lock(mutex_);
  return last_check_;
}

json Autopilot::status_locked() {
  auto results = results_locked(30);
  // Was bisher funktioniert hat: bewährte Projekte und Aufgabenarten, beste zuerst.
  auto strategy = learn_strategy(results_locked(results_.size()));
  json works = json::array();
  std::vector<std::pair<std::string, Track>> repos(strategy.repos.begin(), strategy.repos.end());
  std::ranges::stable_sort(repos, [](const auto& a, const auto& b) { return a.second.score() > b.second.score(); });
  for (const auto& [repo, track] : repos)
    if (track.accepted + track.paid > 0 && works.size() < 5)
      works.push_back({{"repo", repo}, {"sent", track.sent}, {"accepted", track.accepted}, {"paid", track.paid}, {"rejected", track.rejected}});
  return {{"state", state_},
          {"started", started_ ? json(started_) : json(nullptr)},
          {"deadline", deadline_ ? json(deadline_) : json(nullptr)},
          {"step", step_},
          {"submitted", submitted_},
          {"limit", kAutopilotMaxSubmissions},
          {"results", results},
          {"strategy", {{"works", works}, {"hint", strategy_hint(strategy)}}},
          {"ledger", ledger_locked()}};
}

json Autopilot::status() {
  std::lock_guard lock(mutex_);
  return status_locked();
}

void Autopilot::persist_locked() {
  if (store_.empty()) return;
  json results = json::array();
  auto first = results_.size() > 50 ? results_.size() - 50 : 0;
  for (size_t i = first; i < results_.size(); ++i) {
    const auto& r = results_[i];
    results.push_back({{"title", r.title}, {"url", r.url}, {"reward", r.reward}, {"status", r.status}, {"detail", r.detail}, {"pr", r.pr}, {"pay", r.pay},
                       {"kind", r.kind}});
  }
  try {
    json ledger = json::array();
    auto from = ledger_.size() > 500 ? ledger_.size() - 500 : 0;
    for (size_t i = from; i < ledger_.size(); ++i) {
      const auto& e = ledger_[i];
      ledger.push_back({{"time", e.time}, {"cents", e.cents}, {"kind", e.kind}, {"currency", e.currency}, {"text", e.text}, {"ref", e.ref}});
    }
    json config = {{"self_funded", self_funded_}, {"percent", reinvest_percent_}, {"price_per_million", price_per_million_},
                   {"last_funded_start", last_funded_start_}};
    write_file_atomic(store_, json{{"done", done_urls_}, {"results", results}, {"ledger", ledger}, {"config", config}}.dump());
  } catch (const std::exception&) {
    // Nicht gespeichert: Der Lauf geht trotzdem weiter.
  }
}

void Autopilot::step(const std::string& text) {
  json snapshot;
  {
    std::lock_guard lock(mutex_);
    step_ = text;
    snapshot = status_locked();
  }
  hooks_.changed(snapshot);
}

void Autopilot::record(Result result) {
  json snapshot;
  {
    std::lock_guard lock(mutex_);
    // Eingereichte und eindeutig unpassende Aufträge nicht noch einmal versuchen; Netzfehler schon.
    if (result.status != "fehlgeschlagen") done_urls_.insert(result.url);
    if (result.status == "eingereicht") ++submitted_;
    results_.push_back(std::move(result));
    persist_locked();
    snapshot = status_locked();
  }
  hooks_.changed(snapshot);
}

json Autopilot::start(long long seconds, std::shared_ptr<Provider> provider, std::string token, long long now, bool flat_rate, bool funded) {
  if (seconds < kAutopilotMinSeconds || seconds > kAutopilotMaxSeconds) throw Error("Der Autopilot läuft zwischen 1 Minute und 8 Stunden.");
  if (!provider) throw Error("Kein KI-Anbieter eingerichtet.");
  if (trim(token).empty()) throw Error("Der Autopilot braucht einen GitHub-Schlüssel.");
  {
    std::lock_guard lock(mutex_);
    if (state_ == "running") throw Error("Der Autopilot läuft schon.");
    state_ = "running";
    started_ = now;
    deadline_ = now + seconds;
    submitted_ = 0;
    step_ = funded ? "Startet, bezahlt aus den Einnahmen …" : "Startet …";
    flat_rate_ = flat_rate;
    if (funded) {
      last_funded_start_ = now;
      persist_locked();
    }
  }
  // Ein beendeter früherer Lauf wird hier eingesammelt, außerhalb der Sperre.
  worker_ = std::jthread([this, provider = std::move(provider), token = std::move(token)](std::stop_token stop) { run(stop, provider, token); });
  return status();
}

json Autopilot::stop() {
  worker_.request_stop();
  json snapshot;
  {
    std::lock_guard lock(mutex_);
    if (state_ == "running") {
      state_ = "stopped";
      step_ = "Gestoppt.";
    }
    snapshot = status_locked();
  }
  hooks_.changed(snapshot);
  return snapshot;
}

void Autopilot::run(std::stop_token stop, std::shared_ptr<Provider> provider, std::string token) {
  std::atomic<bool> cancelled{false};
  std::stop_callback on_stop(stop, [&] { cancelled = true; });
  // Zeichen aller Anfragen und Antworten: Grundlage der Kostenschätzung dieses Laufs.
  long long characters = 0;
  AskModel ask = [&](const std::string& system, const std::string& prompt) {
    characters += static_cast<long long>(system.size() + prompt.size());
    std::vector<Msg> messages{Msg::user(prompt)};
    std::vector<ToolSpec> none;
    Turn turn{system, messages, none};
    std::string out;
    run_cancellable(provider, turn, [&](Chunk chunk) {
      if (chunk.kind == Chunk::Kind::Text) out += chunk.text;
    }, &cancelled);
    characters += static_cast<long long>(out.size());
    if (cancelled) throw Cancelled();
    return out;
  };
  std::mutex sleep_mutex;
  std::condition_variable_any sleeper;
  auto deadline = [&] {
    std::lock_guard lock(mutex_);
    return deadline_;
  };
  auto keep_going = [&] {
    std::lock_guard lock(mutex_);
    return !stop.stop_requested() && state_ == "running" && unix_now() < deadline_ && submitted_ < kAutopilotMaxSubmissions;
  };
  std::string failure;
  try {
    std::set<std::string> tried;
    // Erst den Stand früherer Einreichungen holen: Er bestimmt, welche Projekte bevorzugt werden.
    try {
      step("Prüft frühere Einreichungen …");
      check_payments(token);
    } catch (const std::exception&) {
    }
    while (keep_going()) {
      step("Sucht bezahlte Aufträge auf GitHub …");
      std::vector<PaidIssue> offers;
      try {
        offers = search_paid_issues(20000);
        std::lock_guard lock(mutex_);
        offers = rank_offers(std::move(offers), learn_strategy(results_locked(results_.size())));
      } catch (const std::exception& error) {
        step(std::string("Suche fehlgeschlagen: ") + error.what() + " Neuer Versuch in 2 Minuten.");
      }
      bool worked = false;
      for (const auto& offer : offers) {
        if (!keep_going() || tried.size() >= static_cast<size_t>(kAutopilotMaxCandidates)) break;
        bool done;
        {
          std::lock_guard lock(mutex_);
          done = done_urls_.contains(offer.url);
        }
        if (done || tried.contains(offer.url) || !parse_issue_url(offer.url)) continue;
        tried.insert(offer.url);
        worked = true;
        work_on(offer, ask, token, stop);
      }
      if (!keep_going()) break;
      // Alles Passende versucht: auf neue Ausschreibungen warten, höchstens bis zum Ende.
      auto wait = std::min<long long>(worked ? 600 : 120, std::max<long long>(deadline() - unix_now(), 0));
      step(offers.empty() ? "Wartet auf GitHub …" : "Wartet auf neue Aufträge …");
      std::unique_lock lock(sleep_mutex);
      sleeper.wait_for(lock, stop, std::chrono::seconds(wait), [] { return false; });
    }
  } catch (const Cancelled&) {
  } catch (const std::exception& error) {
    failure = error.what();
  }
  json snapshot;
  int submitted;
  {
    std::lock_guard lock(mutex_);
    if (state_ == "running") state_ = "finished";
    submitted = submitted_;
    if (auto cost = flat_rate_ ? 0 : estimate_cost_cents(characters, price_per_million_); cost > 0)
      add_entry_locked({std::chrono::duration_cast<std::chrono::seconds>(std::chrono::system_clock::now().time_since_epoch()).count(), cost, "kosten",
                        "USD", std::format("KI-Kosten eines Laufs (geschätzt, {} Tokens)", characters / 4), ""});
    persist_locked();
    step_ = !failure.empty()                             ? "Abgebrochen: " + failure
            : state_ == "stopped"                        ? "Gestoppt."
            : submitted_ >= kAutopilotMaxSubmissions     ? "Fertig: Grenze von " + std::to_string(kAutopilotMaxSubmissions) + " Einreichungen erreicht."
                                                         : "Fertig: Zeit abgelaufen.";
    snapshot = status_locked();
  }
  hooks_.changed(snapshot);
  if (snapshot["state"] == "stopped") return;
  hooks_.notify("Autopilot fertig", submitted == 0 ? "Diesmal nichts eingereicht. Details im Fenster „Bezahlte Aufträge“."
                                                   : std::to_string(submitted) + (submitted == 1 ? " Auftrag" : " Aufträge") +
                                                         " eingereicht. Die Links stehen im Fenster „Bezahlte Aufträge“.");
}

void Autopilot::work_on(const PaidIssue& offer, const AskModel& ask, const std::string& token, std::stop_token stop) {
  auto ref = *parse_issue_url(offer.url);
  Result result{offer.title, offer.url, offer.reward, "übersprungen", "", "", "", ""};
  auto skip = [&](const std::string& why) {
    result.detail = why;
    record(result);
  };
  auto short_title = clip(offer.title, 60);
  try {
    step("Liest „" + short_title + "“ …");
    auto base = std::format("/repos/{}/{}", ref.owner, ref.repo);
    auto issue = github_json("GET", base + "/issues/" + std::to_string(ref.number), token);
    if (issue.value("state", "") != "open") return skip("Nicht mehr offen.");
    if (issue.contains("pull_request")) return skip("Ist ein Pull Request.");
    if (issue.contains("assignee") && !issue["assignee"].is_null()) return skip("Schon jemandem zugewiesen.");
    if (issue.value("comments", 0) > 0) {
      auto comments = github_json("GET", base + "/issues/" + std::to_string(ref.number) + "/comments?per_page=50", token);
      if (someone_working(comments)) return skip("Jemand arbeitet schon daran.");
    }
    auto repo = github_json("GET", base, token);
    if (repo.value("archived", false)) return skip("Projekt ist archiviert.");
    std::string login;
    {
      std::lock_guard lock(mutex_);
      login = login_;
    }
    // Nicht unter der Sperre überspringen: skip() speichert und sperrt selbst.
    if (!login.empty() && to_lower_ascii(login) == to_lower_ascii(ref.owner)) return skip("Eigenes Projekt.");
    auto branch = text_field(repo, "default_branch");
    if (branch.empty()) return skip("Projekt ohne Hauptzweig.");
    auto tree = github(
        "GET", base + "/git/trees/" + url_encode(branch) + "?recursive=1", token, nullptr, "application/vnd.github+json", 16 * 1024 * 1024);
    auto entries = json::parse(tree.body, nullptr, false);
    if (!tree.ok() || !entries.is_object()) return skip("Dateiliste nicht lesbar.");
    std::string paths;
    std::set<std::string> known;
    for (const auto& entry : entries.value("tree", json::array())) {
      if (!entry.is_object() || entry.value("type", "") != "blob") continue;
      auto path = text_field(entry, "path");
      if (!safe_path(path) || entry.value("size", 0LL) > static_cast<long long>(kAutopilotMaxFileBytes)) continue;
      known.insert(path);
      if (known.size() <= 1500) paths += path + "\n";
    }
    if (known.empty()) return skip("Keine passenden Dateien.");
    auto about = issue_block(ref, text_field(issue, "title"), offer.reward, text_field(issue, "body"));
    if (stop.stop_requested()) return;

    step("Prüft, ob „" + short_title + "“ machbar ist …");
    std::string experience;
    {
      std::lock_guard lock(mutex_);
      experience = strategy_hint(learn_strategy(results_locked(results_.size())));
    }
    auto triage = extract_json(ask(kSystem, about + experience + "\nFiles in the repository:\n" + paths +
                                                "\nDecide whether you can solve this issue completely by editing at most 3 of these existing text "
                                                "files, without new files, without new dependencies and without running any code. Say yes only "
                                                "if you are confident the maintainers would accept your change.\n"
                                                "Reply with JSON only: {\"doable\": true or false, \"reason\": \"short reason in German\", "
                                                "\"kind\": \"docs, typo, bug, test, translation or other\", \"files\": [\"path\", ...]}"));
    result.kind = utf8_prefix(to_lower_ascii(text_field(triage, "kind")), 20);
    if (!triage.value("doable", false)) return skip("Zu groß oder unklar: " + clip(text_field(triage, "reason"), 200));
    std::vector<std::pair<std::string, std::string>> files;
    for (const auto& path : triage.value("files", json::array())) {
      if (!path.is_string() || !known.contains(path.get<std::string>()) || files.size() >= kAutopilotMaxFiles) continue;
      auto raw = github("GET", base + "/contents/" + encode_repo_path(path.get<std::string>()) + "?ref=" + url_encode(branch), token, nullptr,
                        "application/vnd.github.raw");
      if (!raw.ok()) return skip("Datei nicht lesbar: " + path.get<std::string>());
      files.emplace_back(path.get<std::string>(), raw.body);
    }
    if (files.empty()) return skip("Die KI hat keine passende Datei gefunden.");
    std::string contents;
    std::set<std::string> allowed;
    for (const auto& [path, text] : files) {
      allowed.insert(path);
      contents += "=== " + path + " ===\n" + text + "\n";
    }
    if (stop.stop_requested()) return;

    step("Arbeitet an „" + short_title + "“ …");
    auto plan = extract_json(ask(kSystem, about + "\nFiles:\n" + contents +
                                              "\nMake the smallest correct change that fully solves the issue. Follow the existing style.\n"
                                              "Reply with JSON only: {\"title\": \"short pull request title in English\", \"summary\": "
                                              "\"2 to 4 sentences in English describing the change\", \"edits\": [{\"path\": \"file path\", "
                                              "\"find\": \"exact text copied from the file, unique, a few lines\", \"replace\": \"new text\"}]}\n"
                                              "If you cannot solve it with confidence, reply {\"edits\": [], \"reason\": \"short German reason\"}."));
    auto edits = parse_edits(plan, allowed);
    if (edits.empty()) return skip("Keine sichere Lösung gefunden: " + clip(text_field(plan, "reason"), 200));
    std::vector<std::pair<std::string, std::string>> changed;
    std::string diff;
    for (const auto& [path, text] : files) {
      std::vector<Edit> mine;
      for (const auto& edit : edits)
        if (edit.path == path) mine.push_back(edit);
      if (mine.empty()) continue;
      auto updated = apply_edits(text, mine);
      if (updated == text) continue;
      changed.emplace_back(path, std::move(updated));
      for (const auto& edit : mine) diff += "--- " + path + "\n- " + edit.find + "\n+ " + edit.replace + "\n";
    }
    if (changed.empty()) return skip("Die Lösung hätte nichts geändert.");
    if (stop.stop_requested()) return;

    step("Prüft die eigene Lösung für „" + short_title + "“ …");
    auto review = extract_json(ask(kSystem, about + "\nOriginal files:\n" + clip(contents, 30000) + "\nProposed change:\n" + diff +
                                                "\nAct as a strict maintainer of this project. Does this change fully and correctly solve the "
                                                "issue without breaking anything or leaving parts undone? Reply with JSON only: {\"ok\": true or "
                                                "false, \"problems\": \"short German text\"}"));
    if (!review.value("ok", false)) return skip("Eigene Prüfung nicht bestanden: " + clip(text_field(review, "problems"), 200));
    {
      std::lock_guard lock(mutex_);
      if (state_ != "running" || submitted_ >= kAutopilotMaxSubmissions || unix_now() >= deadline_) return;
    }
    if (stop.stop_requested()) return;

    step("Reicht „" + short_title + "“ ein …");
    auto title = trim(text_field(plan, "title"));
    if (title.empty()) title = "Fix #" + std::to_string(ref.number);
    submit(ref, repo, token, clip(title, 120), text_field(plan, "summary"), changed, result);
    result.status = "eingereicht";
    result.pay = "offen";
    result.detail = "Pull Request offen. Gezahlt wird, wenn das Projekt ihn annimmt.";
    record(result);
  } catch (const Cancelled&) {
    throw;
  } catch (const std::exception& error) {
    result.status = "fehlgeschlagen";
    result.detail = clip(error.what(), 300);
    record(result);
  }
}

void Autopilot::submit(const IssueRef& ref, const json& repo, const std::string& token, const std::string& title, const std::string& summary,
                       const std::vector<std::pair<std::string, std::string>>& files, Result& result) {
  std::string login;
  {
    std::lock_guard lock(mutex_);
    login = login_;
  }
  if (login.empty()) {
    login = text_field(github_json("GET", "/user", token), "login");
    if (login.empty()) throw Error("GitHub-Konto nicht lesbar.");
    std::lock_guard lock(mutex_);
    login_ = login;
  }
  if (to_lower_ascii(login) == to_lower_ascii(ref.owner)) throw Error("Eigenes Projekt.");
  auto branch = text_field(repo, "default_branch");
  auto upstream = std::format("/repos/{}/{}", ref.owner, ref.repo);
  auto fork = github_json("POST", upstream + "/forks", token, json{{"default_branch_only", true}});
  auto fork_owner = fork.contains("owner") && fork["owner"].is_object() ? text_field(fork["owner"], "login") : login;
  auto fork_name = text_field(fork, "name");
  if (fork_name.empty()) throw Error("Kopie des Projekts (Fork) nicht angelegt.");
  auto mine = std::format("/repos/{}/{}", fork_owner, fork_name);
  // GitHub legt den Fork im Hintergrund an; bis zu einer Minute warten.
  bool ready = false;
  for (int attempt = 0; attempt < 30 && !ready; ++attempt) {
    ready = github("GET", mine + "/branches/" + url_encode(branch), token).ok();
    if (!ready) std::this_thread::sleep_for(std::chrono::seconds(2));
  }
  if (!ready) throw Error("Die Kopie des Projekts ist noch nicht bereit.");
  github("POST", mine + "/merge-upstream", token, json{{"branch", branch}});
  auto head = github_json("GET", upstream + "/git/ref/heads/" + url_encode(branch), token);
  auto sha = head.contains("object") && head["object"].is_object() ? text_field(head["object"], "sha") : "";
  if (sha.empty()) throw Error("Stand des Projekts nicht lesbar.");
  auto work = "james/issue-" + std::to_string(ref.number);
  auto created = github("POST", mine + "/git/refs", token, json{{"ref", "refs/heads/" + work}, {"sha", sha}});
  if (created.status == 422) {
    work += "-" + std::to_string(unix_now());
    created = github("POST", mine + "/git/refs", token, json{{"ref", "refs/heads/" + work}, {"sha", sha}});
  }
  if (!created.ok()) throw Error("Arbeitszweig nicht angelegt (HTTP " + std::to_string(created.status) + ").");
  for (const auto& [path, content] : files) {
    auto current = github_json("GET", mine + "/contents/" + encode_repo_path(path) + "?ref=" + url_encode(work), token);
    github_json("PUT", mine + "/contents/" + encode_repo_path(path), token,
                json{{"message", clip("Fix #" + std::to_string(ref.number) + ": " + title, 100)},
                     {"content", base64_encode(content)},
                     {"sha", text_field(current, "sha")},
                     {"branch", work}});
  }
  auto pull = github_json("POST", upstream + "/pulls", token,
                          json{{"title", title},
                               {"head", fork_owner + ":" + work},
                               {"base", branch},
                               {"body", pr_body(ref, summary)},
                               {"maintainer_can_modify", true}});
  result.pr = text_field(pull, "html_url");
}

}  // namespace james
