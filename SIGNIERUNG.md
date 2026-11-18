# Windows-Installer signieren

Der Release-Workflow kann sowohl die Jarvis-Anwendung als auch ihren Installer signieren. Ohne eingerichtete Zugangsdaten erstellt er einen **unsignierten Test-Installer**. Smart App Control kann unbekannte, unsignierte Programme blockieren.

Eine gÃ¼ltige Signatur bestÃ¤tigt Herausgeber und unverÃ¤nderten Inhalt. Sie garantiert nicht, dass SmartScreen bei einer neuen Datei keine Warnung zeigt: DafÃ¼r berÃ¼cksichtigt Windows auch den Ruf der Datei und des Herausgebers. Laut Microsoft erhalten auch EV-Zertifikate keinen automatischen Vertrauensvorschuss mehr. [Microsoft: SmartScreen-Reputation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)

## Microsoft Artifact Signing

Der vorbereitete GitHub-Workflow unterstÃ¼tzt Microsoft Artifact Signing (frÃ¼her Trusted Signing). DafÃ¼r sind ein Azure-Konto, die IdentitÃ¤tsprÃ¼fung, ein Signierkonto, ein Zertifikatprofil und eine GitHub-Anmeldung Ã¼ber OIDC erforderlich. Der Dienst ist kostenpflichtig; VerfÃ¼gbarkeit und Voraussetzungen hÃ¤ngen von Standort und Art des Kontos ab. Laut Microsoft ist Artifact Signing fÃ¼r Einzelpersonen derzeit nur in den USA und Kanada verfÃ¼gbar, fÃ¼r Organisationen auch in der EU und im Vereinigten KÃ¶nigreich. [Microsoft: SigniermÃ¶glichkeiten](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options)

Nach der Einrichtung mÃ¼ssen im Repository unter **Settings â†’ Secrets and variables â†’ Actions** diese Secrets hinterlegt werden:

| Secret | Inhalt |
|---|---|
| `AZURE_TENANT_ID` | Azure-Verzeichnis-ID |
| `AZURE_CLIENT_ID` | ID der App-Registrierung |
| `AZURE_SUBSCRIPTION_ID` | Azure-Abonnement-ID |
| `AZURE_SIGNING_ENDPOINT` | Endpunkt des Signierdienstes in der gewÃ¤hlten Region |
| `AZURE_SIGNING_ACCOUNT` | Name des Signierkontos |
| `AZURE_CERT_PROFILE` | Name des Zertifikatprofils |

Die App-Registrierung benÃ¶tigt die Rolle **Artifact Signing Certificate Profile Signer** und eine passende GitHub-OIDC-Vertrauensbeziehung fÃ¼r den Zweig oder Tag, von dem der Workflow ausgefÃ¼hrt wird. Wenn die Zugangsdaten fehlen, wird nicht signiert; wenn sie unvollstÃ¤ndig sind, kann die Signierung fehlschlagen.

Der Workflow baut zuerst `jarvis.exe`, signiert die App, packt sie ohne nachtrÃ¤gliche Ã„nderung der App-Datei in den NSIS-Installer und signiert anschlieÃŸend auch den Installer. Andere Code-Signing-Zertifikate benÃ¶tigen eine entsprechend angepasste Signierkonfiguration. [Tauri: Windows-Code-Signing](https://v2.tauri.app/distribute/sign/windows/)

## Build ausfÃ¼hren

Unter **Actions â†’ Release â†’ Run workflow** den gewÃ¼nschten Zweig auswÃ¤hlen. Der Installer erscheint nach einem erfolgreichen Lauf als Workflow-Artefakt `Jarvis-Setup`. Ein `vâ€¦`-Tag erstellt zusÃ¤tzlich ein GitHub-Release; ein manuell gestarteter Lauf verÃ¶ffentlicht kein Release.

Vor der Weitergabe sollten Installation und Start auf einem passenden Windows-Rechner geprÃ¼ft werden. Ein Cloud-Build allein bestÃ¤tigt weder die Anmeldung bei einem KI-Anbieter noch die FunktionsfÃ¤higkeit auf jedem ZielgerÃ¤t.
