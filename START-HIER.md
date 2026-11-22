# James einfach starten

Beim ersten Start erscheint „Willkommen bei James“ mit vier Karten: **Auf diesem PC**, **ChatGPT-Konto**, **API-Schlüssel** und **Nur ausprobieren**. Wähle eine Karte und klicke auf **James starten**. Die Stimme kannst du über **Stimme einrichten** gleich oder später unter Einstellungen anpassen.

## Kostenlos auf diesem PC

1. Wähle **Auf diesem PC**. James sucht selbst nach Ollama und LM Studio.
2. Ist noch keines installiert, klicke auf **Ollama herunterladen** und installiere Ollama.
3. Wechsle zurück zu James. James sucht dann automatisch weiter, startet Ollama und lädt das Modell Qwen3.5 4B (rund 3 GB, einmalig). Ein Balken zeigt, wie weit der Download ist.
4. Sobald das Modell da ist, klicke auf **James starten**. Deine Fragen bleiben auf dem PC.

Ohne installiertes Programm bleibt **James starten** gesperrt, damit die erste Frage nicht ins Leere geht. Zum Ausprobieren ohne Installation wähle **Nur ausprobieren**.

## Verbrauch der lokalen KI

Unten in der Seitenleiste zeigt James, wie viel das lokale Modell heute gerechnet hat. Ein Klick darauf öffnet **Einstellungen → Verbrauch** mit Energie, Stromkosten, Tokens und Rechenzeit für heute, den Monat und insgesamt sowie den Werten der letzten Antwort.

Mit einer NVIDIA-Grafikkarte misst James die Energie selbst: Der Treiber zählt, wie viel Strom die Grafikkarte verbraucht, und James liest den Zähler vor und nach jeder Antwort. Prozessor und Rest des PCs sind darin nicht enthalten. Ohne NVIDIA-Grafikkarte schätzt James: Leistung beim Rechnen mal Rechenzeit. Trag dafür die Leistung ein oder wähle Laptop, Desktop-PC oder Gaming-PC. Gib deinen Strompreis ein und klicke auf **Speichern**. Mit **Zähler zurücksetzen** beginnst du von vorn.

## Wenn du ein ChatGPT-Konto hast

1. Öffne James und wähle die Karte **ChatGPT-Konto**.
2. Klicke auf **Mit ChatGPT verbinden**. Im Browser bei ChatGPT anmelden und die Nutzung des Plans für James erlauben.
3. Wechsle zurück zu James. Nach der Anmeldung führt dich die Einrichtung zur Spracheingabe.
4. Aktiviere unter **Einstellungen → Stimme** das Mikrofon. Für die Erkennung ohne API-Schlüssel wähle **Auf diesem PC**. Über **Erkennung jetzt laden** kannst du das Modell vor der ersten Aufnahme herunterladen. Speichere die Einstellungen, klicke auf die Kugel und sprich deine Frage. Nach einer Sprechpause sendet James die Frage. Mit Escape verwirfst du die laufende Aufnahme.

Für die ChatGPT-Anmeldung genügt dein Konto. Die Anmeldung funktioniert mit einem für diese Funktion berechtigten ChatGPT-Plan, zum Beispiel einem berechtigten Plus- oder Pro-Konto. Ob dein Konto und dein Nutzungslimit dafür freigeschaltet sind, entscheidet OpenAI bei der Anmeldung. Ohne Internet funktioniert die Anmeldung nicht.

## Erst einmal ausprobieren

Wähle die Karte **Nur ausprobieren** und klicke auf **James starten**. Dafür brauchst du kein Konto. Die Demo zeigt die Oberfläche und einige vorbereitete Antworten; sie ist kein vollständiger KI-Assistent. Später kannst du über das Zahnrad oben rechts einen Anbieter verbinden.

## Live mit James sprechen

Öffne **Sprachoptionen → James Live starten**, wenn dein Mikrofon aktiviert ist und dein OpenAI-API-Projekt Zugriff auf GPT-Live-1 hat. James antwortet mit Live-Audio. Du kannst beim Antworten dazwischenreden. **James Live beenden** oder **Escape** gibt das Mikrofon frei. Die Sitzung wird über dein API-Projekt abgerechnet.

Für Desktop-Aktionen wie die Auftragssuche und für Tool-Freigaben nutze weiterhin **Sprechen** oder das jeweilige Auftragsfenster. Live-Untertitel erscheinen im Fenster für die laufende Sitzung.

## James-Stimme einstellen

Voreingestellt ist **Martin · lokal, natürlich**. James lädt die Stimme beim ersten Start selbst herunter; sie spricht offline auf deinem PC. Eine andere Stimme wählst du unter **Einstellungen → Stimme**. **Stimme jetzt laden** holt sie vorab, mit **Stimme testen** hörst du sie an. Stell das Sprechtempo mit dem Regler ein und klicke auf **Speichern**.

## Bezahlte Aufträge finden

