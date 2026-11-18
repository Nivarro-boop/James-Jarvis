# Jarvis

Ein Windows-Desktop-Assistent mit Tauri, React und Rust. Die Anbieter, Google-Anbindung und Desktop-Funktionen benötigen einen erfolgreichen lokalen Windows-Build und eigene Konten beziehungsweise Zugangsdaten.

## Start und Entwicklung

Voraussetzungen sind Node.js, Rust, die Windows-Buildwerkzeuge und WebView2. Danach im Projektverzeichnis:

```powershell
npm ci
npm run test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri dev
```

`npm run dev` zeigt eine Browser-Demo mit simulierten Antworten; sie ist keine Verbindung zum Rust-Kern. Die Demo reagiert unter anderem auf „Wetter“, „Notizen“, „Aufgaben“ und einfache Rechnungen wie „12 * 3,5“ (Panels), „Link öffnen“ (Freigabedialog) und „lange Antwort“ (zum Ausprobieren von „Stopp“); Antworten erscheinen Wort für Wort. Die Desktop-App wird mit `npm run tauri dev` gestartet. Wenn die Windows-Anwendungssteuerung die von Cargo erzeugten Buildprogramme blockiert (Fehler 4551), kann der Build auf diesem Rechner nicht fertiggestellt werden. Die vorhandene GitHub-Actions-Konfiguration führt die Windows-Builds und Tests ebenfalls aus.

## Einrichtung

- Eine kurze Anleitung für den ersten Start steht in [START-HIER.md](START-HIER.md).
- **ChatGPT:** „Mit ChatGPT verbinden“ öffnet den offiziellen Anmeldeablauf im Systembrowser. Nach der Freigabe lädt Jarvis die kontospezifische Modellliste, wählt automatisch ein Modell und kann sofort gestartet werden. Die Plannutzung setzt ein berechtigtes Konto und die Zustimmung zur angefragten Nutzung voraus; ein ChatGPT-Login ersetzt keinen API-Schlüssel für Audio.
- **OpenAI, Anthropic, Gemini:** Über „Anderen Anbieter mit API-Schlüssel verwenden“ einen Anbieter wählen. Jarvis verlinkt zu dessen Schlüsselseite und prüft den eingefügten Schlüssel vor dem Speichern über einen Abruf der Modellliste. Eingeschränkte Schlüssel benötigen Zugriff auf diesen Abruf. Der Test garantiert weder Guthaben noch Zugriff auf das gewählte Modell; beides zeigt erst eine Anfrage. API-Nutzung und Abrechnung hängen vom Konto ab.
- **Google:** Im Google-Cloud-Projekt Gmail API und Calendar API aktivieren, OAuth-Zustimmungsbildschirm konfigurieren und einen OAuth-Client vom Typ „Desktop-App“ anlegen. Der Entwickler importiert die Desktop-Client-Datei vor dem Build mit `./scripts/setup-google.ps1 -ClientFile <Pfad-zur-JSON>`. Jarvis bettet den Desktop-Client in die App ein. Die Client-Daten sind aus dem ausgelieferten Programm auslesbar. Nutzer klicken unter Einstellungen → Dienste auf „Mit Google verbinden“ und erlauben den Zugriff im Browser. Bei einem Google-Projekt im Testmodus muss das gewünschte Konto gegebenenfalls als Testnutzer eingetragen sein. Google kann bei den angefragten Gmail-Berechtigungen eine Verifizierung verlangen.
- **Sprache:** Mikrofon in den Einstellungen aktivieren, danach im Hauptfenster eine Aufnahme starten und bei Bedarf manuell beenden. Für die Transkription ist ein OpenAI-API-Schlüssel nötig. Die Aufnahme wird an OpenAI übertragen. `whisper-1` ist laut OpenAI bis zum 26. Februar 2027 verfügbar; `gpt-transcribe` ist die voreingestellte Alternative. Eine lokale Offline-Whisper-Erkennung ist noch nicht eingebunden.
- **Vorlesestimme:** Unter Einstellungen → Sprache wählst du Frau, Mann oder Automatisch. Die kostenlose Systemstimme nutzt die beste deutsche Stimme, die Windows anbietet (natürliche Stimmen mit ★ zuerst); gibt es keine Stimme des gewünschten Geschlechts, wird die Tonlage angepasst. Abkürzungen, Einheiten, Uhrzeiten und Beträge werden vor dem Vorlesen ausgeschrieben („z. B.“ → „zum Beispiel“, „7 °C“ → „7 Grad Celsius“). Deutlich natürlicher klingt die kostenlose Neural-Stimme **Piper** (Sprachausgabe → „Neural-Stimme Piper“): Sie rechnet als WebAssembly komplett auf dem Rechner, kein Text wird übertragen. Einmalig lädt „Stimme herunterladen“ das Stimmmodell (rund 60 MB) von Hugging Face; es bleibt im Speicher der App und lässt sich dort wieder löschen. Mann = Thorsten (mittlere Qualität), Frau = Kerstin (bei Piper nur einfache Qualität verfügbar). Ist Vorlesen aktiv, lädt Jarvis das Modell schon beim Start in den Speicher; sonst braucht der erste Satz ein paar Sekunden. Danach deutlich unter einer Sekunde je Satz. Die nötigen WASM-Dateien (rund 33 MB) liefert die App selbst aus; `npm run voice-assets` kopiert die Aussprachedaten aus `node_modules` nach `public/voice`. Wahlweise liest die OpenAI-Stimme (`gpt-4o-mini-tts`, Standard Marin bzw. Cedar): Die Antworttexte gehen dafür an OpenAI, das kostet API-Guthaben und braucht den OpenAI-Schlüssel. OpenAI stellt dieses Modell am 6. Januar 2027 ein. Scheitert es, springt die Systemstimme ein.
- **Wake-Word:** Optional in den Einstellungen freischalten und anschließend im Hauptfenster ausdrücklich starten. Während der Modus aktiv ist, wird jeder Audioabschnitt, in dem etwas zu hören ist, zur Transkription an OpenAI gesendet; das kann Kosten verursachen. Stille Abschnitte bleiben auf dem Gerät. Liefert der Pegelmesser keine Werte, werden wie bisher alle Abschnitte gesendet. Das Wake-Word ist „Jarvis“. Der Modus pausiert während einer Antwort, stoppt beim Verbergen des Fensters und kann jederzeit beendet werden.
- **Desktop:** Das Schließen des Fensters blendet es in den Infobereich aus. Das Tray-Menü bietet Öffnen und Beenden. Der Hotkey und der optionale Autostart sind einstellbar. Acrylic hängt von Windows und den Systemeinstellungen ab.

