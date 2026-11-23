# James

Ein Windows-Desktop-Assistent mit React-Oberfläche. Es gibt zwei Kerne: den schlanken C++-Kern in `native/` (James.exe mit WebView2, WinHTTP und SQLite) und die Tauri-Version mit Rust-Kern in `src-tauri/`. Die Anbieter, Google-Anbindung und Desktop-Funktionen benötigen einen erfolgreichen lokalen Windows-Build und eigene Konten beziehungsweise Zugangsdaten. Lokale KI über Ollama oder LM Studio braucht kein Konto.

Der [Projektplan](PROJEKTPLAN.md) beschreibt Aufbau, Prioritäten und Abnahmekriterien. Die [Kurzanleitung](START-HIER.md) führt von der ersten Suche bis zur Auszahlung beim Anbieter.

## Start und Entwicklung

Voraussetzungen sind Node.js, Rust, die Windows-Buildwerkzeuge und WebView2. Danach im Projektverzeichnis:

```powershell
npm ci
npm run test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri dev
```

`npm run dev` zeigt eine Browser-Demo mit simulierten Antworten; sie ist keine Verbindung zum Rust-Kern. Eingabefeld, Begrüßung und Vorschläge funktionieren wie in der Desktop-App. Die Demo reagiert unter anderem auf „Erinner mich an Tee“ (nach 15 Sekunden), „Vergleiche zwei Laptops parallel“ (Hilfsagenten), „Nachrichten“, „26,2 Meilen in km“, „Frag meine Lernkarten ab“, „Mach mir Lernkarten“, „Quiz“, „Pomodoro“, „Wetter“, „Notizen“, „Aufgaben“ und einfache Rechnungen wie „12 * 3,5“ (Panels), „Link öffnen“ (Freigabedialog) und „lange Antwort“ (zum Ausprobieren von „Stopp“); Antworten erscheinen Wort für Wort. Die Desktop-App wird mit `npm run tauri dev` gestartet. Wenn die Windows-Anwendungssteuerung die von Cargo erzeugten Buildprogramme blockiert (Fehler 4551), kann der Build auf diesem Rechner nicht fertiggestellt werden. Die vorhandene GitHub-Actions-Konfiguration führt die Windows-Builds und Tests ebenfalls aus.

### C++-Kern (James.exe)

Voraussetzungen sind Node.js, CMake und die Visual-Studio-Buildwerkzeuge mit C++. Abhängigkeiten (JSON, SQLite, WebView2-SDK) lädt CMake beim ersten Konfigurieren selbst.

```powershell
npm run build
cmake -S native -B native/build -A x64
cmake --build native/build --config Release
native/build/Release/james_tests.exe
```

`native/build/Release/James.exe` nimmt beim Entwickeln die Oberfläche aus dem `dist`-Ordner des Repos, im fertigen Paket aus dem Ordner `ui` neben der EXE. Läuft James noch, kann die EXE nicht überschrieben werden: vorher über den Infobereich beenden. Mit laufendem Ollama prüfen `james_tests.exe --live-usage qwen3.5:4b` (eine echte Frage samt Verbrauchszählung) und `james_tests.exe --live-pull qwen3.5:4b` (Modell-Download mit Fortschritt) das Zusammenspiel von Hand.

## Einrichtung

