# James einfach starten

Beim ersten Start erscheint „Willkommen bei James“ mit einer einzigen Frage: Wo soll James denken? Wähle **Auf diesem PC** oder **ChatGPT-Konto**. Darunter stehen die Links **mit API-Schlüssel** und **nur ausprobieren**. Das Mikrofon ist in der Einrichtung vorausgewählt. Die Standardstimme James lädt automatisch. Klicke auf **James starten**. Alles andere änderst du später unter Einstellungen.

## Kostenlos auf diesem PC

1. Wähle **Auf diesem PC**. James sucht selbst nach Ollama und LM Studio.
2. Ist noch keines installiert, klicke auf **Ollama herunterladen** und installiere Ollama.
3. Wechsle zurück zu James. James sucht dann automatisch weiter, startet Ollama und lädt das Modell Qwen3.5 4B (rund 3 GB, einmalig). Ein Balken zeigt, wie weit der Download ist.
4. Sobald das Modell da ist, klicke auf **James starten**. Deine Fragen bleiben auf dem PC.

Ohne installiertes Programm bleibt **James starten** gesperrt, damit die erste Frage nicht ins Leere geht. Zum Ausprobieren ohne Installation klicke auf **Erst nur ausprobieren**.

## Automatik: klein auf dem PC, stark in der Cloud

Das Modell auf deinem PC ist schnell und privat, aber für schwierige Aufgaben zu klein. Mit der Automatik beantwortet James leichte Fragen (Uhrzeit, Wetter, Timer, Notizen, kurze Fragen) weiter auf dem PC und gibt schwierige an einen starken Cloud-Anbieter: Programmieren, lange Texte, Analysen, Vergleiche, Übersetzungen, Zusammenfassungen. Kurze Rückfragen wie „mach weiter“ bleiben beim selben Anbieter. Über jeder Antwort steht, wer geantwortet hat.

1. Verbinde einmal einen Cloud-Anbieter: Wähle unter **Einstellungen → Allgemein → KI-Anbieter** zum Beispiel **ChatGPT-Konto** und melde dich an. Stell danach wieder **Ollama** ein.
2. Wähle unter **Automatik → Schwierige Fragen an** den Anbieter und klicke auf **Speichern**.

Die Entscheidung kostet keine Rechenzeit: James prüft nur den Text der Frage. Ist der Cloud-Anbieter nicht bereit (abgemeldet, kein Internet), antwortet das Modell auf dem PC. Was in die Cloud geht, läuft über dein Konto oder deinen API-Schlüssel. Autopilot und Money Engine nutzen mit eingeschalteter Automatik ebenfalls den Cloud-Anbieter.

## Verbrauch der lokalen KI

Wie viel das lokale Modell gerechnet hat, zeigt **Einstellungen → Verbrauch** mit Energie, Stromkosten, Tokens und Rechenzeit für heute, den Monat und insgesamt sowie den Werten der letzten Antwort.

Mit einer NVIDIA-Grafikkarte misst James die Energie selbst: Der Treiber zählt, wie viel Strom die Grafikkarte verbraucht, und James liest den Zähler vor und nach jeder Antwort. Prozessor und Rest des PCs sind darin nicht enthalten. Ohne NVIDIA-Grafikkarte schätzt James: Leistung beim Rechnen mal Rechenzeit. Trag dafür die Leistung ein oder wähle Laptop, Desktop-PC oder Gaming-PC. Gib deinen Strompreis ein und klicke auf **Speichern**. Mit **Zähler zurücksetzen** beginnst du von vorn.

## Wenn du ein ChatGPT-Konto hast

1. Öffne James und wähle die Karte **ChatGPT-Konto**.
2. Klicke auf **Mit ChatGPT verbinden**. Im Browser bei ChatGPT anmelden und die Nutzung des Plans für James erlauben.
3. Wechsle zurück zu James und klicke auf **James starten**.
4. Klicke auf den Mikro-Knopf und sprich deine Frage. Die Spracherkennung läuft auf deinem PC und lädt bei der ersten Aufnahme einmalig ihr Modell. Nach einer Sprechpause sendet James die Frage. Mit Escape verwirfst du die laufende Aufnahme.

Anmelden kann sich jedes ChatGPT-Konto. Damit James antworten kann, braucht es aber ein kostenpflichtiges ChatGPT-Abo, das OpenAI dafür freigibt (laut OpenAI Go, Plus, Pro oder Business). Mit einem kostenlosen Konto meldet James beim ersten Versuch, dass der Plan nicht berechtigt ist.

