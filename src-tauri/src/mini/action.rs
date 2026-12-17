use anyhow::{ensure, Result};
use serde::Serialize;

// Eingaben entstehen nur im Rust-Kern. Es existiert kein IPC zum Ausführen fremder Befehlslisten.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Click { x: u32, y: u32 },
    DoubleClick { x: u32, y: u32 },
    Move { x: u32, y: u32 },
    Scroll { x: u32, y: u32, scroll_y: i32 },
    Type { text: String },
    Keypress { key: String },
}

impl Action {
    pub fn point(&self) -> Option<(u32, u32)> {
        match self {
            Self::Click { x, y }
            | Self::DoubleClick { x, y }
            | Self::Move { x, y }
            | Self::Scroll { x, y, .. } => Some((*x, *y)),
            _ => None,
        }
    }

    pub fn validate(&self, width: u32, height: u32) -> Result<()> {
        if let Some((x, y)) = self.point() {
            ensure!(
                x < width && y < height,
                "Die Position liegt außerhalb des ausgewählten Fensters."
            );
        }
        match self {
            Self::Scroll { scroll_y, .. } => {
                ensure!(
                    (1..=10).contains(&scroll_y.unsigned_abs()),
                    "Nur kurzes vertikales Scrollen ist möglich."
                );
            }
            Self::Type { text } => {
                ensure!(!text.is_empty() && text.encode_utf16().count()<=400 && !text.chars().any(|c| c.is_control() ||
                    matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')),
                    "Nur sichtbarer, einzeiliger Text mit bis zu 400 Zeichen ist erlaubt.");
            }
            Self::Keypress { key } => {
                ensure!(
                    matches!(
                        key.as_str(),
                        "up" | "down"
                            | "left"
                            | "right"
                            | "home"
                            | "end"
                            | "pageup"
                            | "pagedown"
                            | "tab"
                    ),
                    "Nur einzelne Navigationstasten sind möglich."
                );
            }
            _ => {}
        }
        Ok(())
    }
}
