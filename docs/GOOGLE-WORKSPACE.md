# Google Workspace in James

Öffne **Einstellungen → Verbindungen**, tippe `/google` oder sage „Google verbinden“. Diese Verbindung ist unabhängig von der James-Kontosynchronisierung und der Gemini-Stimme.

1. Wähle unter **Dienste und Rechte auswählen** die gewünschten Zugriffe. **Alle lesen** schaltet auch Chat und Classroom ein. Schreibzugriffe wählst du einzeln.
2. Wenn James einen Desktop-Client braucht, wähle die JSON-Datei lokal aus. Die Datei gehört weder in einen Chat noch ins Repository.
3. Klicke **Mit Google verbinden**. Wähle im Systembrowser dein Konto und prüfe Googles Freigabedialog. Eine Teilfreigabe reicht für die erlaubten Funktionen. Du kannst im James-Fenster abbrechen.
4. Über **Dienste prüfen** kontrollierst du die Verbindung. James erneuert den Zugriff und prüft je nach Auswahl Profilstatus, primären Kalender, Drive, Aufgabenlisten, Kontakte, Chat-Bereiche und Kurse. Die Abfragen verlangen möglichst wenige Felder. Diese Prüfung übermittelt keine Inhalte an ein KI-Modell. Für Schreibzugriffe, einzelne Chat-Nachrichten und Kursaufgaben zeigt sie nur den Freigabestatus. Die APIs einzelner Dateitypen und die Berechtigung für eine konkrete Datei werden erst bei deren Nutzung geprüft.
5. Für Schreibaktionen aktiviere zusätzlich **Erweitert → Datenschutz und Gedächtnis → In Google Workspace schreiben** und speichere. Jede einzelne Aktion braucht einen Bestätigungsklick. Bei einer Abfrage im Gespräch erhält der ausgewählte KI-Anbieter die bestätigten Ergebnisse.

## Welche Google-Dienste unterstützt James?

| Dienst | Funktionen | Benötigte APIs im Google-Projekt |
| --- | --- | --- |
| Gmail | Suche mit Absender, Betreff und Vorschau, optional Klartext-Mail an eine Adresse senden | Gmail API |
| Kalender und Meet | Nächste Termine im primären Kalender, neue Termine auf Wunsch mit Meet-Link und ohne Einladungen | Google Calendar API |
| Drive | Dateien suchen und Text lesen, einschließlich Docs, Slides und des ersten Tabellenblatts | Google Drive API |
| Docs, Sheets, Slides und Forms | Neue Dokumente mit Text, Tabellen mit Textzellen, Präsentationen mit einer Folie pro Zeile, unveröffentlichte Formulare mit Kurzantwortfragen. Bestehende Formulare auf Fragen prüfen | Jeweils Google Docs, Sheets, Slides oder Forms API. Für die Suche zusätzlich Drive API |
| Tasks | Offene Aufgaben der Standardliste und neue Aufgaben | Google Tasks API |
| Kontakte | Kontakte nach Name, E-Mail oder Nummer suchen | People API |
| Chat | Bereiche und aktuelle Nachrichten lesen | Google Chat API mit konfigurierter Chat-App |
| Classroom | Aktive Kurse und eigene Kursaufgaben lesen | Google Classroom API |

Meet-Links können nach dem Anlegen zeitversetzt erscheinen. Chat, Classroom und Meet hängen vom Kontotyp und den Richtlinien deiner Organisation ab. James verwaltet keine Workspace-Domain und erteilt keine Administratorrechte.

## Einmalig einen Desktop-Client einrichten

Wenn James schon einen Client mitbringt, genügt die Anmeldung. Für einen eigenen Client brauchst du Zugriff auf ein passendes Google-Cloud-Projekt.

1. Aktiviere die ausgewählten APIs in der [API-Bibliothek](https://console.cloud.google.com/apis/library) desselben Projekts.
2. Richte in der [Google Auth Platform](https://console.cloud.google.com/auth/overview) Branding, Zielgruppe und Datenzugriff ein. Im externen Testmodus muss dein Konto als Testnutzer zugelassen sein. Google kann die Testanmeldung nach sieben Tagen ablaufen lassen und für eine Veröffentlichung eine Verifizierung verlangen.
3. Erstelle unter [Clients](https://console.cloud.google.com/auth/clients) einen OAuth-Client vom Typ **Desktop-App**, lade die JSON herunter und wähle sie in James aus. Web-Clients und Dienstkonten funktionieren hier nicht.
4. Wenn bereits eine Sitzung besteht, kannst du unter **Google-Client wechseln und APIs einrichten** einen neuen Client auswählen. **Freigaben erneuern** übernimmt die Auswahl nach erfolgreicher Anmeldung. Prüfe bei einem Kontowechsel auch die [bisherigen Freigaben bei Google](https://myaccount.google.com/connections).

James liest nur Client-ID und Client-Secret ein. OAuth läuft mit PKCE und zufälligem Statuswert über die Loopback-Adresse des PCs. Die Client-Daten einer erfolgreichen Verbindung und das Refresh-Token speichert James mit Windows DPAPI für dein Windows-Konto. Zugriffstokens bleiben im Arbeitsspeicher. Beim Trennen löscht James die lokale Sitzung und versucht den Widerruf bei Google. Hast du die JSON selbst ausgewählt, brauchst du sie danach für die nächste Anmeldung erneut.

Für eigene Builds kann weiterhin `./scripts/setup-google.ps1 -ClientFile <Pfad-zur-JSON>` den Desktop-Client einbetten. Eingebettete Desktop-Client-Daten sind aus der App auslesbar. Persönliche Sitzungen gehören nie in einen Build.

## Wenn etwas fehlt

- **Freigabe fehlt** — wähle den Dienst aus, klicke **Freigaben erneuern** und bestätige ihn im Browser. Ältere James-Versionen haben einzelne Freigaben noch nicht vermerkt.
- **API aktivieren** — prüfe, ob die API im Projekt des verwendeten Clients freigeschaltet ist. Warte gegebenenfalls kurz auf die Aktivierung.
- **Zugriff verweigert** — prüfe die Testnutzerliste und Kontorichtlinien. Eine Organisation kann einen Dienst sperren. Du kannst die anderen Dienste weiterhin einzeln verbinden.
- **Status einer Schreibaktion unklar** — prüfe zuerst das Ziel in Google. Ein erneuter Versuch kann einen doppelten Eintrag erzeugen.

Weitere Informationen findest du unter [Google OAuth für Desktop-Apps](https://developers.google.com/identity/protocols/oauth2/native-app) und [OAuth-Berechtigungen](https://developers.google.com/identity/protocols/oauth2/scopes).