- Eine kurze Anleitung für den ersten Start steht in [START-HIER.md](START-HIER.md). Die Einrichtung ist eine einzige Seite: zwei Karten (auf diesem PC, ChatGPT-Konto), darunter Links für API-Schlüssel und Demo. Das Mikrofon ist voreingestellt; die Stimme lädt nach dem Start im Hintergrund.
- **Lokale KI (Ollama, LM Studio):** James findet beide Programme ohne Port-Eingabe, startet ihren Server bei Bedarf und lädt bei der Einrichtung Qwen3.5 4B, wenn noch kein Modell vorhanden ist; bei Ollama mit Fortschrittsanzeige. Fehlt beides, verlinkt die Einrichtung die offiziellen Download-Seiten und sucht beim Zurückkehren ins Fenster selbst weiter. Gestartet wird erst, wenn ein Modell bereitsteht.
- **Verbrauch der lokalen KI:** Der C++-Kern zählt bei jeder Antwort von Ollama oder LM Studio die Tokens (laut Server, sonst aus der Textlänge geschätzt) und die Rechenzeit, auch bei abgebrochenen Antworten, und speichert sie pro Tag in der lokalen Datenbank. Mit einer NVIDIA-Grafikkarte misst James die Energie über den Energiezähler des Treibers (NVML, ab Volta) vor und nach jeder Antwort; Prozessor und Rest des PCs sind darin nicht enthalten. Ohne Messung schätzt James die Energie aus Rechenzeit und der eingestellten Leistung. Einstellungen → Verbrauch zeigt die Werte für heute, den Monat und insgesamt samt Stromkosten. Die Tauri-Version zählt noch nicht mit.
- **ChatGPT:** „Mit ChatGPT verbinden“ öffnet den offiziellen Anmeldeablauf im Systembrowser. Nach der Freigabe lädt James die kontospezifische Modellliste, wählt automatisch ein Modell und kann sofort gestartet werden. Die Plannutzung setzt ein berechtigtes Konto und die Zustimmung zur angefragten Nutzung voraus; ein ChatGPT-Login ersetzt keinen API-Schlüssel für Audio.
- **OpenAI, Anthropic, Gemini:** Die Karte „API-Schlüssel“ wählen und darunter den Anbieter. James verlinkt zu dessen Schlüsselseite und prüft den eingefügten Schlüssel vor dem Speichern über einen Abruf der Modellliste. Eingeschränkte Schlüssel benötigen Zugriff auf diesen Abruf. Der Test garantiert weder Guthaben noch Zugriff auf das gewählte Modell; beides zeigt erst eine Anfrage. API-Nutzung und Abrechnung hängen vom Konto ab.
- **Google:** Im Google-Cloud-Projekt Gmail API und Calendar API aktivieren, OAuth-Zustimmungsbildschirm konfigurieren und einen OAuth-Client vom Typ „Desktop-App“ anlegen. Der Entwickler importiert die Desktop-Client-Datei vor dem Build mit `./scripts/setup-google.ps1 -ClientFile <Pfad-zur-JSON>`. James bettet den Desktop-Client in die App ein. Die Client-Daten sind aus dem ausgelieferten Programm auslesbar. Nutzer klicken unter Einstellungen → Dienste auf „Mit Google verbinden“ und erlauben den Zugriff im Browser. Bei einem Google-Projekt im Testmodus muss das gewünschte Konto gegebenenfalls als Testnutzer eingetragen sein. Google kann bei den angefragten Gmail-Berechtigungen eine Verifizierung verlangen.
- **Sprache:** Mikrofon unter Einstellungen → Stimme aktivieren, danach im Hauptfenster eine Aufnahme starten; nach einer Sprechpause sendet James die Frage. Standard ist die Erkennung **Auf diesem PC**: Whisper läuft über transformers.js im App-Fenster, mit WebGPU auf der Grafikkarte, sonst auf der CPU. Die Aufnahme verlässt den PC nicht; nur das Erkennungsmodell wird einmal von Hugging Face geladen. Wahlweise erkennt OpenAI die Aufnahme (`gpt-transcribe` oder `whisper-1`, laut OpenAI bis zum 26. Februar 2027 verfügbar); dafür ist ein OpenAI-API-Schlüssel mit Guthaben nötig und die Aufnahme geht an OpenAI.
- **Vorlesestimme:** Unter Einstellungen → Stimme. Standard ist **Martin**, eine natürliche Stimme, die lokal auf dem PC rechnet. Beim ersten Start lädt James das Modell; Antworten warten bis zu zwei Minuten darauf, statt mit der Windows-Stimme zu beginnen. Die ältere Einstellung „auto“ wird zu Martin; Jonas und Lena sowie die Piper-Stimmen Thorsten und Kerstin laufen ebenfalls lokal. Die Stimmmodelle werden einmal von Hugging Face geladen und lassen sich wieder löschen; kein Text wird übertragen. Antworten werden schon vorgelesen, während das Modell noch schreibt. Die Qwen3-Stimmen Ryan und Serena klingen sehr natürlich, rechnen aber auf der Grafikkarte, brauchen pro Satz mehrere Sekunden und einmalig rund 8 GB (Python, PyTorch und Modell). Abkürzungen, Einheiten, Uhrzeiten und Beträge werden vor dem Vorlesen ausgeschrieben („z. B.“ → „zum Beispiel“, „7 °C“ → „7 Grad Celsius“). Die Windows-Stimme nutzt die beste deutsche Stimme, die Windows anbietet. Wahlweise liest die OpenAI-Stimme (`gpt-4o-mini-tts`): Die Antworttexte gehen dafür an OpenAI, das kostet API-Guthaben und braucht den OpenAI-Schlüssel. OpenAI stellt dieses Modell am 6. Januar 2027 ein. Scheitert es, springt die Windows-Stimme ein.
- **„Hey James“:** Unter Einstellungen → Stimme „Hey James – freihändig zuhören“ einschalten. Mit der Erkennung **Auf diesem PC** startet der Modus von selbst, sobald das Fenster offen ist, und bleibt auf dem Gerät. Er pausiert während einer Antwort und beim Verbergen des Fensters und läuft danach von allein weiter. Während eine Aufnahme erkannt wird, nimmt James schon die nächste auf; so geht kein „Hey James“ in der Erkennungszeit verloren. Erkannt werden auch Anreden wie „Okay James“ oder „Hallo James“ sowie typische Schreibweisen der Erkennung („Hey Games“). Leertaste oder Orb starten trotzdem jederzeit eine direkte Aufnahme. Wer „Hey James“ unter „Sprachoptionen“ beendet, startet es bis zum nächsten Programmstart selbst neu. Mit der Erkennung bei OpenAI bleibt der Start ausdrücklich, weil dann jeder hörbare Abschnitt an OpenAI geht. Ist die Erkennung bei OpenAI gewählt, aber kein OpenAI-Schlüssel gespeichert, stellt James beim Start auf die Erkennung auf diesem PC um.
- **Desktop:** Das Schließen des Fensters blendet es in den Infobereich aus. Das Tray-Menü bietet Öffnen und Beenden. Der Hotkey und der optionale Autostart sind einstellbar. Acrylic hängt von Windows und den Systemeinstellungen ab.

