//! Flüchtiges, isoliertes Übungsfenster. Nutzt dieselbe Planung und dieselben
//! Freigaben wie Windows. Dieser Treiber kennt keine echten Fenster-Handles.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};

pub const PRACTICE: &str = "practice";
#[derive(Default)]
pub struct Practice(Mutex<Atlas>);

#[derive(Default)]
struct Atlas {
    query: String,
    saved: bool,
    second: bool,
    focus: usize,
}

impl Atlas {
    fn spots(&self) -> Vec<Spot> {
        [
            (Role::Field, "Suche", 712, 62, 296, 54),
            (
                Role::Button,
                if self.saved { "Gemerkt" } else { "Merken" },
                761,
                468,
                178,
                62,
            ),
            (
                Role::Title,
                if self.second {
                    "Küstenpfad"
                } else {
                    "Bergsee"
                },
                194,
                451,
                264,
                58,
            ),
            (Role::Text, "Atlas", 130, 62, 174, 54),
        ]
        .into_iter()
        .map(|(role, label, x, y, width, height)| Spot {
            role,
            label: label.to_string(),
            x,
            y,
            width,
            height,
            source: Source::Control,
        })
        .collect()
    }
    fn frame(&self) -> Frame {
        let spots = self.spots();
        let query = if self.query.is_empty() {
            "Suche".into()
        } else {
            let text: String = self
                .query
                .chars()
                .rev()
                .take(17)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            text.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let svg = include_str!("atlas.svg")
            .replace("{{sky}}", if self.second { "#8f88df" } else { "#5ec4c0" })
            .replace(
                "{{horizon}}",
                if self.second { "#ff9b7a" } else { "#fce4a2" },
            )
            .replace("{{title}}", &spots[2].label)
            .replace(
                "{{status}}",
                if self.second {
                    "02 / 02   ·   Atlantik"
                } else {
                    "01 / 02   ·   Alpen"
                },
            )
            .replace(
                "{{distance}}",
                if self.second {
                    "6,8 km    ·    1 h 40 min"
                } else {
                    "8,2 km    ·    2 h 15 min"
                },
            )
            .replace("{{save}}", &spots[1].label)
            .replace("{{fill}}", if self.saved { "#aaf4ce" } else { "#153e43" })
            .replace("{{ink}}", if self.saved { "#153e43" } else { "white" })
            .replace(
                "{{border}}",
                if self.focus == 1 {
                    "#008268"
                } else {
                    "#deded6"
                },
            )
            .replace(
                "{{outline}}",
                if self.focus == 2 { "#13d0a5" } else { "none" },
            )
            .replace("{{query}}", &query);
        Frame {
            target: Target {
                id: PRACTICE.into(),
                title: "Atlas · Übungsfenster".into(),
                program: "James Mini".into(),
                control: true,
            },
            image: format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg)),
            width: 920,
            height: 552,
            native: (920, 552),
            focus: self.focus as isize,
        }
    }
}

impl Desktop for Practice {
    fn capture(&self, id: &str) -> Result<Frame> {
        ensure!(id == PRACTICE, "Ungültiges Übungsfenster.");
        Ok(self.0.lock().unwrap().frame())
    }
    fn inspect(&self, _: &Frame) -> Result<Screen> {
        let state = self.0.lock().unwrap();
        let mut spots = state.spots();
        if !state.query.is_empty() {
            spots[0].label = format!("Suche · {}", state.query);
        }
        Ok(Screen { spots })
    }
    fn point(&self, _: &Frame, _: Point, stop: &Stop) -> Result<()> {
        stop.check()
    }
    fn navigate(&self, frame: &Frame, actions: &[Action], stop: &Stop) -> Result<()> {
        let mut current = frame.clone();
        for action in actions {
            ensure!(
                matches!(action, Action::Scroll { .. } | Action::Keypress { .. }),
                "Nur Navigation."
            );
            self.apply(&current, action, stop)?;
            current = self.capture(PRACTICE)?;
        }
        Ok(())
    }
    fn apply(&self, expected: &Frame, action: &Action, stop: &Stop) -> Result<()> {
        let mut a = self.0.lock().unwrap();
        stop.check()?;
        ensure!(
            a.frame() == *expected,
            "Das Übungsfenster hat sich geändert."
        );
        action.validate(expected.width, expected.height)?;
        match action {
            Action::Click { x, y } | Action::DoubleClick { x, y } => {
                let hit = a.spots().iter().position(|s| {
                    s.x.abs_diff(*x) <= s.width / 2 && s.y.abs_diff(*y) <= s.height / 2
                });
                match hit {
                    Some(0) => a.focus = 1,
                    Some(1) => {
                        a.saved = !a.saved;
                        a.focus = 2;
                    }
                    _ => a.focus = 0,
                }
            }
            Action::Type { text } => {
                ensure!(a.focus == 1, "Klicke in der Übung zuerst auf „Suche“.");
                a.query.push_str(text);
            }
            Action::Scroll { scroll_y, .. } => a.second = *scroll_y > 0,
            Action::Keypress { key } if key == "tab" => a.focus = 1 + a.focus % 2,
            Action::Keypress { key } => {
                a.second = matches!(key.as_str(), "end" | "down" | "right" | "pagedown")
            }
            Action::Move { .. } => {}
        }
        Ok(())
    }
}
