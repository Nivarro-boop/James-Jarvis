//! Reisen: James öffnet die Suche direkt auf der Website, mit Strecke, Datum und Personen schon ausgefüllt.
//! Ohne genannte Website sucht er Flüge auf Google Flights. Buchen und bezahlen erledigt der Nutzer
//! auf der Seite selbst: James gibt nie Zahlungsdaten ein.

use super::{Outcome, Risk, Tool, ToolCtx};
use async_trait::async_trait;
use chrono::NaiveDate;
use serde_json::{json, Value};

/// Flughafen- oder Stadtcodes häufiger Ziele, damit auch Seiten wie Skyscanner und Kayak
/// mit Städtenamen direkt die Ergebnisse zeigen. Kleingeschrieben, ohne Akzente verglichen.
const CITY_CODES: &[(&str, &str)] = &[
    ("wien", "VIE"),
    ("vienna", "VIE"),
    ("schwechat", "VIE"),
    ("graz", "GRZ"),
    ("linz", "LNZ"),
    ("salzburg", "SZG"),
    ("innsbruck", "INN"),
    ("klagenfurt", "KLU"),
    ("munchen", "MUC"),
    ("muenchen", "MUC"),
    ("munich", "MUC"),
    ("berlin", "BER"),
    ("frankfurt", "FRA"),
    ("hamburg", "HAM"),
    ("dusseldorf", "DUS"),
    ("duesseldorf", "DUS"),
    ("koln", "CGN"),
    ("koeln", "CGN"),
    ("stuttgart", "STR"),
    ("nurnberg", "NUE"),
    ("nuernberg", "NUE"),
    ("zurich", "ZRH"),
    ("zuerich", "ZRH"),
    ("genf", "GVA"),
    ("basel", "BSL"),
    ("london", "LON"),
    ("paris", "PAR"),
    ("rom", "ROM"),
    ("mailand", "MIL"),
    ("venedig", "VCE"),
    ("neapel", "NAP"),
    ("barcelona", "BCN"),
    ("madrid", "MAD"),
    ("mallorca", "PMI"),
    ("palma", "PMI"),
    ("ibiza", "IBZ"),
    ("malaga", "AGP"),
    ("valencia", "VLC"),
    ("teneriffa", "TCI"),
    ("gran canaria", "LPA"),
    ("lissabon", "LIS"),
    ("porto", "OPO"),
    ("faro", "FAO"),
    ("amsterdam", "AMS"),
    ("brussel", "BRU"),
    ("bruessel", "BRU"),
    ("prag", "PRG"),
    ("budapest", "BUD"),
    ("warschau", "WAW"),
    ("krakau", "KRK"),
    ("kopenhagen", "CPH"),
    ("stockholm", "STO"),
    ("oslo", "OSL"),
    ("helsinki", "HEL"),
    ("dublin", "DUB"),
    ("edinburgh", "EDI"),
    ("athen", "ATH"),
    ("kreta", "HER"),
    ("heraklion", "HER"),
    ("rhodos", "RHO"),
    ("korfu", "CFU"),
    ("istanbul", "IST"),
    ("antalya", "AYT"),
    ("split", "SPU"),
    ("dubrovnik", "DBV"),
    ("zagreb", "ZAG"),
    ("belgrad", "BEG"),
    ("larnaka", "LCA"),
    ("larnaca", "LCA"),
    ("nizza", "NCE"),
    ("hurghada", "HRG"),
    ("kairo", "CAI"),
    ("marrakesch", "RAK"),
    ("dubai", "DXB"),
    ("new york", "NYC"),
    ("los angeles", "LAX"),
    ("miami", "MIA"),
    ("san francisco", "SFO"),
    ("chicago", "CHI"),
    ("toronto", "YTO"),
    ("bangkok", "BKK"),
    ("bali", "DPS"),
    ("singapur", "SIN"),
    ("hongkong", "HKG"),
    ("tokio", "TYO"),
    ("tokyo", "TYO"),
    ("sydney", "SYD"),
    ("malediven", "MLE"),
    ("kapstadt", "CPT"),
];

/// Ortsname zum Vergleichen: klein, Umlaute wie in den Codes oben, ohne „Flughafen“.
fn plain_place(place: &str) -> String {
    place
        .trim()
        .to_lowercase()
        .replace(['ä', 'á', 'à'], "a")
        .replace(['ö', 'ó'], "o")
        .replace(['ü', 'ú'], "u")
        .replace('é', "e")
        .replace("flughafen ", "")
        .replace(" flughafen", "")
        .replace(" airport", "")
}