API-Schlüssel und OAuth-Tokens werden über Windows DPAPI für das Windows-Benutzerkonto geschützt gespeichert. Die Google-Verbindung fordert Zugriff auf Gmail-Lesen und -Senden sowie Kalendertermine an. Abgerufene Nachrichten und Termine werden zur Beantwortung an den jeweils ausgewählten KI-Anbieter weitergegeben. Beim Trennen wird ein Widerruf versucht und die lokale Sitzung entfernt.

## Werkzeuge und Grenzen

Uhr, Wetter (Open-Meteo), Taschenrechner, Notizen, Aufgaben, einfache Einnahmen, PC-Status und eine Wikipedia-Suche mit Artikel-Einleitungen sind verfügbar. Eine allgemeine Websuche und YouTube-Music-Suche öffnen den Browser; deren Ergebnisse werden nicht automatisch ausgelesen. Das Öffnen erlaubter Windows-Systemprogramme und von Links benötigt eine Bestätigung. Google-Abrufe und -Mailversand, Terminerstellung und Einnahmeerfassung benötigen ebenfalls eine Bestätigung, die die geplanten Angaben zeigt. Die Kalenderfunktion verwaltet aktuell den primären Kalender und erstellt Termine ohne Einladungen; Gmail liefert für Suchergebnisse Metadaten und Vorschauen. Windows-Medientasten können Wiedergabe/Pause, Titelwechsel und Stopp auslösen; der Playerzustand wird dabei nicht ausgelesen. Ein allgemeiner Computer-Control-Agent ist noch nicht implementiert.

Gespräche werden lokal gespeichert: 🕘 in der Titelleiste (Strg+H) zeigt die letzten bis zu 200 Gespräche zum Öffnen oder Löschen. Gespeichert werden die Fragen und die fertigen Antworten, keine Werkzeugdaten; ein geöffnetes Gespräch geht mit diesen Zeilen weiter und sendet sie an den dann gewählten KI-Anbieter. „Neues Gespräch“ beginnt einen neuen Eintrag. Das Speichern lässt sich unter Einstellungen → Sicherheit abschalten. Notizen, Aufgaben, Einnahmen, Gedächtnis und Gespräche liegen unverschlüsselt in der lokalen SQLite-Datenbank.

### Hintergrund-Web und Google-Dienste