**Was es kostet:** Pro Frage zahlst du nichts extra. James verbraucht das Kontingent deines Abos, das du auch in ChatGPT und Codex nutzt. Ist das Limit erreicht, sagt James das und hört auf, bis ChatGPT es zurücksetzt. Den Stand siehst du in ChatGPT unter **Einstellungen → Nutzung**; dort kannst du James auch ein eigenes Limit geben. Geld kostet es nur, wenn du in ChatGPT selbst erlaubst, nach dem Limit Credits für Apps zu verwenden (standardmäßig aus). Ohne Internet funktioniert die Anmeldung nicht.

## Erst einmal ausprobieren

Wähle die Karte **Nur ausprobieren** und klicke auf **James starten**. Dafür brauchst du kein Konto. Die Demo zeigt die Oberfläche und einige vorbereitete Antworten; sie ist kein vollständiger KI-Assistent. Später kannst du über das Zahnrad oben rechts einen Anbieter verbinden.

## Eigene Lernkarten ausprobieren

1. Klicke links auf **Lernen → Eigene Karten erstellen**. Gib als Stapelnamen **Spanisch** ein.
2. Aktiviere **Mehrere Karten einfügen** und füge diese drei Zeilen ein.

   ```text
   hola;hallo
   gracias;danke
   la casa;das Haus
   ```

3. Klicke auf **3 Karten speichern**. Der neue Stapel ist jetzt unter **Üben** ausgewählt.
4. Starte das **Kartenquiz**. Damit kannst du dich testen, ohne den Lernplan zu ändern. Für geplante Wiederholungen klickst du auf die Anzahl der fälligen Karten.

