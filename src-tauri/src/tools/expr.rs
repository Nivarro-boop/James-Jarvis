//! Kleiner Rechenparser für das Werkzeug `calc`, ohne fremde Abhängigkeit.
//!
//! Verhält sich wie das frühere `meval`: `+ - * / % ^`, Klammern, Vorzeichen, Zahlen wie `1.5e3`,
//! Konstanten `pi` und `e`, gängige Funktionen. `^` bindet stärker als ein Vorzeichen und von rechts
//! (`-2^2 = -4`, `2^3^2 = 512`). Namen ohne Groß-/Kleinschreibung, `log` ist der Zehnerlogarithmus.

use std::fmt;

#[derive(Debug, PartialEq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn err<T>(text: impl Into<String>) -> Result<T, Error> {
    Err(Error(text.into()))
}

/// Tiefe Klammerschachtelung darf den Stack nicht sprengen.
const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(f64),
    Name(String),
    Op(char),
    Open,
    Close,
    Comma,
}

fn tokenize(input: &str) -> Result<Vec<Token>, Error> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '\n' | '\r' => i += 1,
            '0'..='9' | '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                // Exponent nur, wenn danach wirklich Ziffern folgen (sonst ist „e“ die Konstante).
                if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                    let mut j = i + 1;
                    if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                        j += 1;
                    }
                    if j < chars.len() && chars[j].is_ascii_digit() {
                        i = j;
                        while i < chars.len() && chars[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                }
                let text: String = chars[start..i].iter().collect();
                match text.parse::<f64>() {
                    Ok(n) => tokens.push(Token::Num(n)),
                    Err(_) => return err(format!("Zahl „{text}“ ist ungültig")),
                }
            }
            'a'..='z' | 'A'..='Z' | '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let name: String = chars[start..i].iter().collect();
                tokens.push(Token::Name(name.to_lowercase()));
            }
            '+' | '-' | '*' | '/' | '%' | '^' => {
                tokens.push(Token::Op(c));
                i += 1;
            }
            '(' => {
                tokens.push(Token::Open);
                i += 1;
            }
            ')' => {
                tokens.push(Token::Close);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            _ => return err(format!("Unerwartetes Zeichen „{c}“")),
        }
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.pos).cloned();
        self.pos += 1;
        token
    }

    fn expect(&mut self, want: Token, what: &str) -> Result<(), Error> {
        match self.next() {
            Some(t) if t == want => Ok(()),
            _ => err(format!("{what} fehlt")),
        }
    }

    fn enter(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return err("Ausdruck ist zu tief verschachtelt");
        }
        Ok(())
    }

    /// Summe: Produkt (('+' | '-') Produkt)*
    fn sum(&mut self) -> Result<f64, Error> {
        let mut value = self.product()?;
        while let Some(Token::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.pos += 1;
            let rhs = self.product()?;
            value = if op == '+' { value + rhs } else { value - rhs };
        }
        Ok(value)
    }

    /// Produkt: Vorzeichen (('*' | '/' | '%') Vorzeichen)*
    fn product(&mut self) -> Result<f64, Error> {
        let mut value = self.unary()?;
        while let Some(Token::Op(op @ ('*' | '/' | '%'))) = self.peek().cloned() {
            self.pos += 1;
            let rhs = self.unary()?;
            value = match op {
                '*' => value * rhs,
                '/' => value / rhs,
                _ => value % rhs,
            };
        }
        Ok(value)
    }

    /// Vorzeichen: ('-' | '+') Vorzeichen | Potenz
    fn unary(&mut self) -> Result<f64, Error> {
        match self.peek() {
            Some(Token::Op('-')) => {
                self.pos += 1;
                self.enter()?;
                let value = -self.unary()?;
                self.depth -= 1;
                Ok(value)
            }
            Some(Token::Op('+')) => {
                self.pos += 1;
                self.enter()?;
                let value = self.unary()?;
                self.depth -= 1;
                Ok(value)
            }
            _ => self.power(),
        }
    }

    /// Potenz: Atom ('^' Vorzeichen)?, rechtsassoziativ.
    fn power(&mut self) -> Result<f64, Error> {
        let base = self.atom()?;
        if let Some(Token::Op('^')) = self.peek() {
            self.pos += 1;
            self.enter()?;
            let exponent = self.unary()?;
            self.depth -= 1;
            return Ok(base.powf(exponent));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<f64, Error> {
        match self.next() {
            Some(Token::Num(n)) => Ok(n),
            Some(Token::Open) => {
                self.enter()?;
                let value = self.sum()?;
                self.depth -= 1;
                self.expect(Token::Close, "Schließende Klammer")?;
                Ok(value)
            }
            Some(Token::Name(name)) => {
                if self.peek() == Some(&Token::Open) {
                    self.pos += 1;
                    self.enter()?;
                    let mut args = vec![self.sum()?];
                    while self.peek() == Some(&Token::Comma) {
                        self.pos += 1;
                        args.push(self.sum()?);
                    }
                    self.depth -= 1;
                    self.expect(Token::Close, "Schließende Klammer")?;
                    call(&name, &args)
                } else {
                    constant(&name)
                }
            }
            Some(Token::Close) => err("Unerwartete schließende Klammer"),
            Some(Token::Comma) => err("Unerwartetes Komma"),
            Some(Token::Op(op)) => err(format!("Unerwarteter Operator „{op}“")),
            None => err("Ausdruck endet zu früh"),
        }
    }
}

fn constant(name: &str) -> Result<f64, Error> {
    match name {
        "pi" => Ok(std::f64::consts::PI),
        "e" => Ok(std::f64::consts::E),
        _ => err(format!("Unbekannter Name „{name}“")),
    }
}

fn call(name: &str, args: &[f64]) -> Result<f64, Error> {
    let one = |f: fn(f64) -> f64| -> Result<f64, Error> {
        match args {
            [x] => Ok(f(*x)),
            _ => err(format!("{name} erwartet genau einen Wert")),
        }
    };
    match name {
        "sqrt" => one(f64::sqrt),
        "exp" => one(f64::exp),
        "ln" => one(f64::ln),
        "log" | "log10" => one(f64::log10),
        "log2" => one(f64::log2),
        "abs" => one(f64::abs),
        "sin" => one(f64::sin),
        "cos" => one(f64::cos),
        "tan" => one(f64::tan),
        "asin" => one(f64::asin),
        "acos" => one(f64::acos),
        "atan" => one(f64::atan),
        "sinh" => one(f64::sinh),
        "cosh" => one(f64::cosh),
        "tanh" => one(f64::tanh),
        "asinh" => one(f64::asinh),
        "acosh" => one(f64::acosh),
        "atanh" => one(f64::atanh),
        "floor" => one(f64::floor),
        "ceil" => one(f64::ceil),
        "round" => one(f64::round),
        "signum" => one(f64::signum),
        "atan2" => match args {
            [y, x] => Ok(y.atan2(*x)),
            _ => err("atan2 erwartet zwei Werte"),
        },
        "max" => Ok(args.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        "min" => Ok(args.iter().copied().fold(f64::INFINITY, f64::min)),
        _ => err(format!("Unbekannte Funktion „{name}“")),
    }
}

/// Rechnet einen Ausdruck aus. Ungültige Eingaben ergeben eine verständliche Fehlermeldung.
pub fn eval(input: &str) -> Result<f64, Error> {
    let mut parser = Parser {
        tokens: tokenize(input)?,
        pos: 0,
        depth: 0,
    };
    if parser.tokens.is_empty() {
        return err("Ausdruck ist leer");
    }
    let value = parser.sum()?;
    match parser.peek() {
        None => Ok(value),
        Some(Token::Close) => err("Unerwartete schließende Klammer"),
        Some(_) => err("Nach dem Ausdruck steht noch etwas"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(expr: &str, want: f64) {
        let got = eval(expr).unwrap_or_else(|e| panic!("{expr}: {e}"));
        assert!((got - want).abs() < 1e-9, "{expr} = {got}, erwartet {want}");
    }

    #[test]
    fn precedence_and_associativity_match_meval() {
        close("(3+4)*2", 14.0);
        close("2+3*4", 14.0);
        close("10-4-3", 3.0);
        close("100/10/5", 2.0);
        close("-2^2", -4.0);
        close("2^3^2", 512.0);
        close("2^-1", 0.5);
        close("--3", 3.0);
        close("+3", 3.0);
        close("7%3", 1.0);
        close("1.5e3+2E-1", 1500.2);
        close(".5*4", 2.0);
    }

    #[test]
    fn functions_and_constants() {
        close("log(1000)", 3.0);
        close("ln(e)", 1.0);
        close("sqrt(16)+abs(-2)", 6.0);
        close("max(1, 7, 3) - min(4, 2)", 5.0);
        close("atan2(1, 1)*4", std::f64::consts::PI);
        close("2*e", 2.0 * std::f64::consts::E);
        close("1e1", 10.0);
        close("cos(pi)", -1.0);
        close("round(2.5)+floor(1.9)+ceil(1.1)", 6.0);
    }

    #[test]
    fn rejects_garbage_with_messages() {
        for bad in [
            "abc(",
            "",
            "1+",
            "(1",
            "1)",
            "foo",
            "foo(1)",
            "1 2",
            "sqrt(1,2)",
            "3 $ 4",
            "1..2",
        ] {
            assert!(eval(bad).is_err(), "{bad} sollte scheitern");
        }
        assert_eq!(
            eval("2*(").unwrap_err().to_string(),
            "Ausdruck endet zu früh"
        );
    }

    #[test]
    fn deep_nesting_is_refused_not_crashing() {
        let deep = format!("{}1{}", "(".repeat(10_000), ")".repeat(10_000));
        assert!(eval(&deep)
            .unwrap_err()
            .to_string()
            .contains("verschachtelt"));
        let minus = format!("{}1", "-".repeat(10_000));
        assert!(eval(&minus).is_err());
    }
}
