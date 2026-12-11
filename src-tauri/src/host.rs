//! Was der Rust-Kern von seiner Oberfläche braucht. So hängt der Kern weder an Tauri noch an
//! einem WebView: Die Tauri-App und die native Slint-Oberfläche liefern je einen eigenen Host.

use crate::events::UiEvent;
use std::sync::Arc;

/// Fensteraktionen, die die Oberfläche beim Kern anfragt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAction {
    /// Fenster zeigen; nutzt der Infobereich der nativen Oberfläche (Etappe 6).
    #[allow(dead_code)]
    Show,
    Minimize,
    ToggleMaximize,
    /// In den Infobereich schließen.
    Hide,
    Close,
}

pub trait Host: Send + Sync + 'static {
    /// Ein Ereignis an die Oberfläche (Antworttext, Zustand, Freigabe, ...).
    fn emit(&self, event: UiEvent);
    /// Windows-Mitteilung, auch wenn das Fenster verborgen ist.
    fn notify(&self, title: &str, body: &str);
    fn window(&self, action: WindowAction);
    /// Tauscht das globale Tastenkürzel; ein leeres Kürzel heißt: keines.
    fn update_hotkey(&self, old: &str, new: &str) -> Result<(), String>;
    fn set_autostart(&self, enabled: bool) -> Result<(), String>;
}

pub type HostRef = Arc<dyn Host>;

/// Host ohne Oberfläche, für Tests und Hintergrundläufe.
#[allow(dead_code)]
pub struct NullHost;

impl Host for NullHost {
    fn emit(&self, _event: UiEvent) {}
    fn notify(&self, _title: &str, _body: &str) {}
    fn window(&self, _action: WindowAction) {}
    fn update_hotkey(&self, _old: &str, _new: &str) -> Result<(), String> {
        Ok(())
    }
    fn set_autostart(&self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
}
