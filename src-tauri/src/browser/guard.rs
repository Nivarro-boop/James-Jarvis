//! Schutzregeln des James-Browsers. Sie gelten in Rust, unabhängig davon, was das Modell will
//! oder was auf der Seite steht:
//! - James gibt nie Kartendaten, Bankdaten, Passwörter, PINs, TANs oder Ausweisnummern ein.
//! - James drückt nie einen Knopf, der zahlungspflichtig abschließt („Kaufen“, „Zahlungspflichtig buchen“).
//! - Fragt eine Seite nach der Zahlung, hört James auf und übergibt an den Nutzer.

use super::page::{Element, Snapshot};

/// Felder, die nur der Nutzer selbst ausfüllt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sensitive {
    /// Kartennummer, Prüfziffer, Ablaufdatum, Name auf der Karte.
    Card,
    /// IBAN, BIC, Kontonummer, Bankleitzahl.
    Bank,
    /// Passwort, PIN, TAN, Einmalcode.
    Secret,
    /// Reisepass-, Ausweis- oder Dokumentnummer.
    IdDocument,
}

impl Sensitive {
    pub fn describe(self) -> &'static str {
        match self {
            Sensitive::Card => "Kartenfeld",
            Sensitive::Bank => "Bankdatenfeld",
            Sensitive::Secret => "Passwortfeld",
            Sensitive::IdDocument => "Ausweisfeld",
        }
    }

    /// Zeigt das Feld, dass die Seite nach der Zahlung fragt?
    pub fn is_payment(self) -> bool {
        matches!(self, Sensitive::Card | Sensitive::Bank)
    }
}