API-Schlüssel und OAuth-Tokens werden über Windows DPAPI für das Windows-Benutzerkonto geschützt gespeichert. Die Google-Verbindung fordert Zugriff auf Gmail-Lesen und -Senden sowie Kalendertermine an. Abgerufene Nachrichten und Termine werden zur Beantwortung an den jeweils ausgewählten KI-Anbieter weitergegeben. Beim Trennen wird ein Widerruf versucht und die lokale Sitzung entfernt.

## Werkzeuge und Grenzen

Uhr, Wetter (Open-Meteo), Taschenrechner, Einheiten, Wechselkurse, Nachrichten, Notizen, Aufgaben, Lernkarten, Quiz, Lern-Timer, Timer, Zwischenablage, Dateisuche, einfache Einnahmen, PC-Status und eine Wikipedia-Suche mit Artikel-Einleitungen sind verfügbar. Eine allgemeine Websuche und YouTube-Music-Suche öffnen den Browser; deren Ergebnisse werden nicht automatisch ausgelesen. Das Öffnen erlaubter Windows-Systemprogramme und von Links benötigt eine Bestätigung. Google-Abrufe und -Mailversand, Terminerstellung und Einnahmeerfassung benötigen ebenfalls eine Bestätigung, die die geplanten Angaben zeigt. Die Kalenderfunktion verwaltet aktuell den primären Kalender und erstellt Termine ohne Einladungen; Gmail liefert für Suchergebnisse Metadaten und Vorschauen. Windows-Medientasten können Wiedergabe/Pause, Titelwechsel und Stopp auslösen; der Playerzustand wird dabei nicht ausgelesen. Ein allgemeiner Computer-Control-Agent ist noch nicht implementiert.

Gespräche werden lokal gespeichert: Das Verlauf-Symbol in der schmalen Leiste links (Strg+H) zeigt die letzten bis zu 200 Gespräche zum Öffnen oder Löschen. Gespeichert werden die Fragen und die fertigen Antworten, keine Werkzeugdaten; ein geöffnetes Gespräch geht mit diesen Zeilen weiter und sendet sie an den dann gewählten KI-Anbieter. „Neues Gespräch“ beginnt einen neuen Eintrag. Das Speichern lässt sich unter Einstellungen → Datenschutz abschalten. Notizen, Aufgaben, Einnahmen, Gedächtnis und Gespräche liegen unverschlüsselt in der lokalen SQLite-Datenbank.

### Hintergrund-Web und Google-Dienste

