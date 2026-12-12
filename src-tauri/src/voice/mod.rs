//! Bausteine für native Sprachverarbeitung. Die Spracherkennung (`stt`) nutzt auch die Tauri-App.

#![allow(dead_code)]

mod audio;
mod files;
mod player;
pub mod stt;
mod supertonic;
mod whisper;
#[cfg(windows)]
mod windows_tts;