/// Zerlegt Text und Feldnamen in kleingeschriebene Wörter: „cardNumber“, „card_number“ und
/// „Karten-Nummer“ ergeben dieselben Teile. Umlaute werden ausgeschrieben (ä → ae).
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for c in text.chars() {
        if c.is_alphanumeric() {
            // Grenze in camelCase: „cardNumber“ → „card“, „number“.
            if c.is_uppercase() && previous_lower && !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            previous_lower = c.is_lowercase() || c.is_ascii_digit();
            for lower in c.to_lowercase() {
                match lower {
                    'ä' => current.push_str("ae"),
                    'ö' => current.push_str("oe"),
                    'ü' => current.push_str("ue"),
                    'ß' => current.push_str("ss"),
                    other => current.push(other),
                }
            }
        } else {
            previous_lower = false;
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Teile, die als Teilwort reichen, etwa „kreditkarte“ in „kreditkartennummer“.
const CARD_PARTS: &[&str] = &[
    "cardnumber",
    "kartennummer",
    "kreditkart",
    "creditcard",
    "debitcard",
    "ccnumber",
    "ccnum",
    "cardholder",
    "karteninhaber",
    "nameaufderkarte",
    "nameoncard",
    "securitycode",
    "sicherheitscode",
    "kartenpruef",
    "pruefziffer",
    "pruefnummer",
    "cardverification",
    "cardcode",
    "cardexp",
    "expirydate",
    "expirationdate",
];
/// Kurze Wörter zählen nur als ganzes Wort: „pin“ steckt sonst in „shipping“.
const CARD_WORDS: &[&str] = &["cvc", "cvv", "cvv2", "cvc2", "csc", "cvn"];
const BANK_PARTS: &[&str] = &[
    "iban",
    "kontonummer",
    "accountnumber",
    "bankleitzahl",
    "routingnumber",
    "sortcode",
    "bankaccount",
    "bankverbindung",
    "kontoinhaber",
    "swiftcode",
];
const BANK_WORDS: &[&str] = &["bic", "blz", "swift"];
const SECRET_PARTS: &[&str] = &[
    "password",
    "passwort",
    "kennwort",
    "passcode",
    "einmalcode",
    "einmalpasswort",
    "onetimecode",
    "smscode",
    "tancode",
    "geheimzahl",
];
const SECRET_WORDS: &[&str] = &["pin", "tan", "otp", "pwd", "mtan"];
const ID_PARTS: &[&str] = &[
    "reisepass",
    "passport",
    "passnummer",
    "ausweis",
    "dokumentnummer",
    "dokumentennummer",
    "documentnumber",
    "idcard",
    "identitycard",
    "nationalid",
    "sozialversicherung",
    "socialsecurity",
];
const ID_WORDS: &[&str] = &["ssn", "svnr"];
const LOYALTY_PARTS: &[&str] = &[
    "bonus",
    "vielflieger",
    "frequentflyer",
    "miles",
    "meilen",
    "kundenkart",
    "servicekart",
    "loyalty",
    "member",
    "mitglied",
    "rabatt",
    "gutschein",
    "voucher",
    "giftcard",
    "geschenk",
];
/// „Ablaufdatum“ und „gültig bis“ gehören zur Karte, außer der Text spricht von einem Dokument.
const EXPIRY_PARTS: &[&str] = &[
    "ablaufdatum",
    "gueltigbis",
    "expiry",
    "expiration",
    "verfall",
];

fn matches(parts: &[&str], short: &[&str], tokens: &[String], joined: &str) -> bool {
    parts.iter().any(|part| joined.contains(part))
        || tokens.iter().any(|token| short.contains(&token.as_str()))
}

/// Ordnet einen Text (Name, Label, Platzhalter) einer geschützten Art zu.
fn classify_text(text: &str) -> Option<Sensitive> {
    let tokens = words(text);
    let joined = tokens.concat();
    if joined.is_empty() {
        return None;
    }
    if matches(ID_PARTS, ID_WORDS, &tokens, &joined) {
        return Some(Sensitive::IdDocument);
    }
    if matches(SECRET_PARTS, SECRET_WORDS, &tokens, &joined) {
        return Some(Sensitive::Secret);
    }
    if matches(BANK_PARTS, BANK_WORDS, &tokens, &joined) {
        return Some(Sensitive::Bank);
    }
    // Vielflieger-, Bonus- und Kundenkarten sind keine Zahlungskarten.
    let loyalty = LOYALTY_PARTS.iter().any(|part| joined.contains(part))
        && !["kredit", "credit", "debit"]
            .iter()
            .any(|part| joined.contains(part));
    if loyalty {
        return None;
    }
    if matches(CARD_PARTS, CARD_WORDS, &tokens, &joined)
        || EXPIRY_PARTS.iter().any(|part| joined.contains(part))
    {
        return Some(Sensitive::Card);
    }
    None
}

/// Platzhalter wie „MM/JJ“ oder „1234 5678 9012 3456“ verraten ein Kartenfeld.
/// Telefonnummern wie „+43 660 1234567“ nicht: Sie haben ein Plus oder weniger Ziffern.
fn card_placeholder(placeholder: &str) -> bool {
    let plain = placeholder.to_lowercase().replace(' ', "");
    let compact: String = plain.chars().filter(|c| *c != '-').collect();
    [
        "mm/jj",
        "mm/yy",
        "mm/jjjj",
        "mm/yyyy",
        "••••",
        "xxxxxxxxxxxx",
    ]
    .iter()
    .any(|pattern| plain.contains(pattern))
        || (compact.chars().all(|c| c.is_ascii_digit()) && (15..=19).contains(&compact.len()))
}

/// Kann James in dieses Element schreiben? Selbst gebaute Felder (`div` mit `role=combobox`) nur,
/// wenn die Seite sie bearbeitbar macht; sonst bleiben sie zum Anklicken.
pub fn is_fillable(element: &Element) -> bool {
    match element.tag.as_str() {
        "textarea" | "select" => true,
        "input" => !matches!(
            element.kind.as_str(),
            "button"
                | "submit"
                | "reset"
                | "image"
                | "checkbox"
                | "radio"
                | "file"
                | "hidden"
                | "range"
                | "color"
        ),
        _ => element.editable,
    }
}

/// Fragt dieses Element nach einer Eingabe, auch wenn James nicht hineinschreiben kann?
/// Die Schutzregeln gelten für alle diese Felder.
pub fn is_field(element: &Element) -> bool {
    is_fillable(element)
        || (!matches!(element.tag.as_str(), "input" | "textarea" | "select")
            && matches!(element.role.as_str(), "textbox" | "searchbox" | "combobox"))
}

/// Ist dieses Feld eines, das nur der Nutzer ausfüllt? Prüft Typ, `autocomplete`, Name, ID,
/// Label und Platzhalter. Knöpfe und Links sind nie geschützte Felder.
pub fn sensitive_field(element: &Element) -> Option<Sensitive> {
    if !is_field(element) {
        return None;
    }
    if element.kind == "password" {
        return Some(Sensitive::Secret);
    }
    for token in element.autocomplete.split_whitespace() {
        if token.starts_with("cc-") {
            return Some(Sensitive::Card);
        }
        if matches!(token, "current-password" | "new-password" | "one-time-code") {
            return Some(Sensitive::Secret);
        }
    }
    let described = [
        &element.name,
        &element.html_id,
        &element.label,
        &element.placeholder,
    ];
    let mut found = None;
    for text in described {
        match classify_text(text) {
            // Ein Dokument geht vor der Karte: „Ablaufdatum des Reisepasses“.
            Some(Sensitive::IdDocument) => return Some(Sensitive::IdDocument),
            Some(kind) if found.is_none() => found = Some(kind),
            _ => {}
        }
    }
    if found.is_some() {
        return found;
    }
    card_placeholder(&element.placeholder).then_some(Sensitive::Card)
}

/// Luhn-Prüfung für Kartennummern.
fn luhn(digits: &[u32]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, &digit)| {
            if index % 2 == 1 {
                let doubled = digit * 2;
                if doubled > 9 {
                    doubled - 9
                } else {
                    doubled
                }
            } else {
                digit
            }
        })
        .sum();
    sum % 10 == 0
}