Sag **„Hol in 2h so viel Geld wie möglich ran.“** James sucht sofort und anschließend alle 15 Minuten nach offenen GitHub-Aufträgen mit ausgeschriebener Prämie. Unter **Bezahlte Aufträge** sind zwei Stunden voreingestellt. Dort kannst du die Dauer auch ändern. Die Desktop-App braucht dafür Internetzugriff und die aktivierten Werkzeuge **Business** und **Web & Wetter**. Sie kann während der Suche im Infobereich bleiben.

Mit **„Status der Auftragssuche“** siehst du die bisherigen Ergebnisse. Der Zwei-Stunden-Befehl sowie die Status- und Stoppbefehle in dieser Anleitung werden direkt verarbeitet, ohne das Sprachmodell für die Antwort aufzurufen. **„Stoppe die Auftragssuche“** beendet den Lauf vorzeitig. Ein Neustart von James übernimmt die ursprüngliche Endzeit. Über **Anfrage entwerfen** kannst du mit einem verbundenen KI-Modell eine Ausschreibung lesen und einen Text im Chat vorbereiten. Ob und wann du die Prämie erhältst, hängt von Annahme, Lieferung und Bezahlung ab.

Für eigene Angebote kannst du etwa sagen **„Ich habe zwei Stunden. Layout bringt 100 Euro für 90 Minuten bei 10 Euro Kosten. Korrekturlesen bringt 60 Euro für 45 Minuten ohne Kosten. Welche Aufträge passen zusammen?“** James vergleicht bis zu 16 unabhängige Angebote in derselben Währung und zeigt die Auswahl mit dem höchsten möglichen Überschuss vor Steuern.

Unter **Aufträge vergleichen** kannst du die Ausschreibung auch direkt auswählen oder einen eigenen Auftrag hinzufügen. Prüfe die angebotene Währung und gib Vergütung, Kosten und Aufwand an. Während der Suche rechnet James mit der verbleibenden Zeit. Der Vergleich läuft lokal und funktioniert in der Desktop-App auch ohne KI-Konto. Mit einem verbundenen Modell kannst du über **Arbeitsentwurf erstellen** einen ersten Entwurf für einen Treffer ausarbeiten. Einreichen und Abnahme erfolgen mit dem Auftraggeber.

James speichert deine Eingaben im Auftragsvergleich automatisch auf diesem Gerät, auch wenn noch Beträge fehlen. Öffne nach einem Neustart **Bezahlte Aufträge → Aufträge vergleichen**. Sobald du eine weitere Recherche startest, findest du frühere Eingaben unter **Gespeicherte Vergleiche**. Der Link zur ursprünglichen Ausschreibung bleibt dort erhalten.

## Geld auszahlen

Sag **„Wie kann ich mein Geld auszahlen?“** oder öffne **Bezahlte Aufträge → Geld auszahlen**. Wähle den Anbieter, der deinen Auftrag tatsächlich vergütet hat. Bei einer anderen Plattform findest du den Zahlungsweg in der Ausschreibung oder beim Auftraggeber.

- **Algora-Prämie**. Öffne deine Transaktionen, prüfe die Gutschrift und richte bei Bedarf dein Auszahlungskonto ein. [Algora-Transaktionen](https://algora.io/user/transactions)
- **PayPal-Guthaben**. Öffne die Wallet und wähle „Geld abbuchen“. Prüfe Betrag und Zielkonto bei PayPal. [PayPal-Anleitung](https://www.paypal.com/at/cshelp/article/wie-kann-ich-von-meinem-paypal-konto-geld-abbuchen-help394)
- **Eigenes Stripe-Konto**. Prüfe im Dashboard verfügbare Beträge, Auszahlungsplan und Status. Ob eine manuelle Auszahlung möglich ist, hängt von deinem Konto ab. [Stripe-Auszahlungen](https://docs.stripe.com/payouts)

Das Zeitbudget endet mit der Suche. Wann Geld auf deinem Konto ankommt, richtet sich nach Lieferung, Abnahme und Zahlungsdienst.

## Falls die Anmeldung nicht klappt

- Prüfe, ob du im Browser die Anmeldung und die Freigabe für die Plannutzung abgeschlossen hast. Kehre danach zu James zurück.
- Steht dort „Verbunden“, aber es erscheint ein Fehler zur Modellliste? Klicke auf **Verbindung erneut prüfen**.
- Möchtest du stattdessen einen API-Schlüssel nutzen, wähle die Karte **API-Schlüssel** und darunter den Anbieter. James führt dich zur Schlüsselseite und prüft den eingefügten Schlüssel. Je nach Anbieter kann API-Nutzung Geld kosten und eigenes Guthaben oder eine Abrechnung benötigen.
- **Sprache ohne Schlüssel** funktioniert mit der Erkennung **Auf diesem PC** und einer lokalen Vorlesestimme. Für die OpenAI-Spracherkennung und James Live brauchst du einen OpenAI-API-Schlüssel.

Name, Stadt, Sprache und weitere Funktionen kannst du später über das Zahnrad oben rechts einstellen.
