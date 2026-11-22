// Rechnet mathematische Ausdrücke wie (3+4)*2, 2^10, sqrt(2), sin(pi/2).
#pragma once

#include <string>

namespace james {

/// Wirft `Error` bei ungültigem Ausdruck.
double evaluate(const std::string& expr);
/// Ganze Zahlen ohne Nachkommastellen, sonst kürzeste Darstellung.
std::string format_number(double value);

}  // namespace james
