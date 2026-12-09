# James signieren

Es gibt zwei Wege: ein gekauftes Zertifikat, mit dem du James auf deinem PC signierst, oder Microsoft Artifact Signing im Release-Workflow (Azure). Ohne Azure-Zugangsdaten erstellt der Release-Workflow einen **unsignierten Test-Installer**. Smart App Control kann unbekannte, unsignierte Programme blockieren.

Eine gültige Signatur bestätigt Herausgeber und unveränderten Inhalt. Sie garantiert nicht, dass SmartScreen bei einer neuen Datei keine Warnung zeigt: Dafür berücksichtigt Windows auch den Ruf der Datei und des Herausgebers. Laut Microsoft erhalten auch EV-Zertifikate keinen automatischen Vertrauensvorschuss mehr. [Microsoft: SmartScreen-Reputation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)

Für Erstinstallationen ohne SmartScreen-Downloadwarnung beschreibt Microsoft die Verteilung eines MSIX-Pakets über den Microsoft Store. Dafür braucht James einen Eintrag mit verifizierter Herausgeberidentität im Partner Center und eine Store-Freigabe. Der GitHub-Workflow hier erstellt einen NSIS-Installer für die direkte Verteilung. [Microsoft: Signiermöglichkeiten](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options)

## Ohne Azure: Zertifikat einer Zertifizierungsstelle

Für Einzelpersonen außerhalb der USA und Kanadas ist das der übliche Weg.

1. Ein Code-Signing-Zertifikat (OV, oft „Standard“ genannt) bei einer Zertifizierungsstelle kaufen, deren Stammzertifikat Windows vertraut, etwa Certum, SSL.com, Sectigo oder DigiCert. Die Stelle prüft deine Identität, meist mit Ausweis und Video-Anruf. Preise und Laufzeiten vor dem Kauf vergleichen.
2. Seit Juni 2023 liegt der private Schlüssel immer auf Hardware: auf einem USB-Token oder in einem Cloud-Schlüsselspeicher des Anbieters (zum Beispiel Certum SimplySign, SSL.com eSigner, DigiCert KeyLocker). Neue Zertifikate gibt es nicht mehr als einfache PFX-Datei.
3. Die Software des Anbieters einrichten. Danach steht das Zertifikat in Windows unter „Eigene Zertifikate“.
4. James bauen und signieren:

```powershell
npm run tauri build -- --no-bundle
.\scripts\sign-james.ps1
npm run tauri bundle -- --bundles nsis --no-binary-patching
.\scripts\sign-james.ps1 -Files (Get-ChildItem src-tauri\target\release\bundle\nsis\*-setup.exe).FullName
```

Das Skript sucht `signtool.exe` aus dem Windows SDK und nimmt das einzige gültige Code-Signing-Zertifikat. Es signiert mit SHA-256 und Zeitstempel und prüft danach, ob Windows der Signatur vertraut. Mit Zeitstempel bleibt die Signatur gültig, wenn das Zertifikat später abläuft.

- Mehrere Zertifikate: `-Thumbprint <Fingerabdruck>` angeben; das Skript listet die Fingerabdrücke auf.
- Andere Dateien: `-Files <Pfad>, <Pfad>`.
- Zeitstempel-Dienst des eigenen Anbieters: `-TimestampUrl <Adresse>` (Standard: DigiCert).
- Nur den Ablauf testen, ohne Kauf: Mit `-PfxPath <Datei>` und `-AllowUntrusted` signiert das Skript mit einem selbst erstellten Zertifikat. Windows vertraut so einer Signatur nicht.

Zuerst wird `src-tauri\target\release\jarvis.exe` signiert, dann der Installer ohne nachträgliche Änderung der App gepackt und zuletzt der Installer selbst signiert. Jede Änderung an der EXE nach dem Signieren macht die Signatur ungültig.

**Was die Signatur bringt:** Smart App Control lässt Programme mit gültiger Signatur einer anerkannten Stelle laufen, auch wenn Microsoft sie noch nicht kennt. SmartScreen zeigt bei einem neuen Herausgeber anfangs trotzdem „Der Computer wurde durch Windows geschützt“, nennt dann aber deinen Namen als Herausgeber. Die Warnung verschwindet, sobald genug Leute das Programm geladen haben. Jede Version mit demselben Zertifikat signieren, damit dieser Ruf erhalten bleibt.

**Automatisch in der CI:** Mit einem USB-Token geht das nur auf dem eigenen PC. Mit einem Cloud-Schlüsselspeicher kann auch der GitHub-Workflow signieren; dafür braucht er die Zugangsdaten des Anbieters als Secrets und einen Schritt, den es noch nicht gibt.

## Microsoft Artifact Signing

Der vorbereitete GitHub-Workflow unterstützt Microsoft Artifact Signing (früher Trusted Signing). Dafür sind ein Azure-Konto, die Identitätsprüfung, ein Signierkonto, ein Zertifikatprofil und eine GitHub-Anmeldung über OIDC erforderlich. Der Dienst ist kostenpflichtig; Verfügbarkeit und Voraussetzungen hängen von Standort und Art des Kontos ab. Laut Microsoft ist Artifact Signing für Einzelpersonen derzeit nur in den USA und Kanada verfügbar, für Organisationen auch in der EU und im Vereinigten Königreich. [Microsoft: Signiermöglichkeiten](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options)

Nach der Einrichtung müssen im Repository unter **Settings → Secrets and variables → Actions** diese Secrets hinterlegt werden:

| Secret | Inhalt |
|---|---|
| `AZURE_TENANT_ID` | Azure-Verzeichnis-ID |
| `AZURE_CLIENT_ID` | ID der App-Registrierung |
| `AZURE_SUBSCRIPTION_ID` | Azure-Abonnement-ID |
| `AZURE_SIGNING_ENDPOINT` | Endpunkt des Signierdienstes in der gewählten Region |
| `AZURE_SIGNING_ACCOUNT` | Name des Signierkontos |
| `AZURE_CERT_PROFILE` | Name des Zertifikatprofils |

Die App-Registrierung benötigt die Rolle **Artifact Signing Certificate Profile Signer** und eine passende GitHub-OIDC-Vertrauensbeziehung für den Zweig oder Tag, von dem der Workflow ausgeführt wird. Tag-Releases brauchen alle sechs Secrets. Bei einer teilweise eingerichteten Signierung stoppt auch ein manueller Lauf und nennt die fehlenden Secrets. Ein manueller Lauf ohne Signier-Secrets liefert einen Test-Installer.

Der Workflow baut zuerst `jarvis.exe`, signiert die App, packt sie ohne nachträgliche Änderung der App-Datei in den NSIS-Installer und signiert anschließend auch den Installer. Für ein signiertes Artefakt müssen beide Signaturen gültig sein und einen Zeitstempel haben. Andere Code-Signing-Zertifikate benötigen eine entsprechend angepasste Signierkonfiguration. [Tauri: Windows-Code-Signing](https://v2.tauri.app/distribute/sign/windows/)

## Build ausführen

Unter **Actions → Release → Run workflow** den gewünschten Zweig auswählen. Der Installer erscheint nach einem erfolgreichen Lauf als Workflow-Artefakt `Jarvis-Setup`. Ein `v…`-Tag erstellt zusätzlich ein GitHub-Release; ein manuell gestarteter Lauf veröffentlicht kein Release.

Vor der Weitergabe sollten Installation und Start auf einem passenden Windows-Rechner geprüft werden. Ein Cloud-Build allein bestätigt weder die Anmeldung bei einem KI-Anbieter noch die Funktionsfähigkeit auf jedem Zielgerät.