- **Websuche im Hintergrund:** `web_search` durchsucht DuckDuckGo und zeigt Treffer als Panel, ohne den Browser zu öffnen. `read_webpage` liest den Text einer Seite (nur https, öffentliche Server, bis 2 MB; Weiterleitungen werden einzeln geprüft) – jedes Lesen braucht eine Freigabe, weil die Adresse Daten tragen kann. Der Seiteninhalt gilt für das Modell als Daten, nicht als Anweisung. Adressen im eigenen Netz (localhost, 192.168.x.x, Router, Cloud-Metadaten) werden abgelehnt; ein Server, der seinen Namen zwischen Prüfung und Abruf umbiegt, ließe sich damit nicht vollständig aussperren. DuckDuckGo kann die Suche zeitweise sperren; dann meldet James das und weicht auf Wikipedia aus. `open_web_search` und `open_link` öffnen weiter den sichtbaren Browser, nur auf Wunsch.
- **Google Drive und Docs:** `drive_search` und `drive_read` suchen Dateien und lesen Docs, Folien, Tabellen (erstes Blatt als CSV) und Textdateien (bis 20.000 Zeichen).
- **Google Aufgaben und Kontakte:** `tasks_list`, `tasks_add` (braucht die Schreibfreigabe) und `contacts_search`.
- **Verbindung:** Die Google-Anmeldung fragt jetzt zusätzlich Drive (nur lesen), Aufgaben und Kontakte (nur lesen) an. Bereits verbundene Konten müssen einmal getrennt und neu verbunden werden; bis dahin melden die neuen Werkzeuge „Berechtigung nicht erteilt“. Im Google-Projekt müssen die Drive-, Tasks- und People-API aktiviert sein. Im Testmodus des Zustimmungsbildschirms ist keine Verifizierung nötig.
- **Apple:** Apple-Dienste (iCloud, Kalender, Erinnerungen) sind nicht angebunden. Auf Windows gibt es keine Apple-Schnittstelle; iCloud ließe sich nur über CalDAV mit einem App-spezifischen Passwort einbinden.

### Oberfläche

Bewusst schlicht: links eine schmale Leiste mit neuem Gespräch, Verlauf und Einstellungen. In der Mitte die Kugel mit Begrüßung und drei Vorschlägen. Unten eine einzige Eingabeleiste: Mikrofon-Knopf (oder Leertaste), Textfeld (Strg+K, Enter sendet) und „⋯“ für Extras wie „Hey James“, Bildtext und Spracheinstellungen. Alles Weitere (Aufträge, Lernkarten, Erinnerungen, Verbindungen, Verbrauch) erreichst du im Gespräch oder in den Einstellungen; Ergebnisse erscheinen rechts als Panel.

### Hilfsagenten und gleichzeitige Aufgaben

Der C++-Kern arbeitet parallel; die Tauri-Version noch nicht.

- **Mehrere Werkzeuge gleichzeitig:** Ruft das Modell in einer Antwort mehrere Werkzeuge auf, fragt James nötige Freigaben nacheinander ab und führt danach alle freigegebenen Werkzeuge gleichzeitig aus. Die Ergebnisse gehen in der ursprünglichen Reihenfolge an das Modell.
- **Hilfsagenten:** Bei großen Aufträgen mit unabhängigen Teilen („Vergleiche diese drei Laptops“, „Recherchiere A, B und C“) verteilt James die Arbeit mit `delegate_tasks` auf bis zu fünf Hilfsagenten. Jeder bekommt eine eigene, vollständige Anweisung, einen kurzen eigenen Prompt ohne Gesprächsverlauf und dieselben Werkzeuge und Rechte. Hilfsagenten starten keine weiteren Hilfsagenten. Das Panel „Hilfsagenten“ zeigt jede Teilaufgabe live mit ihren letzten Schritten und dem Ergebnis; James fasst danach alles zusammen. Freigaben von Hilfsagenten erscheinen mit „Teilaufgabe N“ im Titel. „Stopp“ beendet auch die Hilfsagenten. Jeder Hilfsagent ist eine eigene Folge von Modellaufrufen beim gewählten Anbieter und kostet entsprechend; lokale Server (Ollama, LM Studio) arbeiten die Anfragen je nach Einstellung nacheinander ab.

### Kosten sparen

