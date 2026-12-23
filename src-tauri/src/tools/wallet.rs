//! The model only supplies visible card text. It cannot pick a certificate,
//! sign, start a listener, or see a transfer URL.
use super::{Outcome, Tool, ToolCtx};
use crate::wallet::Draft;
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct WalletDraft;

fn preview(args: Value) -> anyhow::Result<Outcome> {
    let draft: Draft = serde_json::from_value(args)?;
    let draft = draft.validated()?;
    Ok(Outcome::text("Der Entwurf ist in James geöffnet. Der Nutzer prüft die Karte und klickt selbst auf „Signieren und QR-Code anzeigen“. Der Pass wurde noch nicht signiert oder übertragen.")
        .with_panel("wallet","Apple Wallet",serde_json::to_value(draft)?))
}

#[async_trait]
impl Tool for WalletDraft {
    fn name(&self) -> &'static str {
        "wallet_draft"
    }
    fn description(&self) -> &'static str {
        "Bereitet eine persönliche Infokarte oder Terminkarte für Apple Wallet auf dem iPhone vor (.pkpass per QR-Code ohne E-Mail). Nur ein Entwurf. Keine Zahlkarte oder Eintrittsberechtigung. Der Nutzer signiert und überträgt ihn im Panel."
    }
    fn parameters(&self) -> Value {
        json!({"type":"object","properties":{
            "kind":{"type":"string","enum":["info","event"]},
            "title":{"type":"string","description":"Kurzer Titel bis 60 Zeichen"},
            "detail":{"type":"string","description":"Zusatzinfo bis 100 Zeichen"},
            "location":{"type":"string","description":"Ort des Termins bis 100 Zeichen"},
            "start":{"type":"string","description":"Bei event erforderlich, Beginn als RFC3339 mit Zeitzonenoffset"},
            "note":{"type":"string","description":"Optionale Notiz auf der Rückseite, bis 600 Zeichen"}
        },"required":["kind","title"]})
    }
    fn label(&self, _: &Value) -> String {
        "Wallet-Pass entwerfen".into()
    }
    async fn run(&self, args: Value, _: &ToolCtx) -> anyhow::Result<Outcome> {
        preview(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_cannot_choose_signer_or_open_a_transfer() {
        let output = preview(json!({"kind":"info","title":"Lerngruppe"})).unwrap();
        let (kind, _, data) = output.panel.unwrap();
        assert_eq!(kind, "wallet");
        assert_eq!(data["title"], "Lerngruppe");
        assert!(data.get("url").is_none());
        for key in ["issuer", "ip", "url", "signature", "webServiceURL"] {
            let mut args = json!({"kind":"info","title":"Karte"});
            args[key] = json!("override");
            assert!(preview(args).is_err());
        }
    }
}
