//! Natürliche Vorlesestimme über die OpenAI-Sprachausgabe (Text-to-Speech).
//! Der Text geht an OpenAI; zurück kommt MP3-Audio, das das Fenster abspielt.

use serde_json::{json, Value};

pub const MODEL: &str = "gpt-4o-mini-tts";
pub const DEFAULT_VOICE: &str = "marin";
/// Stimmen, die das Modell anbietet. Andere Namen werden abgelehnt.
pub const VOICES: &[&str] = &[
    "marin", "cedar", "alloy", "ash", "ballad", "coral", "echo", "fable", "nova", "onyx", "sage",
    "shimmer", "verse",
];
/// OpenAI nimmt höchstens 4096 Zeichen je Anfrage an.
pub const MAX_CHARS: usize = 4096;

const INSTRUCTIONS: &str = "Sprich in klarem, natürlichem Deutsch mit ruhiger Präsenz. \
Klinge wie ein aufmerksamer Gesprächspartner. Setze kurze, hörbare Pausen zwischen Gedanken, \
betone die entscheidenden Wörter leicht und sprich Namen und Zahlen verständlich aus. \
Nutze natürliche Satzmelodie und einen ruhigen Abschluss. Stelle Rückfragen mit lebendiger, aufmerksamer Intonation.";

pub const PREVIEW_TEXT: &str = "Hallo, ich bin James. Ich habe zwei passende Aufträge gefunden. Soll ich dir den kürzeren zuerst zeigen?";

pub const DEFAULT_MALE_VOICE: &str = "cedar";

/// Gewählte Stimme. Ohne Wahl: Standardstimme passend zu Frau/Mann.
pub fn voice_or_default<'a>(voice: &'a str, gender: &str) -> &'a str {
    if !voice.is_empty() {
        voice
    } else if gender == "male" {
        DEFAULT_MALE_VOICE
    } else {
        DEFAULT_VOICE
    }
}

/// Nur wenn der Nutzer die OpenAI-Stimme gewählt hat, darf Text an OpenAI gehen.
pub fn engine_uses_openai(engine: &str) -> bool {
    engine == "openai"
}

pub fn valid_voice(voice: &str) -> bool {
    voice.is_empty() || VOICES.contains(&voice)
}

/// Anfrage an `/v1/audio/speech`. Fehler, wenn Text leer, zu lang oder Stimme unbekannt ist.
pub fn request_body(text: &str, voice: &str, gender: &str) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Kein Text zum Vorlesen.".into());
    }
    if text.chars().count() > MAX_CHARS {
        return Err("Der Text ist zum Vorlesen zu lang.".into());
    }
    if !valid_voice(voice) {
        return Err("Unbekannte OpenAI-Stimme.".into());
    }
    Ok(json!({
        "model": MODEL,
        "voice": voice_or_default(voice, gender),
        "input": text,
        "instructions": INSTRUCTIONS,
        "response_format": "mp3",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_uses_default_voice_and_mp3() {
        let body = request_body("  Hallo  ", "", "").unwrap();
        assert_eq!(body["voice"], "marin");
        assert_eq!(body["input"], "Hallo");
        assert_eq!(body["model"], MODEL);
        assert_eq!(body["response_format"], "mp3");
    }

    #[test]
    fn only_the_openai_engine_sends_text_out() {
        assert!(engine_uses_openai("openai"));
        for other in ["auto", "piper", "system", "elevenlabs", ""] {
            assert!(!engine_uses_openai(other));
        }
    }

    #[test]
    fn body_rejects_empty_long_text_and_unknown_voice() {
        assert!(request_body(" ", "", "").is_err());
        assert!(request_body(&"a".repeat(MAX_CHARS + 1), "", "").is_err());
        assert!(request_body("Hallo", "robot", "").is_err());
        assert_eq!(
            request_body("Hallo", "cedar", "female").unwrap()["voice"],
            "cedar"
        );
        assert_eq!(request_body("Hallo", "", "male").unwrap()["voice"], "cedar");
        assert_eq!(
            request_body("Hallo", "", "female").unwrap()["voice"],
            "marin"
        );
    }
}