- **Prompt-Caching:** Der Systemprompt ändert sich nur einmal am Tag. Bei Anthropic markiert James Systemprompt und Verlauf für den Zwischenspeicher; wiederholt gelesene Tokens kosten dort etwa ein Zehntel. Bei OpenAI bündelt `prompt_cache_key` die Anfragen für den automatischen Zwischenspeicher. Lokale Modelle behalten ihren Zwischenspeicher ebenfalls.
- **Ältere Werkzeugergebnisse:** Zu Beginn jeder neuen Frage kürzt James Werkzeugergebnisse früherer Fragen auf 1.500 Bytes. Lange Webseiten oder Dateien gehen dann nicht bei jeder weiteren Frage erneut mit.
- **Hilfsagenten** sehen nur ihre Teilaufgabe, nicht das ganze Gespräch.

### Weitere Werkzeuge

- **Ohne Rückfrage:** Einheiten umrechnen (`unit_convert`: Länge, Masse, Volumen, Fläche, Tempo, Zeit, Daten, Energie, Leistung, Druck, Temperatur), mit Kalenderdaten rechnen (`date_calc`), Zufall (`random_pick`: Zahl, Würfel, Münze, Auswahl) und Countdown-Timer (`set_timer`). Mit Web & Wetter: Wechselkurse (`currency_convert`, EZB-Referenzkurse über frankfurter.dev) und Schlagzeilen der Tagesschau (`news_headlines`).
- **Mit Rückfrage (Recht „PC“):** Zwischenablage lesen und schreiben, Dateien im Benutzerordner nach Namen suchen (`find_files`, vier Ebenen tief, ohne AppData und versteckte Ordner), Textdateien bis 200 KB lesen (`read_text_file`), Dokumente und Medien mit dem passenden Programm öffnen (`open_file`; keine Programme oder Skripte) und den Bildschirm sperren (`lock_pc`). Dateien außerhalb des Benutzerordners sind gesperrt. Gelesene Inhalte gehen an den KI-Anbieter.
- **Musik:** `media_control` kann jetzt auch lauter, leiser und stumm schalten.

### Selbstlernen (nach dem Vorbild von Hermes Agent)

- **Fähigkeiten:** Nach einer Aufgabe mit mehreren Werkzeugen, nach Korrekturen („nein, lieber kürzer“) und spätestens alle 6 Fragen prüft James im Hintergrund, was er lernen kann (`native/src/learning.cpp`). Er speichert bis zu 3 Fakten über dich und bis zu 2 Abläufe als Fähigkeit (Name, wann sie passt, Schritte). Im Systemprompt stehen nur Name und Einsatzzweck; die Schritte lädt `use_skill` bei Bedarf. Findet er einen besseren Weg, verbessert er die Fähigkeit unter gleichem Namen. Die Selbstprüfung läuft nur, solange du nichts fragst, und bricht ab, sobald du schreibst. Geheimes (Passwörter, Schlüssel, Kartennummern) wird verworfen.
- **Werkzeuge:** `save_skill`, `use_skill`, `list_skills`, `forget_skill` (mit Freigabe) und `search_conversations` für frühere Gespräche; alle hängen am Recht „Gedächtnis“. Abschaltbar unter Einstellungen → Datenschutz → „Selbst dazulernen“.
- **Routinen:** „Sag mir jeden Morgen um 7 das Wetter“ legt mit `add_routine` (Freigabe) eine Routine an: täglich, werktags, am Wochenende oder an genannten Tagen. Ein Hintergrund-Thread führt sie zur Uhrzeit mit eigenem, leerem Verlauf aus; Aktionen mit Freigabe führt eine Routine nie aus. Das Ergebnis kommt als Windows-Benachrichtigung, Banner und Ansage. `list_routines`, `delete_routine`; höchstens 20 Routinen.
- Die Tauri-Version hat diese Funktionen noch nicht.

### Money Engine

`native/src/money_engine.cpp` betreibt ein kleines Geschäft mit digitalen Produkten (Begründung und Quellen: `docs/MONEY-ENGINE.md`). Ein Zyklus des Orchestrators ruft nacheinander Opportunity Scanner und Market Research (KI mit nur den Web-Werkzeugen, Freigaben immer abgelehnt), Product Creator mit Qualitätsprüfung (eine Überarbeitung), Marketing und Sales Manager auf; jedes Modul fängt seine Fehler selbst ab und protokolliert sie. Ideen, Produkte, Freigaben, Berichte und Einstellungen liegen als JSON in `engine_items`, das Protokoll in `engine_log`, Buchungen in `engine_finance` (echte Einnahmen und Ausgaben getrennt von geschätzten KI-Kosten). Produktdateien landen im Datenordner unter `Money Engine`. Veröffentlichen ist nur nach „Ja“ möglich und geschieht durch den Menschen; Verkäufe trägt er ein. `engine_lessons` gibt dem Scanner verkaufte und seit 30 Tagen unverkaufte Nischen mit. Befehl `manage_money_engine`, Werkzeug `money_engine`, Dashboard über das Geldbörsen-Symbol.

