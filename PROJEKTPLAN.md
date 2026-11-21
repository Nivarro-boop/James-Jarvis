# Projektplan für James

James soll auf Windows einen gesprochenen Auftrag bis zu einem überprüfbaren Ergebnis begleiten. Beim Zwei-Stunden-Auftrag sind das eine Recherche mit Endzeit, ein Auftragsvergleich mit realistischen Eingaben, ein Arbeitsentwurf und der Weg zum Konto, auf dem eine Zahlung tatsächlich eingegangen ist.

## Aufbau und Prioritäten

| Bereich | Heutiger Ablauf | Nächster Entwicklungsschritt und Abnahmekriterium |
| --- | --- | --- |
| Windows-App und Einstieg | Tauri startet das React-Fenster, Tray und Hotkey. Einstellungen führen durch Demo und Anbieterwahl. | Auf einem frischen Windows-Profil Installation, Neustart, Tray und ersten Auftrag zusammen prüfen. |
| Chat und KI-Anbieter | Der Rust-Agent vermittelt zwischen Modell, Werkzeugen und Freigaben. Gespräch und Aktivitäten erscheinen im Chat. | Dieselbe Folge aus Suche, Rückfrage, Stopp und Auszahlung mit jedem konfigurierten Modell prüfen. Bei einem Anbieterfehler muss erkennbar bleiben, welche Aktion bereits lief. |
| Sprache | Mikrofon, Transkription, Wake-Word und Vorlesen teilen sich den Chatablauf. | Den Zwei-Stunden-Befehl mit einem echten Windows-Mikrofon durchspielen. Abbrechen vor dem Senden darf keinen Auftrag starten. |
| Recherche und Auftragsplanung | SQLite bewahrt Endzeit und Treffer. Der Auftragsvergleich speichert ausgewählte Ausschreibungen, Quellen und Formulareingaben je Recherche im lokalen WebView-Speicher. | Im installierten Windows-Build eine zweite Recherche starten und nach einem Neustart beide Vergleiche samt Quellen wieder öffnen. |
| Arbeit und Auszahlung | James erstellt auf Wunsch einen Arbeitsentwurf. Algora, PayPal und Stripe verwalten das zugehörige Guthaben jeweils im eigenen Konto. | Mit einem eigenen berechtigten Testkonto den Weg nach der Anmeldung prüfen. Ein späterer Statusimport braucht eine Anbieterreferenz, Währung, Betrag und den Originalstatus der Zahlung. |
| Weitere Werkzeuge und Daten | Web, Wetter, lokale Aufgaben, Notizen, Gedächtnis und Google-Dienste verwenden gemeinsame Werkzeugberechtigungen. Lokale Daten liegen in SQLite, Zugangsdaten im geschützten Windows-Speicher. | Bei jeder neuen Integration Rechteentzug, Verbindungsabbruch und Wiederaufnahme testen. Google-Anmeldung und Widerruf mit einem dafür eingerichteten Konto prüfen. |
| Qualität und Auslieferung | Node-Tests, Rust-Tests und ein Windows-Build prüfen Oberfläche, Werkzeuge und Paketierung. | Vor einem Release den gebauten Installer auf einem sauberen Profil prüfen, danach Signierung und Veröffentlichung gemäß SIGNIERUNG.md durchführen. |

## Umsetzung in diesem Stand

1. **Suchen.** „Hol in 2h so viel Geld wie möglich ran“ startet auch im Desktop-Demomodus eine zeitlich begrenzte Recherche. Als Prämie markierte Beträge haben Vorrang vor sonstigen Preisen im Titel. Zurückgezogene Ausschreibungen werden anhand ihrer Kennzeichnung gefiltert.
2. **Entscheiden.** Unter „Aufträge vergleichen“ lassen sich Treffer und eigene Angebote kombinieren. Das gleiche Rust-Werkzeug berechnet für Chat und Formular den höchsten möglichen Überschuss. Während der Suche ist die Restzeit zum Zeitpunkt der Berechnung maßgeblich.
3. **Bearbeiten.** Mit einem KI-Anbieter kann der Nutzer für einen Treffer eine Anfrage oder einen ersten Arbeitsentwurf erstellen lassen. Quelle, Lieferumfang und offene Fragen bleiben prüfbar.
4. **Auszahlen.** Der Chatbefehl und das Auftragsfenster führen zur Anbieterwahl. Kontostand, Auszahlungskonto und Transaktionsstatus werden beim Zahlungsdienst verwaltet.
5. **Startansicht entlasten.** Der Wetterglobus und seine Kartendaten werden erst geladen, wenn ein Wetterpanel sie braucht.

## Prüfbeispiel

Bei 120 Minuten und drei unabhängigen Angeboten mit 90, 65 und 55 Minuten Aufwand sowie 100, 70 und 60 Euro Vergütung ohne Kosten muss der Vergleich die letzten beiden auswählen. Ihr gemeinsamer Überschuss beträgt 130 Euro. Nach zehn Minuten verstrichener Suchzeit passen diese beiden zusammen nicht mehr. Ein Klick auf „Geld auszahlen“ muss weiterhin zur Anbieterwahl führen, auch wenn bisher kein Treffer vorliegt.