[Weitere Lernoptionen und Tastenkürzel](README.md#lernen)
## Google Workspace verbinden

Tippe `/google` oder sage „Google verbinden“. Wähle die Dienste und melde dich im Browser an. Unter **Einstellungen → Verbindungen** kannst du auch eine eigene Desktop-Client-JSON auswählen. [Anleitung zu Google Workspace](docs/GOOGLE-WORKSPACE.md)

## Eine Karte aufs iPhone bringen

Tippe `/wallet` oder öffne **⋯ → Apple Wallet**. Fülle die Karte aus oder wähle bei einem angezeigten Google-Kalendertermin **Als Wallet-Pass**. Mit einem gültigen Apple-Passzertifikat kann James die Karte signieren. Scanne im selben privaten WLAN den QR-Code und tippe in Apple Wallet auf **Hinzufügen**. [Voraussetzungen und Anleitung](docs/APPLE-WALLET.md)

## Live mit James sprechen

Öffne **Sprachoptionen → James Live starten**, wenn dein Mikrofon aktiviert ist und dein OpenAI-API-Projekt Zugriff auf GPT-Live-1 hat. James antwortet mit Live-Audio. Du kannst beim Antworten dazwischenreden. **James Live beenden** oder **Escape** gibt das Mikrofon frei. Die Sitzung wird über dein API-Projekt abgerechnet.

Für Desktop-Aktionen wie die Auftragssuche und für Tool-Freigaben nutze weiterhin **Sprechen** oder das jeweilige Auftragsfenster. Live-Untertitel erscheinen im Fenster für die laufende Sitzung.

## James-Stimme einstellen

Voreingestellt ist **James · eigene deutsche Stimme, lokal (Standard)**. Nach dem einmaligen Download von rund 400 MB spricht James offline auf deinem PC. Eine andere Stimme wählst du unter **Einstellungen → Stimme**. **Stimme jetzt laden** holt sie vorab, mit **Stimme testen** hörst du sie an. Stell das Sprechtempo mit dem Regler ein und klicke auf **Speichern**.

## Bezahlte Aufträge finden

So geht's in drei Schritten:

1. **Auftrag aussuchen.** Sag **„Mach so viel Geld wie möglich in 20 min“** oder **„… in 2h“**. Du kannst auch im Fenster **Bezahlte Aufträge** auf **20 Min.**, **1 Std.** oder **2 Std.** klicken. James sucht offene GitHub-Aufträge mit Prämie, sofort und dann alle 15 Minuten. Jeder Treffer zeigt groß die Prämie.
2. **Mit James erledigen.** Klicke bei einem Treffer auf **Loslegen**. James erklärt in einfachen Worten, was zu tun ist und wie bezahlt wird, macht einen ersten Entwurf und sagt dir den nächsten Schritt. Die Arbeit einreichen musst du selbst. Gezahlt wird, wenn der Auftraggeber sie annimmt.
3. **Geld abholen.** Siehe unten.

**Quellen:** GitHub (Prämien mit „bounty“ oder Algoras „💎 Bounty“), **Opire** (weitere GitHub-Prämien mit genauem Betrag) und **Superteam Earn** (Wettbewerbe für Artikel, Threads, Videos und Entwicklung). Superteam-Treffer sind mit einem Schild markiert: Dort gewinnt nur der beste Beitrag, und gezahlt wird in Krypto-Stablecoins wie USDC an eine Solana-Wallet, die du selbst einrichtest. Diese Beiträge reichst du selbst ein; **Loslegen** hilft dir beim Entwurf.

Die Desktop-App braucht Internet und die Werkzeuge **Business** und **Web & Wetter**. **„Stoppe die Auftragssuche“** beendet die Suche. Ein Neustart behält die Endzeit.

Für eigene Angebote sag zum Beispiel **„Ich habe zwei Stunden. Layout bringt 100 Euro für 90 Minuten. Korrekturlesen bringt 60 Euro für 45 Minuten. Was passt?“** Das Formular dafür steht unter **Für Profis: Aufträge durchrechnen** und speichert deine Eingaben auf diesem Gerät.

## James lernt dazu

James merkt sich von selbst, was er bei dir gelernt hat, ähnlich wie Hermes Agent:

- Hat er eine Aufgabe mit mehreren Schritten gut gelöst, speichert er den Ablauf als **Fähigkeit** und nutzt ihn beim nächsten Mal. Findet er einen besseren Weg, verbessert er sie.
- Korrigierst du ihn („Nein, antworte kürzer“), merkt er sich das.
- Oben rechts erscheint dann kurz **„James hat dazugelernt“**.
- **„Was hast du gelernt?“** zeigt alle Fähigkeiten; mit dem X löschst du eine.
- **„Worüber haben wir letzte Woche wegen Urlaub geredet?“** durchsucht deine gespeicherten Gespräche.
- **Routinen:** „Sag mir jeden Morgen um 7 das Wetter“ oder „Werktags um 8 meine Termine“. James erledigt das dann allein zur Uhrzeit und meldet sich mit Benachrichtigung und Ansage. „Zeig meine Routinen“ listet sie.

Ausschalten kannst du das unter **Einstellungen → Datenschutz → Selbst dazulernen**.

## Autopilot: James arbeitet allein

Sag **„Autopilot 2h“** oder klick im Fenster **Bezahlte Aufträge** beim Autopiloten auf **20 Min.**, **1 Std.** oder **2 Std.** Dann kannst du weg, zum Beispiel joggen. James sucht bezahlte GitHub-Aufträge, nimmt nur kleine, die er sicher lösen kann, ändert die Dateien, prüft seine Lösung selbst und reicht sie als Pull Request unter deinem GitHub-Namen ein. Am Ende kommt eine Windows-Benachrichtigung, im Fenster stehen die Links.

Einmalig brauchst du:

1. **Eine starke KI:** ChatGPT-Konto oder einen API-Schlüssel. Die KI auf diesem PC ist dafür zu schwach.
2. **Einen GitHub-Schlüssel:** Klick beim Autopiloten auf **Schlüssel erstellen**, bestätige auf GitHub das Recht „public_repo“, kopier den Schlüssel und klick auf **Prüfen und speichern**.
3. **Für Algora-Prämien:** Verbinde dein GitHub-Konto einmal auf algora.io, damit die Prämie bei dir ankommt.

**James lernt, was Geld bringt:** Vor jedem Lauf prüft er, welche früheren Einreichungen angenommen, bezahlt oder abgelehnt wurden. Projekte, die angenommen oder bezahlt haben, nimmt er zuerst; Projekte, die zweimal abgelehnt und nie angenommen haben, lässt er weg. Auch die Art der Aufgabe (Doku, Fehler, Übersetzung …) merkt er sich und ist bei abgelehnten Arten strenger. Im Fenster steht das unter **Bewährt, wird bevorzugt**. James sucht Aufgaben mit allgemeinen Prämien und solche, die Algora mit „💎 Bounty“ markiert.

Grenzen zu deinem Schutz: höchstens 3 Einreichungen pro Lauf, nur Änderungen an höchstens 3 vorhandenen Dateien, keine Aufträge, an denen schon jemand arbeitet, und ein Hinweis auf KI-Hilfe in jedem Pull Request. Fremder Code läuft nie auf deinem PC; James liest und ändert alles über GitHub. Bezahlt wird, wenn das Projekt den Pull Request annimmt, oft erst nach Tagen. Mit **„Autopilot stoppen“** hörst du jederzeit auf.

## Money Engine: dein kleines Online-Geschäft

### Umzugskisten-Planer verkaufen

Öffne **Money Engine → Direktverkauf**. **Planer auf diesem PC öffnen** zeigt das fertige Produkt. Käufer können Kisten nummerieren, Räume und Inhalte durchsuchen, Etiketten drucken und ihre Daten sichern.

1. Richte im Dodo-Dashboard dein Verkäuferkonto und die Auszahlung ein. Der Kontoinhaber schließt dort die persönliche Verifizierung ab. [Dodo Payments](https://app.dodopayments.com)
2. Erstelle unter **Developer → API Keys** einen Live-Schlüssel für Produkte und Zahlungen. Füge ihn in James ein und klicke auf **Verkauf für 4,90 € aktivieren**.
3. James legt das Angebot an, lädt den Planer hoch und prüft den Download. Danach erscheint der wiederverwendbare Kauflink. Du kannst ihn teilen oder das Produkt in deinem Dodo-Storefront listen. [Storefront einrichten](https://docs.dodopayments.com/features/storefront)

Bei jedem Kauf verarbeitet Dodo die Zahlung und stellt die Datei bereit, auch bei ausgeschaltetem PC. Solange James läuft, prüft er stündlich das Angebot und zeigt die letzten zehn erfolgreichen Kaufzahlungen samt Erstattungsstatus. Guthaben und Auszahlungstermine stehen in deinem Dodo-Konto. Ob und wann jemand kauft, hängt von der Nachfrage und der Sichtbarkeit des Angebots ab.

### Weitere Produktideen entwickeln

Mit der KI auf deinem PC (Ollama) dauert ein Zyklus rund anderthalb Minuten. James legt dafür in Ollama einmalig die Variante „…-james“ deines Modells mit 16.384 Tokens Kontext an; sie nutzt dieselben Modelldateien, es wird nichts neu geladen.

Klick links auf das **Geldbörsen-Symbol** oder sag **„Money Engine“**. Mit **Zyklus starten** arbeitet James die Pipeline ab, einen Schritt je Modul:

1. **Opportunity Scanner** sucht im Web Nischen für digitale Produkte, die James komplett selbst erstellen kann (Leitfäden, Tabellen-Vorlagen, druckbare Checklisten, kleine HTML-Werkzeuge).
2. **Market Research** prüft Nachfrage und Konkurrenz mit Quellen und verwirft schwache Ideen. Ohne Beleg gibt es kein „weiter“.
3. **Product Creator** erstellt das Produkt im Ordner **Produktordner** und lässt es von der Qualitätsprüfung streng prüfen; bei Mängeln überarbeitet er es einmal.
4. **Sales Manager** schreibt den Verkaufstext mit **Preisvorschlag** und fragt dich: **Veröffentlichen freigeben** oder **Ablehnen**.
5. Nach deinem Ja kannst du den Entwurf auf Etsy hochladen und die Verkaufsadresse eintragen. Einnahmen und Ausgaben für diese Produkte erfasst du direkt in James.

**Jeden Tag selbst arbeiten** lässt James täglich einen Zyklus laufen. **Kundenfrage beantworten** entwirft eine Antwort, die du prüfst und selbst sendest. Bericht und Protokoll stehen unten im Dashboard. Die Marktanalyse und die Begründung für digitale Produkte stehen in `docs/MONEY-ENGINE.md`.

Das Verkäuferkonto, die Annahme der Vertragsbedingungen und das Auszahlungskonto richtet die zuständige kontoführende Person beim Anbieter ein.

## Wo ist mein Geld?

Sag **„Wo ist mein Geld?“** oder **„Wie komme ich zu meinem Geld?“**. James fragt bei GitHub nach, wie weit jeder eingereichte Auftrag ist, und zeigt es im Fenster **Bezahlte Aufträge**:

- **Eingereicht:** Das Projekt hat deinen Pull Request noch nicht geprüft.
- **Angenommen:** Das Projekt hat ihn übernommen. Jetzt zahlt Algora die Prämie.
- **Bezahlt:** Algora meldet die Auszahlung an dich. Klick auf **Geld bei Algora abholen** und überweise es auf dein Bankkonto.
- **Abgelehnt:** Für diesen Auftrag gibt es kein Geld.

Unter **So kommst du zu deinem Geld** steht der ganze Weg als Liste mit Haken. Einen Schritt kann James nicht für dich erledigen: Auf algora.io meldest du dich selbst mit GitHub an und richtest die Auszahlung aufs Bankkonto ein (über Stripe). Ohne das kommt keine Prämie bei dir an.

## Kasse und mehr KI-Leistung aus Einnahmen

Im Autopilot-Feld zeigt die **Kasse**, was reinkam (bezahlte Prämien, automatisch eingetragen), was die KI geschätzt gekostet hat (Zeichen ÷ 4 = Tokens × dein Preis je Million Tokens; beim ChatGPT-Plan im Plan enthalten) und was im **Topf für neue Läufe** liegt: dein gewählter Anteil der Einnahmen minus KI-Kosten.

Schaltest du **Mehr KI-Leistung aus Einnahmen** ein, startet James selbst einen 2-Stunden-Lauf, sobald Geld im Topf ist, höchstens einmal am Tag. Alle 6 Stunden prüft er im Hintergrund, ob neue Prämien bezahlt wurden. James gibt dabei nie selbst Geld aus: Der Topf entscheidet nur, ob er weiterarbeitet. Die KI bezahlst du wie bisher bei deinem Anbieter.

## Geld auszahlen

Sag **„Wie kann ich mein Geld auszahlen?“** oder öffne **Bezahlte Aufträge → Geld abholen**. Für Produktverkäufe findest du die Links auch unter **Money Engine → Erfasste Finanzen → Wie bekomme ich mein Geld?** Wähle die Plattform, über die der Kunde bezahlt hat.

- Bei **Dodo Payments** zeigt dein Verkäuferkonto Kaufzahlungen, verfügbares Guthaben und Auszahlungen für den Direktverkauf. [Dodo-Dashboard](https://app.dodopayments.com)
- Bei **Etsy** siehst du im **Shop-Manager → Finanzen → Zahlkonto**, welcher Betrag zur Überweisung bereitsteht. [Etsy-Zahlkonto](https://www.etsy.com/your/account/payments)
- **Algora-Prämie**. Öffne deine Transaktionen, prüfe die Gutschrift und richte bei Bedarf dein Auszahlungskonto ein. [Algora-Transaktionen](https://algora.io/user/transactions)
- **PayPal-Guthaben**. Öffne die Wallet und wähle „Geld abbuchen“. Prüfe Betrag und Zielkonto bei PayPal. [PayPal-Anleitung](https://www.paypal.com/at/cshelp/article/wie-kann-ich-von-meinem-paypal-konto-geld-abbuchen-help394)
- **Eigenes Stripe-Konto**. Prüfe im Dashboard verfügbare Beträge, Auszahlungsplan und Status. Ob eine manuelle Auszahlung möglich ist, hängt von deinem Konto ab. [Stripe-Auszahlungen](https://docs.stripe.com/payouts)

### Stripe mit James verbinden

Dann zeigt James im Fenster **Geld auszahlen** dein Stripe-Guthaben (verfügbar und ausstehend), die nächste Auszahlung, die letzten Zahlungen und Auszahlungen. Du kannst auch fragen: **„Wie viel Geld liegt bei Stripe?“**

1. Öffne bei Stripe **Entwickler → API-Schlüssel** und klicke auf **Eingeschränkten Schlüssel erstellen**.
2. Setze **Balance**, **Charges** und **Payouts** auf **Lesen**, alles andere auf **Keine**. Speichern.
3. Kopiere den Schlüssel (er beginnt mit `rk_live_`), füge ihn unter **Geld auszahlen → Stripe verbinden** ein und klicke auf **Prüfen und verbinden**.

James nimmt absichtlich nur so einen Leseschlüssel (oder einen Testschlüssel). Den vollen Geheimschlüssel `sk_live_` lehnt er ab, denn damit ließe sich Geld bewegen. Mit **Trennen** löscht James den Schlüssel wieder.

Das Zeitbudget endet mit der Suche. Wann Geld auf deinem Konto ankommt, richtet sich nach Lieferung, Abnahme und Zahlungsdienst.

## Falls die Anmeldung nicht klappt

- Prüfe, ob du im Browser die Anmeldung und die Freigabe für die Plannutzung abgeschlossen hast. Kehre danach zu James zurück.
- Steht dort „Verbunden“, aber es erscheint ein Fehler zur Modellliste? Klicke auf **Verbindung erneut prüfen**.
- Möchtest du stattdessen einen API-Schlüssel nutzen, wähle die Karte **API-Schlüssel** und darunter den Anbieter. James führt dich zur Schlüsselseite und prüft den eingefügten Schlüssel. Je nach Anbieter kann API-Nutzung Geld kosten und eigenes Guthaben oder eine Abrechnung benötigen.
- **Sprache ohne Schlüssel** funktioniert mit der Erkennung **Auf diesem PC** und einer lokalen Vorlesestimme. Für die OpenAI-Spracherkennung und James Live brauchst du einen OpenAI-API-Schlüssel.

Name, Stadt, Sprache und weitere Funktionen kannst du später über das Zahnrad oben rechts einstellen.