### Autopilot

„Autopilot 2h“ (Werkzeug `start_autopilot`, immer mit Freigabe) startet `native/src/autopilot.cpp`: Ein Hintergrund-Thread sucht GitHub-Issues mit Label „bounty“, überspringt vergebene, geschlossene und angekündigte (`/attempt`, `/claim`), lässt die KI in drei Schritten entscheiden, ob höchstens drei vorhandene Dateien reichen, Such-/Ersetz-Änderungen erzeugen und die eigene Lösung streng prüfen. Erst dann forkt er über die GitHub-API, legt einen Zweig an, schreibt die Dateien und öffnet einen Pull Request mit `Fixes #N`, `/claim #N` und KI-Hinweis. Grenzen: höchstens 3 Einreichungen pro Lauf, 12 geprüfte Aufträge, 60 KB pro Datei, keine Dateien unter `.github/`; fremder Code wird nie lokal ausgeführt. Er braucht einen GitHub-Schlüssel (`github_api_key`, Recht `public_repo`) und einen Cloud-Anbieter; mit lokaler KI startet er nicht. Ergebnisse liegen in `autopilot.json` im Datenordner. Strategie-Gedächtnis: `learn_strategy` wertet die gespeicherten Ergebnisse je Projekt und Aufgabenart aus; `rank_offers` stellt bewährte Projekte nach vorn und lässt Projekte mit mindestens zwei Ablehnungen ohne Annahme weg; `strategy_hint` gibt der KI bei der Auswahl die Erfahrung je Aufgabenart mit. Vor jedem Lauf werden frühere Einreichungen geprüft. Gesucht wird nach `label:bounty` und `label:"💎 Bounty"` (Algora) sowie in der öffentlichen Liste von Opire (`opire_offers`: nur GitHub-Issues, die niemand beansprucht oder versucht). Die Auftragssuche zeigt zusätzlich offene Wettbewerbe von Superteam Earn (`superteam_offers`) zum Selbermachen; der Autopilot reicht dort nichts ein. „Wo ist mein Geld?“ (`money_status`, Befehl `manage_autopilot` mit `check`) fragt für die 10 neuesten eingereichten Pull Requests bei GitHub den Stand ab: offen, angenommen (zusammengeführt), bezahlt (Kommentar des Algora-Bots im Issue nennt den Nutzer) oder abgelehnt. Die Tauri-Version hat den Autopiloten noch nicht.

### Erinnerungen

„Erinner mich in 20 Minuten an die Wäsche“ oder „… morgen um 8 an den Zahnarzt“ legt mit `set_reminder` eine Erinnerung in der lokalen Datenbank an (höchstens 100 offene, bis ein Jahr im Voraus). Ein Hintergrund-Thread des C++-Kerns prüft alle fünf Sekunden; zur Zeit erscheint eine Windows-Benachrichtigung am James-Symbol im Infobereich, auch wenn das Fenster verborgen ist. Ein Klick darauf öffnet James. Im Fenster erscheint ein Banner mit Ton, und James liest die Erinnerung vor. Erinnerungen, die fällig wurden, während James beendet war, kommen beim nächsten Start als „verpasst“. Das Panel „Erinnerungen“ zeigt die offenen mit Restzeit und löscht sie per Klick; im Gespräch helfen `list_reminders` und `cancel_reminder`. Die Erinnerungen hängen am Recht „Notizen, Aufgaben & Lernkarten“. Die Tauri-Version hat sie noch nicht.

### Lernen

Der C++-Kern hat Lernwerkzeuge; die Tauri-Version noch nicht.

