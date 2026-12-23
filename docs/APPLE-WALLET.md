# Eine persönliche Karte in Apple Wallet

James erstellt eine **Infokarte** oder **Terminkarte** als signierte `.pkpass`-Datei auf deinem Windows-PC. Du brauchst weder eine E-Mail noch einen Cloud-Speicher. Eine persönliche Terminkarte ersetzt kein Ticket des Veranstalters. Der Ablauf stellt keine Zahlungskarte oder amtliche Bescheinigung aus.

## Vom PC aufs iPhone

1. Verbinde iPhone und PC mit demselben vertrauenswürdigen privaten Netz. Auch ein PC per Netzwerkkabel funktioniert, wenn er im selben IPv4-Subnetz ist.
2. Tippe in James `/wallet`, sage „Öffne Apple Wallet“ oder öffne **⋯ → Apple Wallet**. Du kannst James auch bitten, eine persönliche Karte für einen bestimmten Termin zu entwerfen. Aus der Liste deiner [Google-Kalendertermine](GOOGLE-WORKSPACE.md) übernimmt **Als Wallet-Pass** den Termin direkt.
3. Prüfe Titel, Zusatzinfo und die optionale Notiz auf der Rückseite. Terminkarten zeigen Ort und Beginn in der Ortszeit des PCs. Ganztägige Kalendertermine werden zu Infokarten mit Datum.
4. Wähle gegebenenfalls das passende Passzertifikat und den Netzwerkadapter. Klicke **Signieren und QR-Code anzeigen**. Der Code gilt für **einen Abruf innerhalb von drei Minuten**.
5. Scanne den Code mit der iPhone-Kamera und öffne den Link in Safari. Prüfe die Vorschau und tippe in Wallet auf **Hinzufügen**. James erkennt nur die Übertragung. Die Entscheidung, die Karte zu speichern, bleibt auf dem iPhone.

## Voraussetzung für die Signatur

Apple Wallet verlangt ein gültiges **Pass Type ID Certificate** für die ausstellende Person oder Organisation. Ein Apple-Account allein reicht dafür nicht. Ohne ein solches Zertifikat kannst du die Karte in James entwerfen und ansehen.

- Verwende ausschließlich ein Passzertifikat, für das du ausstellungsberechtigt bist. Falls du es als `.p12` oder `.pfx` mit privatem Schlüssel hast, öffne es direkt in Windows. Wähle im Importassistenten **Aktueller Benutzer → Eigene Zertifikate**. Ein Passwort gehört nur in den Windows-Dialog. Eine reine `.cer`-Datei enthält keinen privaten Schlüssel.
- Klicke in James auf **Zertifikate und Netzwerk prüfen**. James zeigt gültige Pass-Type-IDs mit Schlüssel aus dem persönlichen Windows-Speicher und überprüft die Signatur gegen Apples WWDR-G4-Zwischenzertifikat.
- James übernimmt die Pass-Type-ID, Team-ID und Organisation aus dem Zertifikat. Diese Angaben gehören zum ausgestellten Pass. Der private Schlüssel bleibt im Windows-Zertifikatsspeicher. Die App hat kein Uploadfeld für Schlüssel oder Passwörter.
- Das Modell darf einen Textentwurf liefern. Nur die Desktop-Oberfläche kann das Signieren und die lokale Freigabe auslösen. Wenn du die Karte direkt im Formular eingibst, braucht James dafür keine KI. Angaben aus einem Gespräch unterliegen den gewählten Chat- und Verlaufseinstellungen.

## Datenschutz und Fehlerbehebung

Der QR-Code enthält eine zufällige, zeitlich begrenzte HTTP-Adresse. James liefert die Datei direkt aus dem Arbeitsspeicher. Sie landet auf keinem öffentlichen Server. Die Apple-Signatur schützt vor Änderungen, der lokale HTTP-Transport ist **unverschlüsselt**. Wer den Code sehen kann und im selben Subnetz ist, kann den Pass abrufen. Verwende keine sensiblen Inhalte und zeige den Code nicht im Bildschirmstream.

- Wenn die Kamera den Link nicht öffnet, prüfe, ob beide Geräte im selben privaten Netz sind. Ein Gastnetz kann die Kommunikation zwischen Geräten sperren. Wähle in James den passenden Adapter und prüfe die Windows-Firewall für dieses private Netz.
- **Übertragung beenden**, Schließen der Karte, Verbergen im Infobereich, eine neue Freigabe oder Ablauf der Frist machen den alten Link ungültig. Eine als Download ausgeführte Linkvorschau kann den Abruf bereits verbrauchen. Erstelle dann einen neuen Code.
- Wenn Safari die Datei erhält, aber Wallet sie ablehnt, prüfe das Zertifikat, die Systemzeit und das angezeigte Pass-Type-ID-Konto. Die Windows-App kann die tatsächliche Installation auf dem iPhone nicht überprüfen.

## Technische Prüfung

Das Paket enthält `pass.json`, drei Icon-Größen, `manifest.json` mit den von Apple vorgegebenen SHA-1-Prüfsummen und die separate PKCS-7-Signatur mit SHA-256, Signierzeit und WWDR-Zwischenzertifikat. Windows überprüft die Signatur vor der Freigabe. Der Server liefert `application/vnd.apple.pkpass` und `Cache-Control: no-store`. Der Abrufpfad enthält 192 zufällige Bits. Nur ein erfolgreicher GET liefert den Inhalt. HEAD und explizit gekennzeichnete Vorabrufe verbrauchen den Link nicht.

`cargo test --manifest-path src-tauri/Cargo.toml wallet::` testet die Paketstruktur, den Einmalabruf und die lokale Begrenzung. Der Signaturtest verwendet eine temporäre Test-Zertifikatskette und prüft das Ergebnis mit OpenSSL. Auf Windows wird dabei die native Signaturfunktion mit einem flüchtigen Schlüsselspeicher benutzt. Die Testkette ist in Wallet nicht vertrauenswürdig. Für den abschließenden Gerätetest ist ein autorisiertes Passzertifikat nötig.

Das öffentliche [Apple-WWDR-G4-Zertifikat](https://www.apple.com/certificateauthority/AppleWWDRCAG4.cer) liegt in `src-tauri/src/wallet/AppleWWDRCAG4.cer` und ist bis 10. Dezember 2030 gültig. SHA-256-Fingerabdruck `ea4757885538dd8cb59ff4556f676087d83c85e70902c122e42c0808b5bce14c`. Bei einem Wechsel des Apple-Zwischenzertifikats muss die App das neue Zertifikat unterstützen.

[Apple-Dokumentation zum Aufbau eines Passes](https://developer.apple.com/documentation/walletpasses/building-a-pass) · [Apple PKI](https://www.apple.com/certificateauthority/)
