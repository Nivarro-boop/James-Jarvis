//! Windows-Stimme nativ: Windows.Media.SpeechSynthesis erzeugt WAV-Audio, das James selbst abspielt.
//! Kein WebView, keine Internetverbindung; es gelten die auf dem PC installierten Stimmen.

use anyhow::{anyhow, Result};
use windows::core::HSTRING;
use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceGender, VoiceInformation};
use windows::Storage::Streams::DataReader;

/// Wählt eine deutsche Stimme: zuerst nach Name (aus den Einstellungen, z. B.
/// „Microsoft Katja - German (Germany)“), sonst nach Geschlecht, sonst die erste deutsche.
fn pick_voice(wanted: &str, gender: &str) -> Option<VoiceInformation> {
    let all = SpeechSynthesizer::AllVoices().ok()?;
    let voices: Vec<VoiceInformation> = (0..all.Size().ok()?)
        .filter_map(|i| all.GetAt(i).ok())
        .collect();
    let german: Vec<&VoiceInformation> = voices
        .iter()
        .filter(|v| {
            v.Language()
                .map(|l| l.to_string().to_lowercase().starts_with("de"))
                .unwrap_or(false)
        })
        .collect();
    let short = wanted
        .split(" - ")
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if !short.is_empty() {
        let by_name = voices.iter().find(|v| {
            v.DisplayName()
                .map(|n| {
                    let name = n.to_string().to_lowercase();
                    name == short || name.contains(&short) || short.contains(&name)
                })
                .unwrap_or(false)
        });
        if let Some(voice) = by_name {
            return Some(voice.clone());
        }
    }
    let wanted_gender = match gender {
        "male" => Some(VoiceGender::Male),
        "female" => Some(VoiceGender::Female),
        _ => None,
    };
    if let Some(g) = wanted_gender {
        if let Some(voice) = german.iter().find(|v| v.Gender().ok() == Some(g)) {
            return Some((*voice).clone());
        }
    }
    german.first().map(|v| (*v).clone())
}

/// Erzeugt WAV-Audio. `rate` 1.0 = normales Tempo.
pub fn synthesize(text: &str, voice: &str, gender: &str, rate: f32) -> Result<Vec<u8>> {
    let err = |e: windows::core::Error| anyhow!("Windows-Stimme: {}", e.message());
    let synth = SpeechSynthesizer::new().map_err(err)?;
    if let Some(info) = pick_voice(voice, gender) {
        synth.SetVoice(&info).map_err(err)?;
    }
    if let Ok(options) = synth.Options() {
        let _ = options.SetSpeakingRate(rate.clamp(0.5, 3.0) as f64);
    }
    let stream = synth
        .SynthesizeTextToStreamAsync(&HSTRING::from(text))
        .map_err(err)?
        .get()
        .map_err(err)?;
    let size = stream.Size().map_err(err)? as u32;
    let input = stream.GetInputStreamAt(0).map_err(err)?;
    let reader = DataReader::CreateDataReader(&input).map_err(err)?;
    reader.LoadAsync(size).map_err(err)?.get().map_err(err)?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).map_err(err)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Braucht eine installierte Windows-Stimme.
    #[test]
    #[ignore]
    fn windows_voice_makes_wav() {
        let wav = synthesize("Hallo, ich bin James.", "", "", 1.0).unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        let pcm = super::super::audio::decode(wav).unwrap();
        assert!(pcm.samples.len() as f32 / pcm.rate as f32 / pcm.channels as f32 > 0.5);
    }
}