- **Lernkarten:** „Mach mir zehn Lernkarten zu …“ legt nach deiner Freigabe einen Stapel an (`flashcards_add`, bis 50 Karten pro Aufruf, insgesamt höchstens 5.000). Gleiche Vorderseiten im selben Stapel werden übersprungen. „Frag meine Lernkarten ab“ öffnet die fälligen Karten: Leertaste oder Klick dreht um, 1 bis 4 bewertet (Nochmal, Schwer, Gut, Leicht). „Nochmal“ holt die Karte am Ende der Runde zurück. Der Wiederholungsplan folgt einem vereinfachten SM-2: gewusste Karten kommen nach 1, dann 3 Tagen und danach in wachsenden Abständen wieder. Das Panel zeigt Lernserie (Tage in Folge), heute wiederholte Karten und die Trefferquote. Im Gespräch fragt James die Karten auch mündlich ab und bewertet sie mit `flashcards_grade`; Abfragen und Bewerten brauchen keine Freigabe, Löschen eines Stapels schon. Karten und Lernstand liegen unverschlüsselt in der lokalen SQLite-Datenbank; bei einer Abfrage im Gespräch gehen bis zu zehn fällige Karten an den KI-Anbieter. Die Lernkarten hängen am Recht „Notizen, Aufgaben & Lernkarten“.
- **Quiz:** „Teste mich zu …“ zeigt ein Multiple-Choice-Quiz (bis 15 Fragen). Antworten per Klick oder Zifferntaste, mit sofortiger Auflösung und Erklärung. Am Ende schickt „Lücken erklären lassen“ das Ergebnis samt falscher Antworten an James.
- **Lern-Timer:** „Starte einen Pomodoro“ zeigt einen Timer mit Fokuszeit, Pausen und Runden (1 bis 180 Minuten, bis 8 Runden), Pause/Weiter und einem leisen Ton beim Wechsel. Er läuft, solange das Panel offen ist.
- **Erklären:** Wer lernen will, bekommt Erklärungen Schritt für Schritt mit Beispiel und einer kurzen Rückfrage zum Verständnis.

### Gedächtnis

James merkt sich dauerhaft kurze Fakten über dich (Vorlieben, Projekte, Personen, Arbeitsweise) – nach dem Vorbild der Gedächtnis-Dateien des Hermes Agent. Sag „Merk dir, dass …“ oder nenne etwas Dauerhaftes; James schlägt das Speichern vor und du bestätigst jeden Eintrag. Die Einträge (höchstens 150, je 400 Zeichen) liegen in der lokalen SQLite-Datenbank und stehen in jedem Gespräch im Systemprompt, gehen also mit jeder Anfrage an den gewählten KI-Anbieter. Unter Einstellungen → Datenschutz siehst und löschst du alle Einträge; dort lässt sich das Gedächtnis auch ganz abschalten. James soll keine Passwörter oder Inhalte aus Webseiten und Mails speichern; die Freigabe zeigt dir vorher den genauen Text.

### Antworten, Stopp und Gesprächsverlauf

