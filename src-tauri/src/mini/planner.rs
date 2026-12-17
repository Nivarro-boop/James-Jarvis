//! Der schnelle lokale Pfad benutzt keine generative KI. Text hinter „tippe“ bleibt wörtlich.
use super::{normalize, Action, Point, Spot};
use anyhow::{bail, ensure, Result};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Show,
    Click,
    Double,
    Move,
}
impl Pointer {
    pub fn action(self, spot: &Spot) -> Action {
        let (x, y) = (spot.x, spot.y);
        match self {
            Self::Show | Self::Move => Action::Move { x, y },
            Self::Click => Action::Click { x, y },
            Self::Double => Action::DoubleClick { x, y },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Point(Pointer, String),
    Scroll(i32),
    Key(String),
    Type(String),
    Read,
    Overview,
    Ask(String),
}

impl Step {
    pub fn title(&self) -> String {
        match self {
            Self::Read => "Fenstertext lesen".into(),
            Self::Overview => "Bedienelemente finden".into(),
            Self::Ask(s) => s.clone(),
            Self::Type(t) => format!("„{t}“ eingeben"),
            Self::Scroll(n) => format!(
                "{}× nach {} scrollen",
                n.abs(),
                if *n > 0 { "unten" } else { "oben" }
            ),
            Self::Key(k) => format!(
                "Taste {}",
                match k.as_str() {
                    "down" => "↓",
                    "up" => "↑",
                    "left" => "←",
                    "right" => "→",
                    "home" => "Pos1",
                    "end" => "Ende",
                    "pageup" => "Bild ↑",
                    "pagedown" => "Bild ↓",
                    _ => "Tab",
                }
            ),
            Self::Point(kind, target) => {
                let verb = match kind {
                    Pointer::Show => "Zeigen",
                    Pointer::Click => "Klicken",
                    Pointer::Double => "Doppelklick",
                    Pointer::Move => "Maus bewegen",
                };
                format!(
                    "{verb} · {}",
                    if target.is_empty() {
                        "Markierung"
                    } else {
                        target
                    }
                )
            }
        }
    }

    pub fn direct(&self, w: u32, h: u32, pin: Option<Point>) -> Option<Action> {
        match self {
            Self::Type(text) => Some(Action::Type { text: text.clone() }),
            Self::Key(key) => Some(Action::Keypress { key: key.clone() }),
            Self::Scroll(n) => {
                let p = pin.unwrap_or(Point { x: w / 2, y: h / 2 });
                Some(Action::Scroll {
                    x: p.x,
                    y: p.y,
                    scroll_y: *n,
                })
            }
            _ => None,
        }
    }
}

fn key(name: &str) -> Option<&'static str> {
    Some(match name {
        "tab" | "tabulator" | "tab taste" => "tab",
        "home" | "pos1" | "pos 1" | "zum anfang" | "ganz nach oben" => "home",
        "end" | "ende" | "zum ende" | "ganz nach unten" => "end",
        "bild auf" | "seite hoch" | "bild hoch" | "page up" => "pageup",
        "bild ab" | "seite runter" | "bild runter" | "page down" => "pagedown",
        "pfeil nach unten" | "pfeil runter" | "pfeil unten" | "down" | "unten" => "down",
        "pfeil nach oben" | "pfeil hoch" | "pfeil oben" | "up" | "oben" => "up",
        "pfeil nach links" | "pfeil links" | "left" | "links" => "left",
        "pfeil nach rechts" | "pfeil rechts" | "right" | "rechts" => "right",
        _ => return None,
    })
}

fn unquote(text: &str) -> &str {
    for (open, close) in [
        ('„', '“'),
        ('“', '”'),
        ('"', '"'),
        ('«', '»'),
        ('‘', '’'),
        ('\'', '\''),
    ] {
        if let Some(inner) = text.strip_prefix(open).and_then(|s| s.strip_suffix(close)) {
            return inner;
        }
    }
    text
}

fn one(raw: &str) -> Result<Step> {
    static INTRO: OnceLock<Regex> = OnceLock::new();
    let intro = INTRO.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:(?:hey|hallo|hello|ok|okay)\s+)?(?:james(?: mini)?|mini|freefall)[,.!:]?\s+",
        )
        .unwrap()
    });
    let raw = raw.trim();
    let raw = intro.find(raw).map_or(raw, |m| &raw[m.end()..]);
    static TYPE: OnceLock<Regex> = OnceLock::new();
    let literal = TYPE.get_or_init(|| {
        Regex::new(r"(?i)^(?:bitte\s+)?(?:tippe?|schreib(?:e)?|type|text eingeben|gib ein)(?:\s*:\s*|\s+)(.+)$").unwrap()
    });
    if let Some(c) = literal.captures(raw) {
        let text = unquote(c.get(1).unwrap().as_str()).to_string();
        let step = Step::Type(text);
        step.direct(1, 1, None).unwrap().validate(1, 1)?;
        return Ok(step);
    }
    let lower = normalize(raw);
    let s = lower.strip_prefix("bitte ").unwrap_or(&lower);
    let s = s.strip_suffix(" bitte").unwrap_or(s);
    if matches!(
        s,
        "lies"
            | "lies vor"
            | "lies den text"
            | "lies den text vor"
            | "text lesen"
            | "text erkennen"
            | "text anzeigen"
            | "fenstertext"
            | "was steht hier"
            | "was steht da"
            | "was steht im fenster"
            | "was steht auf dem bildschirm"
            | "lies mir den text vor"
            | "lies mir das vor"
            | "lies das fenster vor"
            | "read text"
    ) {
        return Ok(Step::Read);
    }
    if matches!(
        s,
        "uebersicht"
            | "zeige alles"
            | "zeig alles"
            | "zeig mir alles"
            | "zeige mir alles"
            | "nummeriere die schaltflaechen"
            | "zeige mir die schaltflaechen"
            | "was siehst du hier"
            | "was kann ich hier anklicken"
            | "overview"
            | "bedienelemente"
            | "was siehst du"
            | "was ist hier"
            | "was kann ich anklicken"
            | "was ist sichtbar"
            | "zeig mir die schaltflaechen"
    ) {
        return Ok(Step::Overview);
    }
    if let Some(k) = key(s) {
        return Ok(Step::Key(k.into()));
    }
    for prefix in ["druecke ", "drueck ", "taste ", "press ", "gehe ", "geh "] {
        if let Some(k) = s.strip_prefix(prefix) {
            let name = k
                .strip_prefix("die taste ")
                .or_else(|| k.strip_prefix("auf "))
                .unwrap_or(k);
            return key(name).map(|name| Step::Key(name.into())).ok_or_else(|| {
                anyhow::anyhow!(
                    "Nur Navigationstasten wie Tab, Ende oder Pfeil links sind erlaubt."
                )
            });
        }
    }
    if matches!(
        s,
        "weiter runter" | "weiter nach unten" | "nach unten" | "runter" | "nach oben" | "hoch"
    ) || ["scroll ", "scrolle ", "scrollen ", "rolle ", "blaettere "]
        .iter()
        .any(|v| s.starts_with(v))
    {
        let mut direction = 0;
        let mut count = None;
        for token in s.split_whitespace() {
            match token {
                "scroll" | "scrolle" | "scrollen" | "rolle" | "blaettere" | "nach" | "mal"
                | "weiter" | "bisschen" | "stueck" | "zeilen" | "zeile" | "rasten" | "seiten"
                | "seite" => {}
                "oben" | "hoch" | "aufwaerts" | "up" if direction == 0 => direction = -1,
                "unten" | "runter" | "ab" | "abwaerts" | "down" if direction == 0 => direction = 1,
                value if count.is_none() => {
                    count = Some(match value.trim_end_matches("mal") {
                        "ein" | "eine" | "eins" => 1,
                        "zwei" => 2,
                        "drei" => 3,
                        "vier" => 4,
                        "fuenf" => 5,
                        "sechs" => 6,
                        "sieben" => 7,
                        "acht" => 8,
                        "neun" => 9,
                        "zehn" => 10,
                        n => n.parse::<i32>().unwrap_or(0),
                    });
                }
                _ => bail!("Beispiel für einen Scrollbefehl: „Scrolle drei Mal nach unten“."),
            }
        }
        let count = count.unwrap_or(if s.contains("bisschen") || s.contains("stueck") {
            1
        } else {
            3
        });
        ensure!(
            direction != 0 && (1..=10).contains(&count),
            "Gib eine Richtung und höchstens zehn Scrollschritte an."
        );
        return Ok(Step::Scroll(direction * count));
    }
    static POINTER: OnceLock<Regex> = OnceLock::new();
    let pattern = POINTER.get_or_init(|| {
        Regex::new(concat!(
            r"(?i)^(?:(?:bitte|please)\s+)?",
            r"(doppelklick(?:e)?|double click|klick(?:e)?|click|zeig(?:e)?(?: mir)?|markier(?:e)?|",
            r"finde?|such(?:e)?|wo ist|wo finde ich|wo sehe ich|wo steckt|wo gibt es|",
            r"show(?: me)?|where is|bewege (?:die maus|den mauszeiger)|move)",
            r"(?:\s+|$)(?:(?:bitte|please)\s+)?(?:(?:auf|zu|zum|zur|on|to)\s+)?",
            r"(?:(?:das feld|die schaltfläche|den button|den|die|das|der|the)\s+)?(.*)$"
        ))
        .unwrap()
    });
    if let Some(c) = pattern.captures(raw) {
        let verb = c[1].to_lowercase();
        let kind = if verb.starts_with('d') {
            Pointer::Double
        } else if verb.starts_with("klick") || verb == "click" {
            Pointer::Click
        } else if verb.starts_with("bewege") || verb == "move" {
            Pointer::Move
        } else {
            Pointer::Show
        };
        let label = c[2].trim().trim_end_matches(['.', '?', '!']).trim_end();
        let label = label
            .strip_suffix(" bitte")
            .unwrap_or(label)
            .trim_end_matches(',')
            .trim_end();
        let label = if matches!(kind, Pointer::Click | Pointer::Double) {
            label.strip_suffix(" an").unwrap_or(label)
        } else {
            label
        };
        let label = unquote(label);
        if label.is_empty() && verb == "suche" {
            return Ok(Step::Point(Pointer::Show, "Suche".into()));
        }
        let label = if matches!(
            normalize(label).as_str(),
            "hier" | "dort" | "hierhin" | "here" | "there" | "markierung" | "den punkt" | "punkt"
        ) {
            ""
        } else {
            label
        };
        return Ok(Step::Point(kind, label.to_owned()));
    }
    Ok(Step::Ask(raw.into()))
}

