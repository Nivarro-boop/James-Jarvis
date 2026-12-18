//! Eindeutige Hinweise aus sichtbaren Bedienelementen. Diese Auswahl ist stets
//! schreibgeschützt, auch wenn der Nutzer gerade den Modus „Bedienen“ nutzt.
use super::{normalize, Role, Screen, Source, Spot};

pub fn question(goal: &str) -> bool {
    let first = normalize(goal);
    goal.trim_end().ends_with('?')
        || matches!(
            first.split_whitespace().next(),
            Some(
                "wie"
                    | "wo"
                    | "wohin"
                    | "womit"
                    | "was"
                    | "welcher"
                    | "welche"
                    | "welches"
                    | "welchen"
                    | "wieso"
                    | "warum"
                    | "how"
                    | "what"
                    | "which"
                    | "where"
                    | "why"
            )
        )
}

fn contains(sentence: &str, phrase: &str) -> bool {
    sentence.contains(&format!(" {phrase} "))
}

// Nur ganze, bekannte Beschriftungen. „Nicht speichern“ ist kein Treffer für „Speichern“.
const FAVORITES: &[&str] = &[
    "merken",
    "als favorit speichern",
    "zu favoriten hinzufuegen",
    "zu den favoriten hinzufuegen",
    "favorisieren",
    "lesezeichen hinzufuegen",
    "add to favorites",
    "add to favourites",
    "bookmark",
    "save to favorites",
];
const ACTIONS: &[(&[&str], &[&str])] = &[
    (
        &["suchfeld", "suchen", "suche", "search", "search box"],
        &[
            "suche",
            "suchen",
            "suchfeld",
            "durchsuchen",
            "search",
            "find",
        ],
    ),
    (
        &["speichern", "sichern", "save"],
        &["speichern", "sichern", "save"],
    ),
    (
        &["drucken", "ausdrucken", "druck", "print"],
        &["drucken", "print"],
    ),
    (&["kopieren", "kopiere", "copy"], &["kopieren", "copy"]),
    (&["einfuegen", "paste"], &["einfuegen", "paste"]),
    (&["rueckgaengig", "undo"], &["rueckgaengig", "undo"]),
    (
        &["wiederholen", "wiederherstellen", "redo"],
        &["wiederholen", "wiederherstellen", "redo"],
    ),
    (
        &["einstellungen", "optionen", "settings"],
        &["einstellungen", "optionen", "settings", "preferences"],
    ),
    (&["zurueck", "back"], &["zurueck", "back"]),
];

fn aliases(query: &str) -> &'static [&'static str] {
    let has = |phrases: &[&str]| phrases.iter().any(|phrase| contains(query, phrase));
    if !has(&[
        "suchen", "suche", "oeffnen", "anzeigen", "search", "open", "show",
    ]) && has(&[
        "favorit",
        "favoriten",
        "favorisieren",
        "merken",
        "lesezeichen",
        "bookmark",
        "favorite",
        "favorites",
        "favourite",
        "favourites",
    ]) {
        return FAVORITES;
    }
    if has(&["speichern unter", "save as"]) {
        return &["speichern unter", "save as"];
    }
    let mut matched = ACTIONS.iter().filter(|(verbs, _)| has(verbs));
    match (matched.next(), matched.next()) {
        (Some((_, labels)), None) => labels,
        _ => &[],
    }
}

pub fn targets(screen: &Screen, goal: &str, location: bool) -> Vec<Spot> {
    let query = format!(" {} ", normalize(goal));
    let has = |words: &[&str]| words.iter().any(|word| contains(&query, word));
    if has(&[
        "nicht",
        "kein",
        "keine",
        "ohne",
        "entfernen",
        "loeschen",
        "not",
        "without",
        "remove",
        "delete",
    ]) {
        return vec![];
    }
    let wants_button = has(&["schaltflaeche", "knopf", "button"]);
    let wants_field = has(&["eingabefeld", "feld", "suchfeld", "field", "search box"]);
    if !location
        && !(wants_field
            || wants_button
            || query.starts_with(" wo ")
            || query.starts_with(" womit ")
            || query.starts_with(" wie kann ")
            || query.starts_with(" how ")
            || query.starts_with(" where "))
    {
        return vec![];
    }
    let labels = aliases(&query);
    let mut matches = Vec::new();
    for spot in screen.numbered() {
        if spot.source != Source::Control || !spot.role.interactive() {
            continue;
        }
        if (wants_button && spot.role != Role::Button) || (wants_field && spot.role != Role::Field)
        {
            continue;
        }
        let name = normalize(&spot.label);
        let hit = if labels.is_empty() {
            (wants_button || wants_field) && name.len() >= 3 && contains(&query, &name)
        } else {
            labels.contains(&name.as_str())
        };
        if hit {
            matches.push(spot.clone());
            if matches.len() == 12 {
                break;
            }
        }
    }
    matches
}

pub fn describe(spot: &Spot, w: u32, h: u32) -> String {
    let col = (spot.x as u64 * 3 / w.max(1) as u64).min(2) as usize;
    let row = (spot.y as u64 * 3 / h.max(1) as u64).min(2) as usize;
    let place = [
        ["oben links", "oben in der Mitte", "oben rechts"],
        ["links in der Mitte", "in der Mitte", "rechts in der Mitte"],
        ["unten links", "unten in der Mitte", "unten rechts"],
    ][row][col];
    format!(
        "{} „{}“ findest du {place}.",
        match spot.role {
            Role::Button => "Die Schaltfläche",
            Role::Field => "Das Eingabefeld",
            Role::Menu => "Den Menüeintrag",
            Role::Link => "Den Link",
            _ => "Das Element",
        },
        spot.label
    )
}