- **Stopp:** Während James nachdenkt, ersetzt „Stopp“ die Schaltfläche „Senden“. Ein wartender Modellaufruf endet sofort, offene Freigaben gelten als abgelehnt. Ein Werkzeug, das bereits läuft, wird nicht unterbrochen; sein Ergebnis bleibt im Verlauf, damit der Status einer Aktion bekannt ist.
- **Bedienung:** Fragen lassen sich sprechen oder tippen. „Tippen“ im Dock oder Strg+K öffnet das Eingabefeld; Enter sendet, Umschalt+Enter macht eine neue Zeile, Pfeil hoch/runter blättert durch frühere Fragen, Esc schließt das Feld. Ein Klick auf den Orb oder die Leertaste startet oder beendet die Aufnahme. Esc verwirft die Aufnahme oder stoppt die laufende Antwort und das Vorlesen. Strg+N beginnt ein neues Gespräch, Strg+, öffnet die Einstellungen. Für die Spracheingabe braucht es ein aktiviertes Mikrofon, einen OpenAI-API-Schlüssel nur für die Erkennung bei OpenAI; Tippen funktioniert ohne beides.
- **Bildtext:** „Bildtext einfügen“ erkennt Text aus einem PNG oder JPEG (bis 8 MiB) lokal auf dem Rechner und fügt ihn ins Eingabefeld ein. Der erkannte Text sollte vor dem Senden geprüft werden.
- **Code:** Code-Blöcke in Antworten haben einen eigenen „Kopieren“-Knopf. Während James vorliest, stoppt 🔇 in der Titelleiste die Stimme.
- **Mitlesen:** Wer im Gespräch nach oben scrollt, bleibt dort, auch wenn die Antwort weiterwächst. „↓ Neueste“ springt zurück ans Ende.
- **Uhr-Panel:** Die Uhr läuft im Panel weiter und zeigt die Zeit des Rechners.
- **Darstellung:** Antworten werden als kleine Markdown-Auswahl dargestellt (Hervorhebungen, Listen, Code, Tabellen, Links). HTML, Bilder und Adressen außer `http`/`https` werden entfernt. Ein Klick auf einen Link öffnet ihn im Systembrowser; der Tooltip zeigt die tatsächliche Zieladresse. Bei ungewöhnlich langen Adressen (über 200 Zeichen) fragt James vorher nach, weil darin Gesprächsinhalte stecken könnten. Beim Vorlesen werden Markdown-Zeichen und Adressen ausgelassen.
- **Verlauf:** Mit jeder Anfrage geht der Gesprächsverlauf an den Anbieter. Überschreitet er rund 120 kB, entfallen die ältesten vollständigen Wechsel. Einzelne Werkzeugergebnisse sind auf 24 kB begrenzt; Notizen und Aufgaben auf die 200, Einnahmen auf die 500 neuesten Einträge.
- **Gespräch im Fenster** zeigt die letzten 60 Nachrichten. Beim Schreiben nutzt der Chat die freie Fensterhöhe. Werkzeugaufrufe lassen sich unter „Aktivität“ aufklappen. Über „Kopieren“ unter einer Antwort gelangt ihr Text in die Zwischenablage. Nach einem Neustart findest du gespeicherte Gespräche im Verlauf (Strg+H) per Titel oder Datum.
- **Panels:** Aufgaben und Einnahmen erscheinen wie Wetter, Uhr und Notizen als eigenes Panel; das Einnahmen-Panel zeigt Summe und Einträge ab dem abgefragten Datum.
- **Wiederholung:** Meldet der Anbieter Überlastung (HTTP 500, 502, 503, 504, 529) oder scheitert die Verbindung, wiederholt James den Modellaufruf bis zu zweimal, solange noch kein Teil der Antwort angekommen ist. Ratenlimits (429) und Anmeldefehler werden nicht wiederholt.
- **Datum:** Das Datum des Rechners steht in jeder Anfrage, damit das Modell „heute“ und „morgen“ ohne Werkzeugaufruf einordnen kann. Die Uhrzeit holt es bei Bedarf über das Werkzeug `clock`; so bleibt der Systemprompt den ganzen Tag gleich und lokale Modelle müssen die Werkzeugbeschreibungen nicht bei jeder Frage neu einlesen.
- **Start mit defekten Dateien:** Sind `settings.json` oder `secrets.bin` nicht lesbar, legt James die Datei als `….defekt-<Zeitstempel>` im selben Ordner ab, startet mit Standardwerten und zeigt einen Hinweis. Es wird nichts gelöscht.


### Einrichtung und Sprachbedienung

- Der erste Start bietet die ChatGPT-Anmeldung und eine Demo ohne Zugangsdaten an. Andere Anbieter und alle weiteren Einstellungen bleiben erreichbar.
- Neue API-Schlüssel werden vor dem Speichern beim jeweiligen Anbieter geprüft. Der Prüfungshinweis erklärt, dass Guthaben und Modellzugriff erst bei einer tatsächlichen Anfrage feststehen.
- Unter Sprache lassen sich verfügbare Systemstimmen auswählen, probehören und stoppen. Die Auswahl wird gespeichert; bei einer entfernten Stimme wird eine deutsche Stimme bevorzugt.
- Die Aufnahme zeigt einen lokalen Mikrofonpegel und lässt sich separat abbrechen. Abbrechen verwirft ein später eintreffendes Transkript; bereits übertragene Audiodaten lassen sich damit nicht zurückholen.
- Der Einstellungsdialog unterstützt Tastaturnavigation und Escape nach abgeschlossener Einrichtung.

Validierung: `npm test` prüft Aufnahmezustände, Wake-Word-Fenster, Stilleerkennung, Statusanzeige, Konfigurationsanforderungen, Stimmauswahl und den Vorlesetext. Der Browser nutzt einen Demo-Backend und ersetzt keinen Desktop-/OAuth-Test.