- **Websuche im Hintergrund:** `web_search` durchsucht DuckDuckGo und zeigt Treffer als Panel, ohne den Browser zu öffnen. `read_webpage` liest den Text einer Seite (nur https, öffentliche Server, bis 2 MB; Weiterleitungen werden einzeln geprüft) – jedes Lesen braucht eine Freigabe, weil die Adresse Daten tragen kann. Der Seiteninhalt gilt für das Modell als Daten, nicht als Anweisung. Adressen im eigenen Netz (localhost, 192.168.x.x, Router, Cloud-Metadaten) werden abgelehnt; ein Server, der seinen Namen zwischen Prüfung und Abruf umbiegt, ließe sich damit nicht vollständig aussperren. DuckDuckGo kann die Suche zeitweise sperren; dann meldet Jarvis das und weicht auf Wikipedia aus. `open_web_search` und `open_link` öffnen weiter den sichtbaren Browser, nur auf Wunsch.
- **Google Drive und Docs:** `drive_search` und `drive_read` suchen Dateien und lesen Docs, Folien, Tabellen (erstes Blatt als CSV) und Textdateien (bis 20.000 Zeichen).
- **Google Aufgaben und Kontakte:** `tasks_list`, `tasks_add` (braucht die Schreibfreigabe) und `contacts_search`.
- **Verbindung:** Die Google-Anmeldung fragt jetzt zusätzlich Drive (nur lesen), Aufgaben und Kontakte (nur lesen) an. Bereits verbundene Konten müssen einmal getrennt und neu verbunden werden; bis dahin melden die neuen Werkzeuge „Berechtigung nicht erteilt“. Im Google-Projekt müssen die Drive-, Tasks- und People-API aktiviert sein. Im Testmodus des Zustimmungsbildschirms ist keine Verifizierung nötig.
- **Apple:** Apple-Dienste (iCloud, Kalender, Erinnerungen) sind nicht angebunden. Auf Windows gibt es keine Apple-Schnittstelle; iCloud ließe sich nur über CalDAV mit einem App-spezifischen Passwort einbinden.

### Gedächtnis

Jarvis merkt sich dauerhaft kurze Fakten über dich (Vorlieben, Projekte, Personen, Arbeitsweise) – nach dem Vorbild der Gedächtnis-Dateien des Hermes Agent. Sag „Merk dir, dass …“ oder nenne etwas Dauerhaftes; Jarvis schlägt das Speichern vor und du bestätigst jeden Eintrag. Die Einträge (höchstens 150, je 400 Zeichen) liegen in der lokalen SQLite-Datenbank und stehen in jedem Gespräch im Systemprompt, gehen also mit jeder Anfrage an den gewählten KI-Anbieter. Unter Einstellungen → Sicherheit siehst und löschst du alle Einträge; dort lässt sich das Gedächtnis auch ganz abschalten. Jarvis soll keine Passwörter oder Inhalte aus Webseiten und Mails speichern; die Freigabe zeigt dir vorher den genauen Text.

### Antworten, Stopp und Gesprächsverlauf

