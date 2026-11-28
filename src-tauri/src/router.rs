//! Automatik: leichte Fragen beantwortet das kleine Modell auf dem PC, schwere ein starkes Cloud-Modell.
//!
//! Die Entscheidung kostet keine Rechenzeit: Sie prüft nur den Text der Frage, ohne ein Modell zu fragen.

use crate::config::Settings;

/// Cloud-Anbieter, an die die Automatik schwere Fragen geben darf.
pub const CLOUD_PROVIDERS: [&str; 4] = ["chatgpt", "openai", "anthropic", "gemini"];

/// Warum eine Frage in die Cloud geht oder lokal bleibt. Erscheint in der Aktivität.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Route {
    Local,
    Cloud(&'static str),
}

/// Ist die Automatik eingeschaltet? Nur mit lokalem Hauptmodell und gewähltem Cloud-Anbieter.
pub fn auto_cloud(settings: &Settings) -> Option<&str> {
    let cloud = settings.auto_cloud.as_str();
    (matches!(settings.provider.as_str(), "ollama" | "lmstudio")
        && CLOUD_PROVIDERS.contains(&cloud))
    .then_some(cloud)
}

/// Name des Anbieters für die Anzeige.
pub fn label(provider: &str) -> &'static str {
    match provider {
        "chatgpt" => "ChatGPT",
        "openai" => "OpenAI",
        "anthropic" => "Claude",
        "gemini" => "Gemini",
        "lmstudio" => "LM Studio",
        _ => "Ollama",
    }
}

/// Einstellungen für schwere Arbeit (Autopilot, Money Engine): bei eingeschalteter Automatik der Cloud-Anbieter.
pub fn heavy_settings(settings: &Settings) -> Settings {
    let mut heavy = settings.clone();
    if let Some(cloud) = auto_cloud(settings) {
        heavy.provider = cloud.to_string();
    }
    heavy
}

/// Einstellungen für genau diese Frage.
pub fn settings_for(settings: &Settings, route: Route) -> Settings {
    match route {
        Route::Local => settings.clone(),
        Route::Cloud(_) => heavy_settings(settings),
    }
}

/// Wörter, die auf aufwendige Denkarbeit hindeuten (klein geschrieben, als Wortanfang gesucht).
const HARD_WORDS: &[(&str, &str)] = &[
    ("programmier", "Programmieren"),
    ("code", "Programmieren"),
    ("skript", "Programmieren"),
    ("script", "Programmieren"),
    ("debug", "Programmieren"),
    ("bug", "Programmieren"),
    ("python", "Programmieren"),
    ("javascript", "Programmieren"),
    ("typescript", "Programmieren"),
    ("rust", "Programmieren"),
    ("sql", "Programmieren"),
    ("html", "Programmieren"),
    ("regex", "Programmieren"),
    ("algorithm", "Programmieren"),
    ("analysier", "Analyse"),
    ("analyse", "Analyse"),
    ("vergleich", "Vergleich"),
    ("bewert", "Analyse"),
    ("recherch", "Recherche"),
    ("strategie", "Planung"),
    ("businessplan", "Planung"),
    ("konzept", "Planung"),
    ("plane ", "Planung"),
    ("planung", "Planung"),
    ("aufsatz", "Langer Text"),
    ("essay", "Langer Text"),
    ("artikel", "Langer Text"),
    ("bewerbung", "Langer Text"),
    ("anschreiben", "Langer Text"),
    ("lebenslauf", "Langer Text"),
    ("geschichte schreib", "Langer Text"),
    ("schreib mir einen", "Langer Text"),
    ("schreib einen", "Langer Text"),
    ("formulier", "Langer Text"),
    ("zusammenfass", "Zusammenfassung"),
    ("fasse", "Zusammenfassung"),
    ("übersetz", "Übersetzung"),
    ("erklär ausführlich", "Erklärung"),
    ("ausführlich", "Erklärung"),
    ("schritt für schritt", "Erklärung"),
    ("beweis", "Mathematik"),
    ("herleit", "Mathematik"),
    ("gleichung", "Mathematik"),
    ("integral", "Mathematik"),
    ("ableitung", "Mathematik"),
    ("wahrscheinlichkeit", "Mathematik"),
    ("warum ", "Erklärung"),
    ("wieso ", "Erklärung"),
    ("optimier", "Analyse"),
    ("verbesser", "Analyse"),
    ("überarbeit", "Langer Text"),
    ("korrigier", "Langer Text"),
];

/// Kurze Rückfragen wie „mach weiter“ bleiben beim Anbieter der vorigen Antwort.
const FOLLOW_UPS: &[&str] = &[
    "weiter",
    "mach weiter",
    "und weiter",
    "ja",
    "ja bitte",
    "genau",
    "nochmal",
    "noch mal",
    "mehr",
    "mehr davon",
    "ausführlicher",
    "kürzer",
    "länger",
    "anders",
    "warum",
    "wieso",
    "und dann",
    "und jetzt",
    "fertig machen",
    "mach das",
    "passt",
    "ok",
    "okay",
];