/// IBAN-Prüfung nach ISO 13616 (mod 97).
fn valid_iban(compact: &str) -> bool {
    let bytes = compact.as_bytes();
    if !(15..=34).contains(&bytes.len())
        || !bytes[..2].iter().all(u8::is_ascii_uppercase)
        || !bytes[2..4].iter().all(u8::is_ascii_digit)
        || !bytes.iter().all(u8::is_ascii_alphanumeric)
    {
        return false;
    }
    let mut remainder: u32 = 0;
    for &byte in bytes[4..].iter().chain(&bytes[..4]) {
        let value = if byte.is_ascii_digit() {
            u32::from(byte - b'0')
        } else {
            u32::from(byte - b'A') + 10
        };
        remainder = if value >= 10 {
            (remainder * 100 + value) % 97
        } else {
            (remainder * 10 + value) % 97
        };
    }
    remainder == 1
}

/// Sieht ein Text wie eine Kartennummer oder IBAN aus? Dann tippt James ihn in kein Feld,
/// auch nicht in eines, das harmlos heißt.
pub fn looks_like_payment_data(text: &str) -> Option<Sensitive> {
    let compact: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '.')
        .collect();
    let digits: Vec<u32> = compact.chars().filter_map(|c| c.to_digit(10)).collect();
    if digits.len() == compact.chars().count() && (12..=19).contains(&digits.len()) && luhn(&digits)
    {
        return Some(Sensitive::Card);
    }
    if valid_iban(&compact.to_ascii_uppercase()) {
        return Some(Sensitive::Bank);
    }
    None
}

/// Ist dieses Element ein Knopf oder Link, der etwas bedient (und kein Eingabefeld)?
fn is_pressable(element: &Element) -> bool {
    match element.tag.as_str() {
        "a" | "button" | "summary" => true,
        "input" => matches!(element.kind.as_str(), "submit" | "button" | "image"),
        _ => {
            matches!(element.role.as_str(), "button" | "link" | "menuitem" | "")
                && !is_field(element)
        }
    }
}

