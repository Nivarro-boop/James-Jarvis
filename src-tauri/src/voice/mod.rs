//! Bausteine für native Sprachverarbeitung. Der Dialog ist noch nicht angebunden.

#![allow(dead_code)]

mod audio;
mod files;
mod player;
mod supertonic;
mod whisper;
#[cfg(windows)]
mod windows_tts;
