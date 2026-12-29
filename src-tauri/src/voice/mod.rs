//! Bausteine für native Sprachverarbeitung. Die Spracherkennung (`stt`) und die Stimme (`tts`) nutzt auch die Tauri-App.

#![allow(dead_code)]

mod audio;
mod files;
mod player;
pub mod stt;
mod supertonic;
pub mod tts;
mod whisper;
#[cfg(windows)]
mod windows_tts;

/// Rechen-Threads: die Hälfte der logischen Kerne, höchstens zwölf (gemessen: Whisper Small braucht damit rund ein
/// Drittel weniger Zeit als mit vier). Der Prozess läuft dabei mit niedriger Priorität.
fn threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get() / 2)
        .unwrap_or(2)
        .clamp(1, 12)
}