/// Wörter, mit denen ein Knopf zahlungspflichtig abschließt.
const FINAL_WORDS: &[&str] = &[
    "kaufen",
    "kaufe",
    "bezahlen",
    "bezahle",
    "zahlen",
    "pay",
    "purchase",
    "buy",
    "bestellen",
    "bestelle",
    "abonnieren",
    "subscribe",
];
const FINISH_WORDS: &[&str] = &[
    "abschliessen",
    "abschluss",
    "bestaetigen",
    "complete",
    "confirm",
    "place",
    "submit",
    "finalize",
    "finish",
];
const DEAL_STARTS: &[&str] = &["kauf", "buchung", "bestellung", "zahlung", "reservierung"];
const DEAL_WORDS: &[&str] = &[
    "order",
    "booking",
    "purchase",
    "payment",
    "checkout",
    "reservation",
];

/// Schließt dieser Knopftext einen Kauf ab? „Zahlungspflichtig buchen“, „Jetzt kaufen“,
/// „Buchung abschließen“, „Place order“: ja. „Weiter zur Zahlung“, „Zur Kasse“, „Auswählen“: nein.
pub fn is_final_purchase(label: &str) -> bool {
    // Sichtbarer Text, kein Feldname: „PayPal“ ist ein Wort, nicht „pay“ und „pal“.
    let tokens = words(&label.to_lowercase());
    let joined = tokens.concat();
    if ["zahlungspflichtig", "kostenpflichtig", "verbindlich"]
        .iter()
        .any(|part| joined.contains(part))
    {
        return true;
    }
    if tokens.iter().any(|t| FINAL_WORDS.contains(&t.as_str())) {
        return true;
    }
    let finishing = tokens.iter().any(|t| FINISH_WORDS.contains(&t.as_str()));
    let deal = tokens.iter().any(|t| {
        DEAL_WORDS.contains(&t.as_str()) || DEAL_STARTS.iter().any(|start| t.starts_with(start))
    });
    finishing && deal
}

/// Ist dieses Element ein Kaufknopf, den nur der Nutzer drückt?
pub fn is_purchase_button(element: &Element) -> bool {
    is_pressable(element) && is_final_purchase(&element.label)
}

/// Zahlungsanbieter. Steht einer in der Adresse oder in einem eingebetteten Rahmen,
/// fragt die Seite nach der Zahlung.
const PAYMENT_HOSTS: &[&str] = &[
    "stripe.com",
    "stripe.network",
    "adyen.com",
    "adyenpayments.com",
    "braintreegateway.com",
    "braintree-api.com",
    "paypal.com",
    "checkout.com",
    "worldpay.com",
    "computop.com",
    "computop-paygate.com",
    "datatrans.com",
    "datatrans.biz",
    "klarna.com",
    "mollie.com",
    "payone.com",
    "pay1.de",
    "wirecard.com",
    "saferpay.com",
    "ogone.com",
    "ingenico.com",
    "unzer.com",
    "heidelpay.com",
    "sofort.com",
    "giropay.de",
    "cybersource.com",
    "novalnet.de",
    "payu.com",
    "squareup.com",
    "authorize.net",
    "pay.google.com",
    "amazonpay.com",
    "payments-amazon.com",
    "2checkout.com",
    "paysafe.com",
    "skrill.com",
    "trustly.com",
    "worldline.com",
    "sips-atos.com",
    "concardis.com",
    "nexigroup.com",
    "eps-ueberweisung.at",
];

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(|host| host.to_ascii_lowercase()))
}

/// Gehört diese Adresse zu einem Zahlungsanbieter?
pub fn payment_host(url: &str) -> Option<String> {
    let host = host_of(url)?;
    PAYMENT_HOSTS
        .iter()
        .any(|known| host == *known || host.ends_with(&format!(".{known}")))
        .then_some(host)
}

/// Abschnitte im Pfad, die einen Zahlungsschritt zeigen, etwa `/checkout/payment`.
const PAYMENT_PATH: &[&str] = &[
    "payment",
    "payments",
    "zahlung",
    "zahlungsart",
    "bezahlen",
    "bezahlung",
    "pay",
];