/// Code eines Orts: ein genannter Drei-Buchstaben-Code oder eine bekannte Stadt.
pub fn place_code(place: &str) -> Option<String> {
    let trimmed = place.trim();
    if trimmed.len() == 3 && trimmed.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(trimmed.to_ascii_uppercase());
    }
    let plain = plain_place(trimmed);
    CITY_CODES
        .iter()
        .find(|(name, _)| *name == plain)
        .map(|(_, code)| (*code).to_string())
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct FlightQuery {
    pub from: Option<String>,
    pub to: String,
    pub depart: Option<NaiveDate>,
    pub back: Option<NaiveDate>,
    pub adults: u32,
    pub cabin: Option<String>,
}

/// Website, auf der die Suche läuft. Bekannte Seiten bekommen eine fertig ausgefüllte Suche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlightSite {
    GoogleFlights,
    Skyscanner,
    Kayak,
    Momondo,
    Checkfelix,
}

impl FlightSite {
    /// Erkennt die Website aus dem Wunsch des Nutzers; ohne Angabe Google Flights.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim().to_lowercase();
        if name.is_empty() || name.contains("google") {
            return Some(Self::GoogleFlights);
        }
        [
            ("skyscanner", Self::Skyscanner),
            ("kayak", Self::Kayak),
            ("momondo", Self::Momondo),
            ("checkfelix", Self::Checkfelix),
        ]
        .into_iter()
        .find(|(key, _)| name.contains(key))
        .map(|(_, site)| site)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::GoogleFlights => "Google Flights",
            Self::Skyscanner => "Skyscanner",
            Self::Kayak => "Kayak",
            Self::Momondo => "momondo",
            Self::Checkfelix => "checkfelix",
        }
    }
}

fn cabin_english(cabin: &str) -> Option<&'static str> {
    match cabin {
        "premium" => Some("premium economy"),
        "business" => Some("business class"),
        "first" => Some("first class"),
        _ => None,
    }
}

/// Google Flights versteht eine Suche in Worten und zeigt sofort die Ergebnisse.
fn google_flights(q: &FlightQuery) -> String {
    let mut words = String::from("Flights");
    if let Some(from) = &q.from {
        words += &format!(" from {from}");
    }
    words += &format!(" to {}", q.to);
    if let Some(depart) = q.depart {
        words += &format!(" on {depart}");
        match q.back {
            Some(back) => words += &format!(" through {back}"),
            None => words += " one way",
        }
    }
    if q.adults > 1 {
        words += &format!(" for {} adults", q.adults);
    }
    if let Some(cabin) = q.cabin.as_deref().and_then(cabin_english) {
        words += &format!(" {cabin}");
    }
    format!(
        "https://www.google.com/travel/flights?q={}&hl=de&curr=EUR",
        urlencoding::encode(&words)
    )
}

/// Fertig ausgefüllte Suche. `None`, wenn die Website Codes braucht, die James nicht kennt,
/// oder ein Datum fehlt; dann übernimmt Google Flights.
pub fn flight_url(site: FlightSite, q: &FlightQuery) -> Option<String> {
    if site == FlightSite::GoogleFlights {
        return Some(google_flights(q));
    }
    let from = place_code(q.from.as_deref()?)?;
    let to = place_code(&q.to)?;
    match site {
        FlightSite::Skyscanner => {
            let mut url = format!(
                "https://www.skyscanner.at/transport/flights/{}/{}/",
                from.to_lowercase(),
                to.to_lowercase()
            );
            if let Some(depart) = q.depart {
                url += &format!("{}/", depart.format("%y%m%d"));
                if let Some(back) = q.back {
                    url += &format!("{}/", back.format("%y%m%d"));
                }
            }
            let cabin = match q.cabin.as_deref() {
                Some("premium") => "premiumeconomy",
                Some("business") => "business",
                Some("first") => "first",
                _ => "economy",
            };
            url += &format!(
                "?adultsv2={}&cabinclass={cabin}&rtn={}",
                q.adults,
                u8::from(q.back.is_some())
            );
            Some(url)
        }
        FlightSite::Kayak | FlightSite::Momondo | FlightSite::Checkfelix => {
            let depart = q.depart?;
            let host = match site {
                FlightSite::Kayak => "https://www.kayak.de/flights",
                FlightSite::Momondo => "https://www.momondo.de/flight-search",
                _ => "https://www.checkfelix.com/flights",
            };
            let mut url = format!("{host}/{from}-{to}/{depart}");
            if let Some(back) = q.back {
                url += &format!("/{back}");
            }
            url += &format!("/{}adults", q.adults);
            match q.cabin.as_deref() {
                Some("premium") => url += "/premium",
                Some("business") => url += "/business",
                Some("first") => url += "/first",
                _ => {}
            }
            Some(url)
        }
        FlightSite::GoogleFlights => None,
    }
}

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 200)
}

