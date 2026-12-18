//! Sprach- und Schreibvarianten auflösen, aber nie blind die erste von mehreren Stellen nehmen.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Control,
    Word,
    Line,
    Pin,
}

/// Die Rolle stammt aus der Anwendung selbst. OCR liefert nur Text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Field,
    Menu,
    Link,
    Title,
    Text,
    Other,
}

impl Role {
    pub fn interactive(self) -> bool {
        matches!(self, Self::Button | Self::Field | Self::Menu | Self::Link)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Button => "Schaltfläche",
            Self::Field => "Eingabefeld",
            Self::Menu => "Menüeintrag",
            Self::Link => "Link",
            Self::Title => "Überschrift",
            Self::Text => "Text",
            Self::Other => "Element",
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Spot {
    #[serde(skip)]
    pub role: Role,
    pub label: String,
    pub source: Source,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Spot {
    pub fn pin(p: Point) -> Self {
        Self {
            label: "Deine Markierung".into(),
            source: Source::Pin,
            role: Role::Other,
            x: p.x,
            y: p.y,
            width: 1,
            height: 1,
        }
    }
    pub fn visible(&self, w: u32, h: u32) -> bool {
        self.x < w
            && self.y < h
            && self.width > 0
            && self.height > 0
            && self.width <= w
            && self.height <= h
            && !self.label.trim().is_empty()
    }
    fn overlaps(&self, other: &Self) -> bool {
        self.x.abs_diff(other.x) <= self.width.max(other.width) / 2
            && self.y.abs_diff(other.y) <= self.height.max(other.height) / 2
    }
}

pub fn normalize(s: &str) -> String {
    let mut result = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => result.push_str("ae"),
            'ö' => result.push_str("oe"),
            'ü' => result.push_str("ue"),
            'ß' => result.push_str("ss"),
            _ if c.is_alphanumeric() => result.push(c),
            _ if !result.is_empty() && !result.ends_with(' ') => result.push(' '),
            _ => {}
        }
    }
    result.trim_end().to_owned()
}

#[derive(Default, Debug)]
pub struct Screen {
    pub spots: Vec<Spot>,
}

impl Screen {
    pub fn text(&self) -> String {
        let lines = self
            .spots
            .iter()
            .filter(|s| s.source == Source::Line)
            .map(|s| s.label.as_str())
            .collect::<Vec<_>>();
        let text = if lines.is_empty() {
            self.spots
                .iter()
                .filter(|s| s.source == Source::Control)
                .map(|s| s.label.as_str())
                .collect::<Vec<_>>()
                .join(" · ")
        } else {
            lines.join("\n")
        };
        text.chars().take(12000).collect()
    }

    pub fn matches(&self, label: &str) -> Vec<Spot> {
        let q = normalize(label);
        let mut matches = Vec::new();
        for spot in &self.spots {
            let name = normalize(&spot.label);
            let rank = if name == q && (!q.is_empty() || label.trim() == spot.label.trim()) {
                0
            } else if !q.is_empty() && format!(" {name} ").contains(&format!(" {q} ")) {
                1
            } else if q.len() >= 4 && name.contains(&q) {
                2
            } else {
                continue;
            };
            let source = match spot.source {
                Source::Control => 0,
                Source::Word => 1,
                _ => 2,
            };
            matches.push(((rank, source, spot.y, spot.x), spot));
        }
        matches.sort_by_key(|(score, _)| *score);
        let mut hits: Vec<Spot> = Vec::new();
        if let Some(((best, ..), _)) = matches.first() {
            for ((rank, ..), spot) in &matches {
                if rank != best || hits.len() >= 12 {
                    break;
                }
                if !hits.iter().any(|existing| existing.overlaps(spot)) {
                    hits.push((*spot).clone());
                }
            }
        }
        hits
    }

    // Kurze Übersicht für die lokale KI. Keine Dateien, Screenshots oder nicht sichtbaren Werte.
    pub fn numbered(&self) -> Vec<&Spot> {
        let mut items: Vec<&Spot> = Vec::new();
        let mut bytes = 0;
        for spot in self.spots.iter().filter(|s| s.source != Source::Word) {
            if items.len() >= 100 || bytes + spot.label.len() > 5400 {
                break;
            }
            // UI-Automatisierung und OCR melden oft dieselbe Schaltfläche.
            if let Some(other) = items.iter_mut().find(|other| {
                other.overlaps(spot) && normalize(&other.label) == normalize(&spot.label)
            }) {
                // Manche Apps melden die Beschriftung vor ihrer zugehörigen Schaltfläche.
                if !other.role.interactive() && spot.role.interactive() {
                    bytes = bytes - other.label.len() + spot.label.len();
                    *other = spot;
                }
                continue;
            }
            items.push(spot);
            bytes += spot.label.len();
        }
        items
    }
}
