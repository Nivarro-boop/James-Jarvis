//! Personal Apple Wallet cards. The assistant may suggest a draft, but the
//! only route to signing and the one-time transfer is an explicit desktop action.
#[cfg(windows)]
mod signer;
mod transfer;
pub use transfer::{Phase, Share, Transfers};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Cursor, Write};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

#[derive(Deserialize, Serialize, PartialEq, Eq, Clone, Copy, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Info,
    Event,
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub kind: Kind,
    pub title: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub note: String,
}

fn field(text: &str, max: usize, multiline: bool) -> Result<String> {
    let value = text.trim().replace("\r\n", "\n");
    if value.chars().count() > max
        || value.chars().any(|c| {
            (c.is_control() && !(c == '\n' && multiline))
                || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        bail!("Kartentext ist zu lang oder enthält unzulässige Steuerzeichen.");
    }
    Ok(value)
}

impl Draft {
    pub fn validated(self) -> Result<Self> {
        let title = field(&self.title, 60, false)?;
        if title.is_empty() {
            bail!("Bitte einen Titel für den Wallet-Pass angeben.");
        }
        let (start, location) = if self.kind == Kind::Event {
            let time = chrono::DateTime::parse_from_rfc3339(&self.start)
                .context("Für Termine braucht James Datum und Uhrzeit mit Zeitzone.")?;
            (
                time.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                field(&self.location, 100, false)?,
            )
        } else {
            // Fields hidden by the card type must never be embedded.
            (String::new(), String::new())
        };
        Ok(Self {
            kind: self.kind,
            title,
            detail: field(&self.detail, 100, false)?,
            location,
            start,
            note: field(&self.note, 600, true)?,
        })
    }
}

/// Public metadata from an eligible Windows certificate. No private key,
/// password, signing input or arbitrary pass.json is exposed through IPC.
#[derive(Serialize, Clone, Debug)]
pub struct Issuer {
    pub id: String,
    pub pass_type: String,
    pub team: String,
    pub organization: String,
}

impl Issuer {
    fn valid(&self) -> bool {
        self.pass_type.starts_with("pass.")
            && self.pass_type.len() <= 255
            && self.pass_type.split('.').all(|part| {
                !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
            && self.team.len() == 10
            && self
                .team
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && !self.organization.trim().is_empty()
    }
}

#[derive(Serialize)]
pub struct Options {
    issuers: Vec<Issuer>,
    networks: Vec<transfer::Network>,
}

pub fn options() -> Result<Options> {
    #[cfg(windows)]
    let issuers = signer::list()?;
    #[cfg(not(windows))]
    let issuers = Vec::new();
    Ok(Options {
        issuers,
        networks: transfer::networks()?,
    })
}

fn pass_json(draft: &Draft, issuer: &Issuer) -> Value {
    let event = draft.kind == Kind::Event;
    let mut pass = json!({
        "formatVersion": 1,
        "passTypeIdentifier": issuer.pass_type,
        "teamIdentifier": issuer.team,
        "organizationName": issuer.organization,
        "serialNumber": uuid::Uuid::new_v4().to_string(),
        "description": draft.title,
        "logoText":"James",
        "backgroundColor":"rgb(26, 34, 64)",
        "foregroundColor":"rgb(255, 255, 255)",
        "labelColor":"rgb(185, 206, 255)",
    });
    let mut fields = json!({"primaryFields":[{"key":"title","label":if event {"TERMIN"} else {"INFOKARTE"},"value":draft.title}]});
    let mut secondary = Vec::new();
    if event {
        pass["relevantDate"] = json!(draft.start);
        pass["relevantDates"] = json!([{"date":draft.start}]);
        secondary.push(json!({"key":"start","label":"BEGINN","value": draft.start,
            "dateStyle":"PKDateStyleMedium","timeStyle":"PKDateStyleShort"}));
        if !draft.location.is_empty() {
            secondary.push(json!({"key":"location","label":"ORT","value":draft.location}));
        }
    }
    if !draft.detail.is_empty() {
        let detail = json!({"key":"detail","label":"INFO","value":draft.detail});
        if event {
            fields["auxiliaryFields"] = json!([detail]);
        } else {
            secondary.push(detail);
        }
    }
    if !secondary.is_empty() {
        fields["secondaryFields"] = json!(secondary);
    }
    let mut back = Vec::new();
    if !draft.note.is_empty() {
        back.push(json!({"key":"note","label":"Notiz","value":draft.note}));
    }
    back.push(
        json!({"key":"source","label":"Über diese Karte","value":if event {
        "Persönliche Terminkarte aus James. Kein Einlassnachweis."
    } else { "Persönliche Infokarte aus James." }}),
    );
    fields["backFields"] = json!(back);
    pass[if event { "eventTicket" } else { "generic" }] = fields;
    pass
}

// Wallet mandates SHA-1 for individual files in manifest.json. The detached
// CMS signature over the exact manifest bytes uses SHA-256.
fn manifest_digest(data: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, data)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn package(
    draft: Draft,
    issuer: &Issuer,
    sign: impl FnOnce(&[u8]) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    let draft = draft.validated()?;
    if !issuer.valid() {
        bail!("Ungültiges Apple-Passzertifikat.");
    }
    let pass = serde_json::to_vec(&pass_json(&draft, issuer))?;
    let assets: [(&str, &[u8]); 4] = [
        ("pass.json", &pass),
        (
            "icon.png",
            include_bytes!("../../icons/ios/AppIcon-29x29@1x.png"),
        ),
        (
            "icon@2x.png",
            include_bytes!("../../icons/ios/AppIcon-29x29@2x.png"),
        ),
        (
            "icon@3x.png",
            include_bytes!("../../icons/ios/AppIcon-29x29@3x.png"),
        ),
    ];
    let mut manifest = serde_json::Map::new();
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, data) in assets {
        manifest.insert(name.into(), json!(manifest_digest(data)));
        zip.start_file(name, options)?;
        zip.write_all(data)?;
    }
    let bytes = serde_json::to_vec(&manifest)?;
    let signature = sign(&bytes)?;
    if signature.is_empty() {
        bail!("Die Passsignatur fehlt.");
    }
    zip.start_file("manifest.json", options)?;
    zip.write_all(&bytes)?;
    zip.start_file("signature", options)?;
    zip.write_all(&signature)?;
    Ok(zip.finish()?.into_inner())
}

#[cfg(windows)]
fn issue(draft: Draft, id: &str) -> Result<Vec<u8>> {
    signer::issue(draft, id)
}

#[cfg(not(windows))]
fn issue(_draft: Draft, _id: &str) -> Result<Vec<u8>> {
    bail!("Für die Signatur wird die Windows-App benötigt.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn sample() -> Draft {
        Draft {
            kind: Kind::Event,
            title: "  Treffen in Köln  ".into(),
            detail: "Gruppe A".into(),
            location: "Schulhof".into(),
            start: "2027-01-03T10:00:00+01:00".into(),
            note: "Erste Zeile\r\nZweite Zeile".into(),
        }
    }

    fn issuer() -> Issuer {
        Issuer {
            id: "test".into(),
            pass_type: "pass.example.test".into(),
            team: "TEAMTEST01".into(),
            organization: "Test".into(),
        }
    }

    #[test]
    fn only_validated_personal_fields_and_fixed_issuer_reach_wallet() {
        let mut draft = sample();
        let event = pass_json(&draft.clone().validated().unwrap(), &issuer());
        assert_eq!(
            event["eventTicket"]["primaryFields"][0]["value"],
            "Treffen in Köln"
        );
        assert_eq!(
            event["eventTicket"]["backFields"][0]["value"],
            "Erste Zeile\nZweite Zeile"
        );
        assert_eq!(event["relevantDates"][0]["date"], draft.start);
        assert!(event.get("generic").is_none());
        draft.kind = Kind::Info;
        let info = pass_json(&draft.validated().unwrap(), &issuer());
        assert!(info.get("eventTicket").is_none());
        assert!(info.get("generic").is_some());
        assert!(info.get("relevantDate").is_none());
        assert!(!info.to_string().contains("Schulhof"));
        assert_ne!(info["serialNumber"], event["serialNumber"]);
        assert_eq!(event["teamIdentifier"], issuer().team);
        assert_eq!(event["passTypeIdentifier"], issuer().pass_type);
        for attack in [
            "webServiceURL",
            "organizationName",
            "passTypeIdentifier",
            "teamIdentifier",
            "signature",
        ] {
            let mut raw = serde_json::to_value(sample()).unwrap();
            raw[attack] = json!("x");
            assert!(serde_json::from_value::<Draft>(raw).is_err());
        }
    }

    #[test]
    fn invalid_or_unsigned_passes_never_leave_the_issuer() {
        let invalid = Draft {
            start: "2025-01-01".into(),
            ..sample()
        };
        assert!(package(invalid, &issuer(), |_| panic!("must not sign")).is_err());
        for title in [
            "",
            "  ",
            "title\nhidden",
            "text\u{202e}secret",
            &"ä".repeat(61),
        ] {
            assert!(Draft {
                title: title.into(),
                ..sample()
            }
            .validated()
            .is_err());
        }
        assert!(package(
            sample(),
            &Issuer {
                team: "short".into(),
                ..issuer()
            },
            |_| panic!("must not sign")
        )
        .is_err());
        assert!(package(sample(), &issuer(), |_| Ok(vec![])).is_err());
    }

    #[test]
    fn archive_contains_only_manifest_signature_and_hashed_assets() {
        let mut signed = Vec::new();
        let data = package(sample(), &issuer(), |manifest| {
            signed = manifest.to_vec();
            Ok(b"test-only".to_vec())
        })
        .unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(data)).unwrap();
        assert_eq!(zip.len(), 6);
        let mut file = |name: &str| {
            let mut bytes = Vec::new();
            zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
            bytes
        };
        assert_eq!(file("signature"), b"test-only");
        assert_eq!(file("manifest.json"), signed);
        let manifest: Value = serde_json::from_slice(&signed).unwrap();
        assert_eq!(manifest.as_object().unwrap().len(), 4);
        for (name, size) in [
            ("icon.png", 29),
            ("icon@2x.png", 58),
            ("icon@3x.png", 87),
            ("pass.json", 0),
        ] {
            let bytes = file(name);
            assert_eq!(manifest[name], manifest_digest(&bytes));
            if size > 0 {
                assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
                assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), size);
                assert_eq!(u32::from_be_bytes(bytes[20..24].try_into().unwrap()), size);
            }
        }
        assert_eq!(
            manifest_digest(b"abc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }
}

#[cfg(test)]
mod verification;