fn date(args: &Value, key: &str) -> anyhow::Result<Option<NaiveDate>> {
    match text(args, key) {
        None => Ok(None),
        Some(value) => NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| {
                anyhow::anyhow!(
                    "{key}: Datum bitte als JJJJ-MM-TT angeben (z. B. 2026-12-20). Rechne relative Angaben mit date_calc um."
                )
            }),
    }
}

/// Liest die Angaben des Modells. Fehlerhafte Angaben werden zu Hinweisen, die das Modell korrigieren kann.
pub fn flight_query(args: &Value) -> anyhow::Result<FlightQuery> {
    let to = text(args, "to").ok_or_else(|| anyhow::anyhow!("Ziel (to) fehlt."))?;
    let depart = date(args, "depart")?;
    let back = date(args, "return")?;
    if let (Some(depart), Some(back)) = (depart, back) {
        if back < depart {
            anyhow::bail!("Der Rückflug liegt vor dem Hinflug.");
        }
    }
    let adults = args
        .get("adults")
        .and_then(Value::as_i64)
        .unwrap_or(1)
        .clamp(1, 9) as u32;
    Ok(FlightQuery {
        from: text(args, "from").map(str::to_string),
        to: to.to_string(),
        depart,
        back: if depart.is_some() { back } else { None },
        adults,
        cabin: text(args, "cabin").map(str::to_string),
    })
}