/// Ab so vielen Zeichen braucht eine Frage meist mehr als ein kleines Modell.
const LONG_QUESTION: usize = 280;

/// Entscheidet, wer die Frage beantwortet. `previous_cloud`: Die letzte Antwort kam aus der Cloud.
pub fn route(text: &str, previous_cloud: bool) -> Route {
    let lower = text.trim().to_lowercase();
    let bare = lower.trim_end_matches(['.', '!', '?', ' ']);
    if previous_cloud && (FOLLOW_UPS.contains(&bare) || bare.chars().count() <= 12) {
        return Route::Cloud("Fortsetzung");
    }
    if lower.contains("```") || lower.lines().count() >= 4 {
        return Route::Cloud("Code oder langer Text");
    }
    if lower.chars().count() >= LONG_QUESTION {
        return Route::Cloud("Lange Frage");
    }
    // Typische Code-Zeichen in kurzen Fragen.
    if ["();", "=>", "fn ", "def ", "{ ", "</", "::"]
        .iter()
        .any(|s| lower.contains(s))
    {
        return Route::Cloud("Programmieren");
    }
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != 'ä' && c != 'ö' && c != 'ü' && c != 'ß')
        .filter(|w| !w.is_empty())
        .collect();
    let padded = format!(" {lower} ");
    for (word, reason) in HARD_WORDS {
        let hit = if word.contains(' ') {
            padded.contains(word)
        } else {
            words.iter().any(|w| w.starts_with(word))
        };
        if hit {
            return Route::Cloud(reason);
        }
    }
    Route::Local
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_settings(cloud: &str) -> Settings {
        Settings {
            provider: "ollama".into(),
            auto_cloud: cloud.into(),
            ..Settings::default()
        }
    }

    #[test]
    fn everyday_questions_stay_on_the_pc() {
        for q in [
            "Wie spät ist es?",
            "Wie wird das Wetter morgen in Wien?",
            "Erinnere mich in 10 Minuten an den Tee",
            "Stell einen Timer auf 5 Minuten",
            "Notiere: Milch kaufen",
            "Was ist 17 mal 23?",
            "Hallo James",
            "Spiel Musik",
            "Öffne das Programm Spotify",
            "Funktioniert mein Mikrofon?",
            "Was ist die Hauptstadt von Portugal?",
        ] {
            assert_eq!(route(q, false), Route::Local, "{q}");
        }
    }

    #[test]
    fn demanding_questions_go_to_the_cloud() {
        for q in [
            "Schreib mir ein Python-Skript, das Dateien umbenennt",
            "Kannst du diesen Code debuggen: fn main() { }",
            "Analysiere die Vor- und Nachteile von Wärmepumpen",
            "Vergleich Tesla Model 3 und VW ID.3",
            "Schreib einen Bewerbungsbrief als Elektriker",
            "Fasse diesen Text zusammen",
            "Übersetze das ins Englische",
            "Warum ist der Himmel blau?",
            "Erstelle eine Strategie für meinen Etsy-Shop",
            "Leite die Formel her und beweise sie",
        ] {
            assert!(matches!(route(q, false), Route::Cloud(_)), "{q}");
        }
        assert_eq!(route(&"a".repeat(300), false), Route::Cloud("Lange Frage"));
        assert_eq!(
            route("```\nlet x = 1;\n```", false),
            Route::Cloud("Code oder langer Text")
        );
    }

    #[test]
    fn short_follow_ups_stay_in_the_cloud() {
        assert_eq!(route("mach weiter", true), Route::Cloud("Fortsetzung"));
        assert_eq!(route("Ja bitte!", true), Route::Cloud("Fortsetzung"));
        assert_eq!(route("mach weiter", false), Route::Local);
        // Eine neue Alltagsfrage nach einer Cloud-Antwort geht wieder lokal.
        assert_eq!(route("Wie wird das Wetter morgen?", true), Route::Local);
    }

    #[test]
    fn automatic_mode_needs_a_local_model_and_a_cloud_choice() {
        assert_eq!(auto_cloud(&local_settings("chatgpt")), Some("chatgpt"));
        assert_eq!(auto_cloud(&local_settings("")), None);
        assert_eq!(auto_cloud(&local_settings("mock")), None);
        let cloud_main = Settings {
            provider: "openai".into(),
            auto_cloud: "chatgpt".into(),
            ..Settings::default()
        };
        assert_eq!(auto_cloud(&cloud_main), None);
        assert_eq!(
            heavy_settings(&local_settings("anthropic")).provider,
            "anthropic"
        );
        assert_eq!(heavy_settings(&local_settings("")).provider, "ollama");
        assert_eq!(
            settings_for(&local_settings("gemini"), Route::Local).provider,
            "ollama"
        );
        assert_eq!(
            settings_for(&local_settings("gemini"), Route::Cloud("x")).provider,
            "gemini"
        );
    }
}
