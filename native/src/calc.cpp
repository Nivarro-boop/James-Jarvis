#include "calc.hpp"

#include <charconv>
#include <cmath>
#include <format>
#include <numbers>

#include "util.hpp"

namespace james {

namespace {

class Parser {
 public:
  explicit Parser(const std::string& text) : s_(text) {}

  double parse() {
    double value = sum();
    skip();
    if (i_ != s_.size()) throw Error("Ungültiger Ausdruck: unerwartetes Zeichen.");
    return value;
  }

 private:
  void skip() {
    while (i_ < s_.size() && (s_[i_] == ' ' || s_[i_] == '\t')) ++i_;
  }
  bool eat(char c) {
    skip();
    if (i_ < s_.size() && s_[i_] == c) {
      ++i_;
      return true;
    }
    return false;
  }
  double sum() {
    double value = product();
    for (;;) {
      if (eat('+')) value += product();
      else if (eat('-')) value -= product();
      else return value;
    }
  }
  double product() {
    double value = unary();
    for (;;) {
      if (eat('*')) value *= unary();
      else if (eat('/')) value /= unary();
      else if (eat('%')) value = std::fmod(value, unary());
      else return value;
    }
  }
  double unary() {
    if (eat('-')) return -unary();
    if (eat('+')) return unary();
    return power();
  }
  double power() {
    double base = atom();
    // Rechtsassoziativ: 2^3^2 = 2^9. Ein Minus im Exponenten ist erlaubt.
    if (eat('^')) return std::pow(base, unary());
    return base;
  }
  double atom() {
    if (++depth_ > 100) throw Error("Ungültiger Ausdruck: zu tief verschachtelt.");
    double value = atom_inner();
    --depth_;
    return value;
  }
  double atom_inner() {
    skip();
    if (eat('(')) {
      double value = sum();
      if (!eat(')')) throw Error("Ungültiger Ausdruck: Klammer fehlt.");
      return value;
    }
    if (i_ < s_.size() && (isdigit(static_cast<unsigned char>(s_[i_])) || s_[i_] == '.')) {
      double value = 0;
      auto [end, ec] = std::from_chars(s_.data() + i_, s_.data() + s_.size(), value);
      if (ec != std::errc()) throw Error("Ungültiger Ausdruck: Zahl nicht lesbar.");
      i_ = end - s_.data();
      return value;
    }
    size_t start = i_;
    while (i_ < s_.size() && isalpha(static_cast<unsigned char>(s_[i_]))) ++i_;
    std::string name = to_lower_ascii(s_.substr(start, i_ - start));
    if (name.empty()) throw Error("Ungültiger Ausdruck.");
    if (name == "pi") return std::numbers::pi;
    if (name == "e") return std::numbers::e;
    if (!eat('(')) throw Error("Ungültiger Ausdruck: unbekannter Name " + name + ".");
    double arg = sum();
    if (!eat(')')) throw Error("Ungültiger Ausdruck: Klammer fehlt.");
    if (name == "sqrt") return std::sqrt(arg);
    if (name == "abs") return std::fabs(arg);
    if (name == "sin") return std::sin(arg);
    if (name == "cos") return std::cos(arg);
    if (name == "tan") return std::tan(arg);
    if (name == "asin") return std::asin(arg);
    if (name == "acos") return std::acos(arg);
    if (name == "atan") return std::atan(arg);
    if (name == "ln") return std::log(arg);
    if (name == "log") return std::log10(arg);
    if (name == "exp") return std::exp(arg);
    if (name == "floor") return std::floor(arg);
    if (name == "ceil") return std::ceil(arg);
    if (name == "round") return std::round(arg);
    throw Error("Ungültiger Ausdruck: unbekannte Funktion " + name + ".");
  }

  const std::string& s_;
  size_t i_ = 0;
  int depth_ = 0;
};

}  // namespace

double evaluate(const std::string& expr) { return Parser(expr).parse(); }

std::string format_number(double value) {
  if (value == std::floor(value) && std::fabs(value) < 1e15) return std::format("{}", static_cast<long long>(value));
  if (value == std::floor(value)) return std::format("{:.0f}", value);
  return std::format("{}", value);
}

}  // namespace james