pub struct SearchFlights;
#[async_trait]
impl Tool for SearchFlights {
    fn name(&self) -> &'static str {
        "search_flights"
    }
    fn description(&self) -> &'static str {
        "Flüge und Flugtickets: öffnet die Flugsuche direkt auf der Website im Browser, mit Strecke, Datum und \
         Personen schon ausgefüllt. Ohne genannte Website Google Flights. Der Nutzer wählt dort den Flug und bucht selbst."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{
            "to":{"type":"string","description":"Ziel: Stadt oder Flughafencode"},
            "from":{"type":"string","description":"Abflug: Stadt oder Flughafencode, falls genannt"},
            "depart":{"type":"string","description":"Hinflug JJJJ-MM-TT"},
            "return":{"type":"string","description":"Rückflug JJJJ-MM-TT; fehlt bei nur Hinflug"},
            "adults":{"type":"integer"},
            "cabin":{"type":"string","enum":["economy","premium","business","first"]},
            "site":{"type":"string","description":"Nur wenn der Nutzer eine Website nennt, z. B. Skyscanner oder Kayak"}
        },"required":["to"]})
    }
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn label(&self, args: &Value) -> String {
        let to = args["to"].as_str().unwrap_or("");
        match args["from"].as_str().filter(|s| !s.trim().is_empty()) {
            Some(from) => format!("Flüge suchen: {from} → {to}"),
            None => format!("Flüge suchen nach {to}"),
        }
    }
    async fn run(&self, args: Value, _: &ToolCtx) -> anyhow::Result<Outcome> {
        let query = flight_query(&args)?;
        let wanted = text(&args, "site").unwrap_or("");
        let site = FlightSite::from_name(wanted);
        let Some(site) = site else {
            // Eine andere Website, etwa eine Fluglinie: direkt dorthin, auf die Seite für diese Strecke.
            let route = match &query.from {
                Some(from) => format!("{wanted} Flüge {from} {}", query.to),
                None => format!("{wanted} Flüge {}", query.to),
            };
            open::that(super::extended::first_result_url(&route))?;
            return Ok(Outcome::text(format!(
                "Die Website „{wanted}“ ist im Browser geöffnet (Seite für Flüge nach {}). Dort kann James die Suche \
                 nicht selbst ausfüllen: Sag dem Nutzer, er soll Datum und Personen eintragen, den Flug wählen und \
                 direkt auf der Seite buchen. Zahlungsdaten gibst du nie ein.",
                query.to
            )));
        };
        let (site, url, note) = match flight_url(site, &query) {
            Some(url) => (site, url, String::new()),
            None => (
                FlightSite::GoogleFlights,
                google_flights(&query),
                format!(
                    " {} braucht bekannte Städte oder Flughafencodes und ein Datum; darum habe ich Google Flights genommen.",
                    site.label()
                ),
            ),
        };
        open::that(&url)?;
        let when = match (query.depart, query.back) {
            (Some(d), Some(b)) => {
                format!(" vom {} bis {}", d.format("%d.%m.%Y"), b.format("%d.%m.%Y"))
            }
            (Some(d), None) => format!(" am {} (nur Hinflug)", d.format("%d.%m.%Y")),
            _ => " (ohne Datum: Der Nutzer wählt es auf der Seite)".into(),
        };
        Ok(Outcome::text(format!(
            "{} ist im Browser geöffnet: Flüge nach {}{when}, {} Erwachsene.{note} \
             Sag dem Nutzer: Flug anklicken, Buchungsoption wählen, dann bucht und bezahlt er direkt auf der Seite. \
             Zahlungsdaten gibst du nie ein.",
            site.label(),
            query.to,
            query.adults,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(args: Value) -> FlightQuery {
        flight_query(&args).unwrap()
    }

    #[test]
    fn google_flights_is_the_default_and_fills_the_search() {
        assert_eq!(FlightSite::from_name(""), Some(FlightSite::GoogleFlights));
        assert_eq!(
            FlightSite::from_name("Google Flüge"),
            Some(FlightSite::GoogleFlights)
        );
        assert_eq!(FlightSite::from_name("Ryanair"), None);
        let q = query(
            json!({"from":"Wien","to":"Barcelona","depart":"2026-12-20","return":"2026-12-27","adults":2,"cabin":"business"}),
        );
        let url = flight_url(FlightSite::GoogleFlights, &q).unwrap();
        assert!(
            url.starts_with("https://www.google.com/travel/flights?q="),
            "{url}"
        );
        let words = urlencoding::decode(url.split("q=").nth(1).unwrap().split('&').next().unwrap())
            .unwrap()
            .into_owned();
        assert_eq!(
            words,
            "Flights from Wien to Barcelona on 2026-12-20 through 2026-12-27 for 2 adults business class"
        );
        let one_way = query(json!({"to":"Rom","depart":"2027-01-05"}));
        let url = flight_url(FlightSite::GoogleFlights, &one_way).unwrap();
        assert!(url.contains("one%20way") && !url.contains("from"), "{url}");
    }

    #[test]
    fn comparison_sites_get_codes_and_dates() {
        let q = query(
            json!({"from":"Wien","to":"London","depart":"2026-12-20","return":"2026-12-27","adults":2}),
        );
        assert_eq!(
            flight_url(FlightSite::Skyscanner, &q).unwrap(),
            "https://www.skyscanner.at/transport/flights/vie/lon/261220/261227/?adultsv2=2&cabinclass=economy&rtn=1"
        );
        assert_eq!(
            flight_url(FlightSite::Kayak, &q).unwrap(),
            "https://www.kayak.de/flights/VIE-LON/2026-12-20/2026-12-27/2adults"
        );
        // Unbekannte Stadt oder fehlendes Datum: Google Flights übernimmt.
        let unknown = query(json!({"from":"Wien","to":"Kleinkleckersdorf","depart":"2026-12-20"}));
        assert_eq!(flight_url(FlightSite::Kayak, &unknown), None);
        let undated = query(json!({"from":"VIE","to":"BCN"}));
        assert_eq!(flight_url(FlightSite::Kayak, &undated), None);
        assert!(flight_url(FlightSite::Skyscanner, &undated).is_some());
        assert_eq!(place_code("München"), Some("MUC".into()));
        assert_eq!(place_code("Flughafen Wien"), Some("VIE".into()));
        assert_eq!(place_code("bcn"), Some("BCN".into()));
    }

    #[test]
    fn bad_dates_become_hints_for_the_model() {
        assert!(
            flight_query(&json!({"to":"Rom","depart":"nächsten Freitag"}))
                .unwrap_err()
                .to_string()
                .contains("JJJJ-MM-TT")
        );
        assert!(
            flight_query(&json!({"to":"Rom","depart":"2027-01-05","return":"2027-01-01"})).is_err()
        );
        assert!(flight_query(&json!({"from":"Wien"})).is_err());
        assert_eq!(query(json!({"to":"Rom","adults":40})).adults, 9);
    }
}
