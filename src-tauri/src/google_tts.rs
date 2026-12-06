//! Google-Stimme über die Sprachausgabe der Gemini API.
//! Nutzt den gespeicherten Gemini-API-Schlüssel. Der Text geht an Google; zurück kommt
//! rohes PCM-Audio (16 Bit, mono), das hier in eine WAV-Datei verpackt wird.

use serde_json::{json, Value};

/// Modelle in der Reihenfolge, in der sie versucht werden. Fehlt das neuere, folgt das ältere.
pub const MODELS: &[&str] = &[
    "gemini-3.1-flash-tts-preview",
    "gemini-2.5-flash-preview-tts",
];
pub const DEFAULT_VOICE: &str = "Kore";
pub const DEFAULT_MALE_VOICE: &str = "Charon";
/// Vorgefertigte Stimmen der Gemini-Sprachausgabe. Andere Namen werden abgelehnt.
pub const VOICES: &[&str] = &[
    "Kore",
    "Charon",
    "Aoede",
    "Leda",
    "Puck",
    "Fenrir",
    "Orus",
    "Zephyr",
    "Sulafat",
    "Achird",
    "Algieba",
    "Despina",
    "Gacrux",
    "Iapetus",
    "Schedar",
    "Umbriel",
    "Vindemiatrix",
    "Sadaltager",
];
/// Rohes PCM ist groß: Längere Texte sprengen die Größenbegrenzung für Antworten (2 MiB).
/// Die App schickt Abschnitte von höchstens 280 Zeichen.
pub const MAX_CHARS: usize = 350;
/// Abtastrate, wenn die Antwort keine nennt.
const DEFAULT_RATE: u32 = 24_000;

const STYLE: &str = "Lies den folgenden Text auf Deutsch vor, natürlich, ruhig und freundlich, \
in normalem Gesprächstempo:";

pub fn engine_uses_google(engine: &str) -> bool {
    engine == "google"
}

pub fn valid_voice(voice: &str) -> bool {
    voice.is_empty() || VOICES.contains(&voice)
}

pub fn voice_or_default<'a>(voice: &'a str, gender: &str) -> &'a str {
    if !voice.is_empty() {
        voice
    } else if gender == "male" {
        DEFAULT_MALE_VOICE
    } else {
        DEFAULT_VOICE
    }
}

/// Anfrage an `models/{model}:generateContent`. Fehler bei leerem, zu langem Text oder unbekannter Stimme.
pub fn request_body(text: &str, voice: &str, gender: &str) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Kein Text zum Vorlesen.".into());
    }
    if text.chars().count() > MAX_CHARS {
        return Err("Der Text ist zum Vorlesen zu lang.".into());
    }
    if !valid_voice(voice) {
        return Err("Unbekannte Google-Stimme.".into());
    }
    Ok(json!({
        "contents": [{ "parts": [{ "text": format!("{STYLE}\n\n{text}") }] }],
        "generationConfig": {
            "responseModalities": ["AUDIO"],
            "speechConfig": {
                "voiceConfig": {
                    "prebuiltVoiceConfig": { "voiceName": voice_or_default(voice, gender) }
                }
            }
        }
    }))
}

/// Holt das Audio aus der Antwort: (PCM-Bytes, Abtastrate).
pub fn audio_from_response(body: &Value) -> Result<(Vec<u8>, u32), String> {
    use base64::Engine as _;
    let parts = body
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .ok_or("Google hat kein Audio geliefert.")?;
    let inline = parts
        .iter()
        .find_map(|part| part.get("inlineData").or_else(|| part.get("inline_data")))
        .ok_or("Google hat kein Audio geliefert.")?;
    let data = inline
        .get("data")
        .and_then(Value::as_str)
        .ok_or("Google hat kein Audio geliefert.")?;
    let pcm = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| "Das Audio von Google ist beschädigt.".to_string())?;
    if pcm.is_empty() {
        return Err("Keine Audiodaten erhalten.".into());
    }
    let mime = inline
        .get("mimeType")
        .or_else(|| inline.get("mime_type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    Ok((pcm, sample_rate(mime)))
}

/// Liest `rate=…` aus z. B. `audio/L16;codec=pcm;rate=24000`.
fn sample_rate(mime: &str) -> u32 {
    mime.split(';')
        .filter_map(|p| p.trim().strip_prefix("rate="))
        .find_map(|r| r.parse::<u32>().ok())
        .filter(|r| (8_000..=96_000).contains(r))
        .unwrap_or(DEFAULT_RATE)
}

/// Verpackt 16-Bit-Mono-PCM in eine abspielbare WAV-Datei.
pub fn wav(pcm: &[u8], rate: u32) -> Vec<u8> {
    let len = pcm.len() as u32 & !1;
    let mut out = Vec::with_capacity(44 + len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&pcm[..len as usize]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    #[test]
    fn body_picks_voice_by_gender_and_asks_for_audio() {
        let body = request_body("  Hallo  ", "", "male").unwrap();
        assert_eq!(
            body.pointer(
                "/generationConfig/speechConfig/voiceConfig/prebuiltVoiceConfig/voiceName"
            )
            .unwrap(),
            "Charon"
        );
        assert_eq!(
            body.pointer("/generationConfig/responseModalities/0")
                .unwrap(),
            "AUDIO"
        );
        let text = body
            .pointer("/contents/0/parts/0/text")
            .unwrap()
            .as_str()
            .unwrap();
        assert!(text.ends_with("\n\nHallo"));
        assert_eq!(
            request_body("Hallo", "", "")
                .unwrap()
                .pointer("/generationConfig/speechConfig/voiceConfig/prebuiltVoiceConfig/voiceName")
                .unwrap(),
            "Kore"
        );
    }

    #[test]
    fn body_rejects_empty_long_text_and_unknown_voice() {
        assert!(request_body(" ", "", "").is_err());
        assert!(request_body(&"a".repeat(MAX_CHARS + 1), "", "").is_err());
        assert!(request_body("Hallo", "marin", "").is_err());
        assert!(valid_voice("") && valid_voice("Aoede") && !valid_voice("kore"));
    }

    #[test]
    fn only_the_google_engine_sends_text_out() {
        assert!(engine_uses_google("google"));
        for other in ["openai", "martin", "system", ""] {
            assert!(!engine_uses_google(other));
        }
    }

    #[test]
    fn response_audio_is_wrapped_as_wav() {
        let pcm = vec![1u8, 0, 2, 0, 3];
        let body = json!({"candidates":[{"content":{"parts":[{"inlineData":{
            "mimeType":"audio/L16;codec=pcm;rate=16000",
            "data": base64::engine::general_purpose::STANDARD.encode(&pcm)}}]}}]});
        let (got, rate) = audio_from_response(&body).unwrap();
        assert_eq!((got.as_slice(), rate), (pcm.as_slice(), 16_000));
        let file = wav(&got, rate);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(&file[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(file[24..28].try_into().unwrap()), 16_000);
        // Ungerade Byte-Zahl: das halbe Sample am Ende fällt weg.
        assert_eq!(u32::from_le_bytes(file[40..44].try_into().unwrap()), 4);
        assert_eq!(file.len(), 48);
        assert_eq!(sample_rate("audio/L16"), 24_000);
        assert!(audio_from_response(&json!({"candidates":[]})).is_err());
    }
}
