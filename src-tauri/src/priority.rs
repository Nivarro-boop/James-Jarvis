//! Rechnet James mit voller Kraft (KI-Antwort, Spracherkennung), läuft der Prozess mit
//! niedrigerer Priorität. Andere Programme, Maus und Spiele bleiben dann flüssig; James nimmt
//! sich nur Rechenzeit, die sonst ungenutzt bliebe. Danach gilt wieder die normale Priorität.
//!
//! Die Fenster der Oberfläche (WebView2) sind eigene Prozesse und bleiben davon unberührt.

use std::sync::Mutex;

/// Wie viele Rechenaufgaben gerade laufen. Erst wenn die letzte endet, gilt wieder „normal“.
static ACTIVE: Mutex<usize> = Mutex::new(0);

/// Senkt die Priorität, solange der Wächter lebt.
pub struct Background(());

/// Beginnt eine rechenintensive Aufgabe.
pub fn background() -> Background {
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if *active == 0 {
        set(true);
    }
    *active += 1;
    Background(())
}

impl Drop for Background {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        *active = active.saturating_sub(1);
        if *active == 0 {
            set(false);
        }
    }
}

#[cfg(windows)]
fn set(low: bool) {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
    };
    let class = if low {
        BELOW_NORMAL_PRIORITY_CLASS
    } else {
        NORMAL_PRIORITY_CLASS
    };
    // Schlägt das fehl, rechnet James eben mit normaler Priorität weiter.
    let _ = unsafe { SetPriorityClass(GetCurrentProcess(), class) };
}

#[cfg(not(windows))]
fn set(_low: bool) {}

/// Rechenkerne für eine lange Rechnung: drei Viertel der echten Kerne (8 Kerne: 6), damit der
/// PC bedienbar bleibt. Mehr Kerne machen eine Antwort kaum schneller, weil der Speicher bremst.
pub fn compute_threads() -> usize {
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    cores_to_use(logical)
}

fn cores_to_use(logical: usize) -> usize {
    let cores = (logical / 2).max(1);
    (cores - cores / 4).clamp(1, 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_cores_free() {
        assert_eq!(cores_to_use(16), 6);
        assert_eq!(cores_to_use(8), 3);
        assert_eq!(cores_to_use(4), 2);
        assert_eq!(cores_to_use(2), 1);
        assert_eq!(cores_to_use(1), 1);
        assert_eq!(cores_to_use(64), 16);
    }

    #[test]
    fn nested_tasks_keep_count() {
        // Andere Tests können parallel rechnen: nur den eigenen Anteil prüfen.
        let first = background();
        let second = background();
        assert!(*ACTIVE.lock().unwrap() >= 2);
        drop(first);
        drop(second);
    }
}
