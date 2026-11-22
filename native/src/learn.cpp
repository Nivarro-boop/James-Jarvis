#include "learn.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <format>

#include "db.hpp"
#include "util.hpp"

namespace james {

namespace {

constexpr size_t kSessionCards = 30;

}  // namespace

std::optional<Grade> parse_grade(const std::string& text) {
  if (text == "again") return Grade::Again;
  if (text == "hard") return Grade::Hard;
  if (text == "good") return Grade::Good;
  if (text == "easy") return Grade::Easy;
  return std::nullopt;
}

std::string grade_word(Grade grade) {
  switch (grade) {
    case Grade::Again: return "nochmal";
    case Grade::Hard: return "schwer";
    case Grade::Good: return "gut";
    default: return "leicht";
  }
}

CardState schedule(CardState card, Grade grade, long long today) {
  auto grow = [&](double factor) {
    return std::max(card.interval + 1, static_cast<long long>(std::llround(static_cast<double>(card.interval) * factor)));
  };
  switch (grade) {
    case Grade::Again:
      card.lapses += 1;
      card.reps = 0;
      card.interval = 0;
      card.ease = std::max(kMinEase, card.ease - 0.2);
      break;
    case Grade::Hard:
      card.interval = card.reps == 0 ? 1 : grow(1.2);
      card.ease = std::max(kMinEase, card.ease - 0.15);
      card.reps += 1;
      break;
    case Grade::Good:
      card.interval = card.reps == 0 ? 1 : card.reps == 1 ? 3 : grow(card.ease);
      card.reps += 1;
      break;
    case Grade::Easy:
      card.interval = card.reps == 0 ? 4 : grow(card.ease * 1.3);
      card.ease += 0.15;
      card.reps += 1;
      break;
  }
  card.interval = std::min(card.interval, kMaxInterval);
  card.due = today + card.interval;
  return card;
}

std::optional<long long> day_number(const std::string& iso) {
  unsigned y = 0, m = 0, d = 0;
  char tail = 0;
  if (iso.size() != 10 || sscanf_s(iso.c_str(), "%4u-%2u-%2u%c", &y, &m, &d, &tail, 1) != 3) return std::nullopt;
  std::chrono::year_month_day day{std::chrono::year(static_cast<int>(y)), std::chrono::month(m), std::chrono::day(d)};
  if (!day.ok()) return std::nullopt;
  return std::chrono::sys_days(day).time_since_epoch().count();
}

long long today_number() { return day_number(local_time("%Y-%m-%d")).value_or(0); }

std::string day_text(long long day) {
  std::chrono::year_month_day date{std::chrono::sys_days(std::chrono::days(day))};
  return std::format("{:04}-{:02}-{:02}", static_cast<int>(date.year()), static_cast<unsigned>(date.month()),
                     static_cast<unsigned>(date.day()));
}

std::string due_phrase(long long due, long long today) {
  auto days = due - today;
  if (days <= 0) return "heute";
  if (days == 1) return "morgen";
  return "in " + std::to_string(days) + " Tagen";
}

json flashcard_session(Db& db, const std::string& deck, long long today) {
  return {{"deck", deck}, {"cards", db.due_cards(today, deck, kSessionCards)}, {"stats", db.study_stats(today)}};
}

}  // namespace james