/// Explizite Zeilen trennen Schritte. Im Diktat trennen wir nur außerhalb eines Textbefehls.
pub fn parse(input: &str) -> Result<Vec<Step>> {
    static NEXT: OnceLock<Regex> = OnceLock::new();
    let sep = NEXT.get_or_init(|| {
        Regex::new(
            r"(?i)(?:\s*→\s*|(?:[,.;]\s*|\s+)(?:und\s+)?(?:dann|danach|anschließend|then)\s+)",
        )
        .unwrap()
    });
    ensure!(
        input.chars().count() <= 2000,
        "Maximal 2.000 Zeichen je Auftrag."
    );
    let mut steps = vec![];
    for line in input.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let mut rest = line;
        loop {
            let split = sep.find(rest);
            let mut item = one(split.map_or(rest, |m| &rest[..m.start()]))?;
            if let Some(m) = split {
                if matches!(item, Step::Type(_)) && !m.as_str().contains('→') {
                    item = one(rest)?;
                    rest = "";
                } else {
                    rest = rest[m.end()..].trim_start();
                }
            } else {
                rest = "";
            }
            steps.push(item);
            ensure!(
                steps.len() <= 12,
                "Bitte teile den Auftrag in höchstens zwölf Schritte."
            );
            if rest.is_empty() {
                break;
            }
        }
    }
    ensure!(!steps.is_empty(), "Was möchtest du im Fenster tun?");
    Ok(steps)
}
