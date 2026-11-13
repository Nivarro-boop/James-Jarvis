# Jarvis signieren & verteilen (Windows SmartScreen + Smart App Control)

Warum nötig: Eine unsignierte `.exe` löst beim Herunterladen SmartScreen aus
("Unbekannter Herausgeber") und wird bei aktivem **Smart App Control (SAC)**
komplett blockiert (`os error 4551`). Egal welche Programmiersprache — SmartScreen
und SAC prüfen **Signatur + Ruf des Herausgebers**, nicht die Sprache. Eine
C++-, Go- oder Electron-App ist genauso betroffen.

Die einzige Lösung, die SAC vertraut, ist eine Signatur von einem **Microsoft
vertrauten Signierer**. Selbst-signierte Zertifikate reichen **nicht**.

## Empfohlen: Azure Trusted Signing (~10 $/Monat)

Microsofts eigener Signierdienst. Das Zertifikat kettet an die Microsoft-Root →
SmartScreen und SAC vertrauen **sofort**, ohne dass erst Ruf aufgebaut werden muss.

### Einmalige Einrichtung
1. Azure-Konto anlegen: <https://portal.azure.com>
2. Dienst **"Trusted Signing"** suchen → **Trusted Signing Account** anlegen
   (Region z. B. `West Europe`).
3. **Identität bestätigen** (Identity Validation):
   - *Individual* (Einzelperson) oder *Organization* (Firma).
   - Dauer meist 1–7 Tage. Bei Firma wird die Firma geprüft; der im Zertifikat
     angezeigte Herausgebername ist der geprüfte Name.
4. **Certificate Profile** anlegen (Typ: *Public Trust*).
5. App-Registrierung (Service Principal) für GitHub Actions erstellen und ihr die
   Rolle **"Trusted Signing Certificate Profile Signer"** auf dem Account geben.

### GitHub-Secrets setzen
Repo → *Settings* → *Secrets and variables* → *Actions* → *New repository secret*:

| Secret | Wert |
|---|---|
| `AZURE_TENANT_ID` | Verzeichnis-(Tenant-)ID |
| `AZURE_CLIENT_ID` | App-Registrierung (Client-)ID |
| `AZURE_SUBSCRIPTION_ID` | Abonnement-ID |
| `AZURE_SIGNING_ENDPOINT` | z. B. `https://weu.codesigning.azure.net` |
| `AZURE_SIGNING_ACCOUNT` | Name des Trusted-Signing-Accounts |
| `AZURE_CERT_PROFILE` | Name des Certificate Profile |

Sind diese gesetzt, signiert `.github/workflows/release.yml` automatisch.
Für die Anmeldung ohne Passwort (OIDC) in der App-Registrierung eine
*Federated credential* für dieses GitHub-Repo hinterlegen.

## Verteilen (kein Compile auf deinem PC nötig)

Der GitHub-Cloud-Runner hat **kein** Smart App Control — dort baut Rust/Tauri
immer durch, auch wenn SAC auf deinem PC an bleibt.

```bash
git tag v0.1.0
git push origin v0.1.0
```

→ Actions baut, signiert, hängt `Jarvis_0.1.0_x64-setup.exe` an das GitHub-Release.
Downloader bekommen **keine** Warnung, auch mit SAC an.

## Alternative Zertifikate

- **EV Code Signing** (DigiCert, Sectigo, …): ~300–500 €/Jahr, Hardware-Token/HSM.
  SmartScreen sofort grün. Mehr Aufwand als Trusted Signing.
- **OV Code Signing** (Standard): billiger, aber SmartScreen warnt so lange, bis
  genug Downloads Ruf aufgebaut haben — für SAC unzureichend. **Nicht empfohlen.**

## Lokal entwickeln

Zum Bauen/Testen auf dem eigenen PC muss SAC aus sein (Windows-Sicherheit →
App- & Browsersteuerung → Smart App Control → **Aus**). SAC lässt sich nur per
Windows-Neuinstallation wieder einschalten. Wer SAC an lässt, baut ausschließlich
über GitHub Actions (Cloud) und lädt den fertigen, signierten Installer herunter.