/// Sätze, mit denen eine Seite nach der Zahlung fragt (in [`words`]-Schreibweise).
const PAYMENT_PHRASES: &[&str] = &[
    "zahlungsart waehlen",
    "zahlungsart auswaehlen",
    "zahlungsmethode waehlen",
    "zahlungsmethode auswaehlen",
    "zahlungsmittel waehlen",
    "waehlen sie ihre zahlungsart",
    "waehlen sie eine zahlungsart",
    "waehle deine zahlungsart",
    "waehle eine zahlungsart",
    "wie moechten sie bezahlen",
    "wie moechtest du bezahlen",
    "zahlungsdaten",
    "kreditkartendaten",
    "kartendaten",
    "kartennummer",
    "karteninhaber",
    "zahlungspflichtig",
    "kostenpflichtig bestellen",
    "kostenpflichtig buchen",
    "select a payment method",
    "choose a payment method",
    "select payment method",
    "choose payment method",
    "payment details",
    "card details",
    "card number",
    "how would you like to pay",
    "enter your card",
];

/// Fragt die Seite nach der Zahlung? Liefert den Grund, sonst `None`.
pub fn payment_reason(snapshot: &Snapshot) -> Option<String> {
    if let Some(host) = payment_host(&snapshot.url) {
        return Some(format!("Die Seite gehört zum Zahlungsanbieter {host}."));
    }
    for element in &snapshot.elements {
        if let Some(kind) = sensitive_field(element).filter(|kind| kind.is_payment()) {
            return Some(format!(
                "Die Seite fragt nach Zahlungsdaten ({}).",
                kind.describe()
            ));
        }
    }
    for frame in &snapshot.frames {
        if let Some(host) = payment_host(frame) {
            return Some(format!(
                "Auf der Seite steckt ein Zahlungsformular von {host}."
            ));
        }
    }
    if let Ok(url) = url::Url::parse(&snapshot.url) {
        let in_path = url.path_segments().is_some_and(|mut segments| {
            segments.any(|segment| {
                let segment = segment.to_ascii_lowercase();
                PAYMENT_PATH.contains(&segment.as_str())
            })
        });
        if in_path {
            return Some("Die Adresse zeigt den Zahlungsschritt.".into());
        }
    }
    // Ganze Wörter vergleichen: „kartennummer“ zählt, „bonuskartennummer“ nicht.
    let text = format!(
        " {} ",
        words(&format!("{} {}", snapshot.page_text, snapshot.text).to_lowercase()).join(" ")
    );
    if let Some(phrase) = PAYMENT_PHRASES
        .iter()
        .find(|phrase| text.contains(&format!(" {phrase} ")))
    {
        return Some(format!("Die Seite fragt nach der Zahlung („{phrase}“)."));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(label: &str) -> Element {
        Element {
            id: 1,
            tag: "input".into(),
            kind: "text".into(),
            label: label.into(),
            ..Element::default()
        }
    }

    fn button(label: &str) -> Element {
        Element {
            id: 2,
            tag: "button".into(),
            label: label.into(),
            ..Element::default()
        }
    }

    #[test]
    fn words_split_names_labels_and_umlauts() {
        assert_eq!(words("cardNumber"), ["card", "number"]);
        assert_eq!(words("card_number"), ["card", "number"]);
        assert_eq!(words("Karten-Nummer"), ["karten", "nummer"]);
        assert_eq!(words("Prüfziffer (CVC)"), ["pruefziffer", "cvc"]);
        assert_eq!(words("Zahlung abschließen"), ["zahlung", "abschliessen"]);
    }

    #[test]
    fn card_bank_and_secret_fields_are_detected() {
        for label in [
            "Kartennummer",
            "Kreditkartennummer",
            "Name auf der Karte",
            "Prüfziffer",
            "CVC",
            "Sicherheitscode",
            "Ablaufdatum",
            "Gültig bis",
        ] {
            assert_eq!(
                sensitive_field(&field(label)),
                Some(Sensitive::Card),
                "{label}"
            );
        }
        for label in ["IBAN", "BIC", "Kontonummer", "Bankleitzahl"] {
            assert_eq!(
                sensitive_field(&field(label)),
                Some(Sensitive::Bank),
                "{label}"
            );
        }
        for label in ["Passwort", "Kennwort", "PIN", "TAN", "Einmalcode"] {
            assert_eq!(
                sensitive_field(&field(label)),
                Some(Sensitive::Secret),
                "{label}"
            );
        }
        for label in [
            "Reisepassnummer",
            "Ausweisnummer",
            "Ablaufdatum des Reisepasses",
        ] {
            assert_eq!(
                sensitive_field(&field(label)),
                Some(Sensitive::IdDocument),
                "{label}"
            );
        }
    }

    #[test]
    fn technical_hints_mark_fields_even_without_label() {
        let mut by_type = field("");
        by_type.kind = "password".into();
        assert_eq!(sensitive_field(&by_type), Some(Sensitive::Secret));
        let mut by_autocomplete = field("");
        by_autocomplete.autocomplete = "billing cc-number".into();
        assert_eq!(sensitive_field(&by_autocomplete), Some(Sensitive::Card));
        let mut by_name = field("");
        by_name.name = "cardNumber".into();
        assert_eq!(sensitive_field(&by_name), Some(Sensitive::Card));
        let mut by_id = field("");
        by_id.html_id = "cc_cvv".into();
        assert_eq!(sensitive_field(&by_id), Some(Sensitive::Card));
        let mut by_placeholder = field("");
        by_placeholder.placeholder = "MM / JJ".into();
        assert_eq!(sensitive_field(&by_placeholder), Some(Sensitive::Card));
        by_placeholder.placeholder = "1234 5678 9012 3456".into();
        assert_eq!(sensitive_field(&by_placeholder), Some(Sensitive::Card));
    }

    #[test]
    fn custom_fields_are_only_clicked_but_stay_protected() {
        let mut custom = field("Abflughafen");
        custom.tag = "div".into();
        custom.kind = String::new();
        for role in ["combobox", "textbox", "searchbox"] {
            custom.role = role.into();
            assert!(!is_fillable(&custom) && is_field(&custom), "{role}");
        }
        assert_eq!(sensitive_field(&custom), None);
        custom.editable = true;
        assert!(is_fillable(&custom));
        // Auch ein selbst gebautes Kartenfeld zeigt, dass die Seite nach der Zahlung fragt.
        custom.editable = false;
        custom.label = "Kartennummer".into();
        assert_eq!(sensitive_field(&custom), Some(Sensitive::Card));
    }

    #[test]
    fn ordinary_booking_fields_stay_open() {
        for label in [
            "Vorname",
            "Nachname",
            "E-Mail-Adresse",
            "Telefonnummer",
            "Geburtsdatum",
            "Straße und Hausnummer",
            "Postleitzahl",
            "Shipping address",
            "Passagier 1",
            "Anzahl Passagiere",
            "Abflughafen",
            "Distance",
            "Option",
            "Bonuskartennummer",
            "Miles & More Servicekartennummer",
            "Vielfliegernummer",
            "Gutscheincode",
        ] {
            assert_eq!(sensitive_field(&field(label)), None, "{label}");
        }
        // Knöpfe und Links sind keine Eingabefelder, auch wenn sie „Passwort“ heißen.
        assert_eq!(sensitive_field(&button("Passwort vergessen?")), None);
    }

    #[test]
    fn final_purchase_buttons_are_recognized() {
        for label in [
            "Zahlungspflichtig buchen",
            "Zahlungspflichtig bestellen",
            "Kostenpflichtig buchen",
            "Jetzt kaufen",
            "Kaufen",
            "Jetzt bezahlen",
            "Mit PayPal bezahlen",
            "Buchung abschließen",
            "Kauf abschließen",
            "Bestellung bestätigen",
            "Verbindlich reservieren",
            "Place order",
            "Buy now",
            "Pay now",
            "Complete purchase",
            "Jetzt abonnieren",
        ] {
            assert!(is_final_purchase(label), "{label}");
            assert!(is_purchase_button(&button(label)), "{label}");
        }
        for label in [
            "Weiter zur Zahlung",
            "Zur Kasse",
            "Weiter",
            "Auswählen",
            "Flug auswählen",
            "Jetzt buchen",
            "Suchen",
            "In den Warenkorb",
            "Einkaufen fortsetzen",
            "Kaufoptionen anzeigen",
            "PayPal",
            "Order summary",
            "Bestätigen und weiter",
        ] {
            assert!(!is_final_purchase(label), "{label}");
        }
        // Ein Kästchen ist kein Kaufknopf, auch wenn es so heißt.
        let mut checkbox = field("Newsletter abonnieren");
        checkbox.kind = "checkbox".into();
        assert!(!is_purchase_button(&checkbox));
        let mut submit = field("Jetzt kaufen");
        submit.kind = "submit".into();
        assert!(is_purchase_button(&submit));
    }

    #[test]
    fn card_numbers_and_ibans_are_never_typed() {
        assert_eq!(
            looks_like_payment_data("4111 1111 1111 1111"),
            Some(Sensitive::Card)
        );
        assert_eq!(
            looks_like_payment_data("5555-5555-5555-4444"),
            Some(Sensitive::Card)
        );
        assert_eq!(
            looks_like_payment_data("AT61 1904 3002 3457 3201"),
            Some(Sensitive::Bank)
        );
        assert_eq!(
            looks_like_payment_data("de89370400440532013000"),
            Some(Sensitive::Bank)
        );
        for harmless in [
            "Max Mustermann",
            "1010",
            "+43 660 1234567",
            "4111 1111 1111 1112",
            "2026-12-24",
            "max@example.com",
        ] {
            assert_eq!(looks_like_payment_data(harmless), None, "{harmless}");
        }
    }

    fn page(url: &str) -> Snapshot {
        Snapshot {
            url: url.into(),
            title: "Seite".into(),
            ..Snapshot::default()
        }
    }

    #[test]
    fn payment_pages_are_detected_from_fields_frames_address_and_text() {
        let mut fields = page("https://www.airline.example/booking/passengers");
        assert_eq!(payment_reason(&fields), None);
        fields.elements.push(field("Vorname"));
        assert_eq!(payment_reason(&fields), None);
        fields.elements.push(field("Kartennummer"));
        assert!(payment_reason(&fields).unwrap().contains("Zahlungsdaten"));

        let mut frames = page("https://www.airline.example/booking/review");
        frames
            .frames
            .push("https://js.stripe.com/v3/elements-inner-card.html".into());
        assert!(payment_reason(&frames).unwrap().contains("js.stripe.com"));

        assert!(payment_reason(&page("https://www.paypal.com/checkoutnow?token=1")).is_some());
        assert!(payment_reason(&page("https://shop.example/checkout/payment")).is_some());
        assert!(payment_reason(&page("https://shop.example/de/zahlung/")).is_some());
        // Nur ähnlich: kein Zahlungsanbieter, kein Zahlungsschritt.
        assert_eq!(payment_reason(&page("https://notpaypal.com/flights")), None);
        assert_eq!(
            payment_reason(&page("https://shop.example/paypal-info")),
            None
        );

        let mut text = page("https://www.airline.example/booking/summary");
        text.page_text = "Ihre Reise. Bitte prüfen Sie Ihre Angaben.".into();
        assert_eq!(payment_reason(&text), None);
        text.page_text = "Zahlungsart wählen: Kreditkarte, PayPal".into();
        assert!(payment_reason(&text).is_some());
        text.page_text = "Ihre Reise. Bitte wählen Sie Ihre Zahlungsart aus.".into();
        assert!(payment_reason(&text).is_some());
        text.page_text = "Bonuskartennummer (optional)".into();
        assert_eq!(payment_reason(&text), None);
        text.page_text = "Mit Klick auf „Zahlungspflichtig buchen“ akzeptieren Sie die AGB.".into();
        assert!(payment_reason(&text).is_some());
        // Eine Fußzeile mit Zahlungslogos allein ist noch keine Zahlungsseite.
        text.page_text = "Flüge Wien – London ab 49 €. Zahlungsmethoden: Visa, Mastercard".into();
        assert_eq!(payment_reason(&text), None);
    }
}