- **Stopp:** Während Jarvis nachdenkt, ersetzt „Stopp“ die Schaltfläche „Senden“. Ein wartender Modellaufruf endet sofort, offene Freigaben gelten als abgelehnt. Ein Werkzeug, das bereits läuft, wird nicht unterbrochen; sein Ergebnis bleibt im Verlauf, damit der Status einer Aktion bekannt ist.
- **Schnellstart und Bedienung:** Im Einrichtungsdialog startet „Demo ausprobieren“ ohne weitere Schritte. Im leeren Hauptfenster senden Vorschläge eine erste Frage mit einem Klick. Tastenkürzel: Esc stoppt die Antwort oder das Vorlesen, Strg+N beginnt ein neues Gespräch, Strg+, öffnet die Einstellungen. Strg+K springt ins Eingabefeld.
- **Eingabe:** Das Feld wächst bis zu fünf Zeilen. Enter sendet, Umschalt+Enter beginnt eine neue Zeile. Pfeil hoch und runter blättern im leeren Feld durch die früheren Fragen des sichtbaren Gesprächs. „Nochmal fragen“ unter der neuesten Antwort stellt die letzte Frage erneut; sie wird wie eine neue Frage an den Anbieter gesendet.
- **Sprachmodus:** Das Mikrofon-Symbol in der Titelleiste (oder Strg+M) blendet das Textfeld aus. Der Orb wird zur Bedienung: antippen oder Leertaste startet die Aufnahme, noch einmal beendet und sendet sie; während Jarvis denkt oder spricht, stoppt ein Tipp die Antwort. Antworten werden in diesem Modus immer vorgelesen. Voraussetzung sind aktiviertes Mikrofon und ein OpenAI-Schlüssel für die Transkription (siehe Sprache). Die Wahl bleibt bis zum nächsten Start erhalten.
- **Code:** Code-Blöcke in Antworten haben einen eigenen „Kopieren“-Knopf. Während Jarvis vorliest, stoppt 🔇 in der Titelleiste die Stimme.
- **Mitlesen:** Wer im Gespräch nach oben scrollt, bleibt dort, auch wenn die Antwort weiterwächst. „↓ Neueste“ springt zurück ans Ende.
- **Uhr-Panel:** Die Uhr läuft im Panel weiter und zeigt die Zeit des Rechners.
- **Darstellung:** Antworten werden als kleine Markdown-Auswahl dargestellt (Hervorhebungen, Listen, Code, Tabellen, Links). HTML, Bilder und Adressen außer `http`/`https` werden entfernt. Ein Klick auf einen Link öffnet ihn im Systembrowser; der Tooltip zeigt die tatsächliche Zieladresse. Bei ungewöhnlich langen Adressen (über 200 Zeichen) fragt Jarvis vorher nach, weil darin Gesprächsinhalte stecken könnten. Beim Vorlesen werden Markdown-Zeichen und Adressen ausgelassen.
- **Verlauf:** Mit jeder Anfrage geht der Gesprächsverlauf an den Anbieter. Überschreitet er rund 120 kB, entfallen die ältesten vollständigen Wechsel. Einzelne Werkzeugergebnisse sind auf 24 kB begrenzt; Notizen und Aufgaben auf die 200, Einnahmen auf die 500 neuesten Einträge.
- **Gespräch im Fenster:** Das Fenster zeigt die letzten 60 Zeilen des Gesprächs; die neueste Antwort steht groß, ältere treten zurück. „Kopieren“ unter einer Antwort legt ihren Text in die Zwischenablage. Nach einem Neustart beginnt Jarvis leer; frühere Gespräche liegen im Verlauf (Strg+H).
- **Panels:** Aufgaben und Einnahmen erscheinen wie Wetter, Uhr und Notizen als eigenes Panel; das Einnahmen-Panel zeigt Summe und Einträge ab dem abgefragten Datum.
- **Wiederholung:** Meldet der Anbieter Überlastung (HTTP 500, 502, 503, 504, 529) oder scheitert die Verbindung, wiederholt Jarvis den Modellaufruf bis zu zweimal, solange noch kein Teil der Antwort angekommen ist. Ratenlimits (429) und Anmeldefehler werden nicht wiederholt.
- **Datum:** Datum und Uhrzeit des Rechners stehen in jeder Anfrage, damit das Modell „heute“ und „morgen“ ohne Werkzeugaufruf einordnen kann.
- **Start mit defekten Dateien:** Sind `settings.json` oder `secrets.bin` nicht lesbar, legt Jarvis die Datei als `….defekt-<Zeitstempel>` im selben Ordner ab, startet mit Standardwerten und zeigt einen Hinweis. Es wird nichts gelöscht.


### Einrichtung und Sprachbedienung

- Der erste Start bietet die ChatGPT-Anmeldung und eine Demo ohne Zugangsdaten an. Andere Anbieter und alle weiteren Einstellungen bleiben erreichbar.
- Neue API-Schlüssel werden vor dem Speichern beim jeweiligen Anbieter geprüft. Der Prüfungshinweis erklärt, dass Guthaben und Modellzugriff erst bei einer tatsächlichen Anfrage feststehen.
- Unter Sprache lassen sich verfügbare Systemstimmen auswählen, probehören und stoppen. Die Auswahl wird gespeichert; bei einer entfernten Stimme wird eine deutsche Stimme bevorzugt.
- Die Aufnahme zeigt einen lokalen Mikrofonpegel und lässt sich separat abbrechen. Abbrechen verwirft ein später eintreffendes Transkript; bereits übertragene Audiodaten lassen sich damit nicht zurückholen.
- Der Einstellungsdialog unterstützt Tastaturnavigation und Escape nach abgeschlossener Einrichtung.

Validierung: `npm test` prüft Aufnahmezustände, Wake-Word-Fenster, Stilleerkennung, Statusanzeige, Konfigurationsanforderungen, Stimmauswahl und den Vorlesetext. Der Browser nutzt einen Demo-Backend und ersetzt keinen Desktop-/OAuth-Test.
