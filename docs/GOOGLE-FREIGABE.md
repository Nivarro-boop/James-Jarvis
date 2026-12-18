# James und die öffentliche Google-Verbindung

Stand 13. Dezember 2026. **Die Google-Anwendung ist im Testmodus.** Die Website liegt als lokaler Entwurf im Ordner [website](../website/index.html). Die Windows-App verbindet ein Google-Konto für den Zugriff auf Google-Dienste. Sie erstellt dadurch kein James-Konto.

## Vor einer Veröffentlichung

1. **Verantwortung klären.** Der Entwurf enthält bewusst keine private Anschrift, private Mailadresse oder persönlichen Namen des Betreibers. Kläre vor einer Veröffentlichung, wer tatsächlich für Website und Datenverarbeitung verantwortlich ist und welche Angaben erforderlich sind. Die [österreichische Datenschutzbehörde](https://dsb.gv.at/rechte-pflichten/ihre-rechte-als-betroffene-person) erläutert die Informationspflichten. Prüfe für die Website auch die [Offenlegung nach § 25 Mediengesetz](https://ris.bka.gv.at/eli/bgbl/1981/314/P25/NOR40134353). Eine separate Projekt-Mailadresse schützt das private Postfach, ersetzt aber keine erforderliche Identitätsangabe.
2. **Supportadresse prüfen.** Im Google-Projekt ist bereits eine persönliche Gmail-Adresse als Nutzersupport hinterlegt. Google kann diese beim Einwilligungsprozess anzeigen. Vor der Freigabe eine dafür bestimmte, betreute Adresse oder geeignete Google-Gruppe in den [App-Angaben](https://console.cloud.google.com/auth/branding?project=gen-lang-client-0013571001) auswählen und deren Darstellung prüfen. Die Kontaktdaten für Google und die für die Nutzer sind getrennte Felder.
3. **Datenflüsse abschließen.** Vorgesehene Hosting-, KI-, Sprach- und Synchronisierungsanbieter, Rechtsgrundlagen, Empfänger, mögliche Drittlandtransfers, Löschfristen, Protokollierung und Kontaktwege belegen. Kläre die Rolle der Anbieter. Überprüfe auch, ob Inhalte aus Google-Antworten in gespeicherte Unterhaltungen, Gedächtnis, Lernfunktionen, Sprachdienste oder Sicherungen gelangen. Die [Regeln für Google Workspace](https://developers.google.com/workspace/workspace-api-user-data-developer-policy) betreffen auch abgeleitete Daten. Schließe unzulässige Nutzungen wie allgemeines Modelltraining bei allen auswählbaren Diensten aus, bevor du die Einhaltung erklärst. Erst danach die Entwurfshinweise ersetzen.
4. **Website bereitstellen.** Nur die sechs Dateien im Ordner `website` gehören ins Webverzeichnis. Niemals den Projektordner oder die Google-Client-Datei hochladen. Beide HTML-Seiten müssen ohne Anmeldung über HTTPS auf derselben kontrollierten Domain erreichbar sein. Inhaberschaft in der Google Search Console nachweisen. Startseite, Datenschutzerklärung und autorisierte Domain gemäß [Google-Vorgaben zum Branding](https://developers.google.com/identity/protocols/oauth2/production-readiness/brand-verification) hinterlegen.
5. **Rechte und APIs prüfen.** Die Gmail API ist im Projekt aktiviert. Im zuletzt geprüften Dashboard waren Kalender, Drive, Tasks und People nicht aktiv. Vor dem Anbieten dieser Funktionen die zugehörigen APIs aktivieren und mit Testdaten prüfen oder die angeforderten Berechtigungen und die Website entsprechend reduzieren. Den Umfang möglichst auf die jeweils genutzte Funktion begrenzen.
6. **Google-Prüfung vorbereiten.** In der [Zielgruppe](https://console.cloud.google.com/auth/audience?project=gen-lang-client-0013571001) die Voraussetzungen für den Produktivmodus und im [Überprüfungscenter](https://console.cloud.google.com/auth/verification?project=gen-lang-client-0013571001) die erforderlichen Nachweise kontrollieren. Für die eingeschränkten Berechtigungen können je nach Datenfluss eine [zusätzliche Prüfung und ein Sicherheitsgutachten](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification) nötig sein. Die Umstellung auf Produktion ist keine Verifizierung. Den Hinweis zur Testphase auf der Startseite erst nach der tatsächlichen Umstellung aktualisieren.

## Begründungen für die sechs derzeit angefragten Berechtigungen

Die Liste ist in Google Cloud gespeichert. Sie beschreibt den Iststand und ist kein Nachweis, dass jeder Umfang für jede Person erforderlich ist. Der gemeinsame Präfix lautet `https://www.googleapis.com/auth/`.

| Bereich | Was James damit macht | Was vor der Einreichung zu prüfen ist |
| --- | --- | --- |
| gmail.readonly | Gmail-Suche und Prüfung von Ticketanhängen. | Die Ticketprüfung braucht die Originalanhänge. Eine reine Metadatensuche reicht dafür nicht aus. |
| gmail.send | Bestätigte Nachrichten, Adressbestätigung und Ticketversand. | Im Video das feste Versandziel und den Schalter für die Automatik zeigen. |
| calendar.events | Termine des Hauptkalenders lesen und anlegen. | Geringeren Umfang für eigene Kalender prüfen. |
| drive.readonly | Bereits vorhandene Dateien nach Namen finden und unterstützte Inhalte lesen. | Alternative mit Dateiauswahl und drive.file prüfen. Sie würde die Suche einschränken. |
| tasks | Aufgaben der Standardliste lesen und anlegen. | Schreibrecht nur für das Anlegen anfordern, wenn die Anmeldung aufgeteilt wird. |
| contacts.readonly | Kontakte suchen und Namen, Telefonnummern und E-Mail-Adressen abrufen. | Nur die Felder abfragen, die für die Nutzeranfrage nötig sind. |

## Ablauf für eine Vorführung mit Beispieldaten

Zeige die öffentliche Startseite und die Datenschutzerklärung, dann in der Windows-App die Erläuterung direkt vor „Mit Google verbinden“. Zeige Googles Einwilligungsdialog, die tatsächlich angeforderten Berechtigungen und für jeden Bereich einen vollständigen Ablauf. Verwende ausschließlich ein dafür eingerichtetes Konto mit fiktiven Inhalten. Demonstriere bei Tickets die Bestätigung der Empfangsadresse, die freiwillige Aktivierung, eine Testmail mit Anhang, das Ausschalten und „Google trennen“. Keine Passwörter, Bestätigungscodes, Zugangstoken oder echten Tickets aufzeichnen.
