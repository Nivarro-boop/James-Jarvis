# James ohne WebView: native Oberfläche mit Slint

Entscheidung vom 11.12.2026: Die Oberfläche von James läuft künftig nicht mehr in WebView2
(Tauri + React), sondern als native Rust-Oberfläche mit [Slint](https://slint.dev).

## Warum

- Kein WebView2-Prozess mehr (weniger RAM, kein „WebView2 Manager“, keine Edge-Abfragen).
- Ein einziges Programm in Rust: Oberfläche, KI, Stimme und Werkzeuge in einem Prozess.
- Slint rendert das Fenster direkt. Der Speicherbedarf der James-Vorschau ist noch nicht vermessen.

Lizenz: Slint ist für Desktop-Programme kostenlos (Royalty-free License 2.0), wenn im
Über-Fenster „Made with Slint“ steht. Alternativ GPLv3.

## Ausgangslage

- React-Oberfläche: etwa 11.500 Zeilen TypeScript in `src/`, 18 Panels, 93 Tauri-Befehle.
- Rust-Kern: fast frei von Tauri. Tauri steckt nur in `lib.rs` (Befehle, Start, Fenster),
  `desktop.rs` (Infobereich, Tastenkürzel, Mitteilungen), `voice/player.rs` und an fünf Stellen
  in `tauri::async_runtime::spawn`.
- Alles, was der Kern der Oberfläche meldet, läuft über einen Typ: `events::UiEvent`.
- Stimme (Mikrofon, Wake-Word, Whisper, Supertonic, Piper, Kokoro) läuft heute im WebView
  (WebAssembly). Eine native Fassung in Rust ist begonnen (`src-tauri/src/voice/`, ONNX Runtime
  über `ort`, Wiedergabe über `rodio`).

## Etappen

1. **Kern ohne Tauri.** Ein `Host` (Ereignisse, Mitteilungen, Fenster) ersetzt `AppHandle`.
   `AppState::new` bekommt Host und Ordner statt `AppHandle`. Hintergrund-Aufgaben laufen auf
   einer eigenen Tokio-Laufzeit. Die Tauri-Befehle werden dünne Hüllen um Kern-Funktionen.
   Die heutige App läuft unverändert weiter.
2. **Slint-Grundgerüst.** Zweites Programm `james-native` (Cargo-Feature `native-ui`): Fenster,
   Gespräch mit Streaming, Markdown-Anzeige, Orb, Eingabe, Freigaben, Fehlermeldungen.
3. **Einstellungen, Modelle, Verlauf, Gedächtnis, Konto, Aufträge.**
4. **Panels** (Lernkarten, Quiz, Lernzeit, Erinnerungen, Wetter, Recherche, Autopilot,
   Money Engine, Shop, Auszahlungen, Agenten, Arbeitsplaner, Erklären).
5. **Stimme nativ.** Mikrofon über `cpal`, Wake-Word und Sprechpausen, Whisper und Supertonic
   über ONNX Runtime, Piper, Wiedergabe über `rodio`.
6. **Desktop ohne Tauri.** Infobereich (`tray-icon`), globales Tastenkürzel (`global-hotkey`),
   Autostart, nur eine Instanz, Windows-Mitteilungen.
7. **Umschalten.** `james-native` wird das ausgelieferte Programm; Tauri, React, Vite und
   `node_modules` fallen weg. Installer über `cargo-packager` (NSIS).

Jede Etappe muss mit `cargo check`, `cargo test` und (bis Etappe 7) `npm test` grün sein.

## Native Vorschau starten

```powershell
npm run build
cargo run --locked --manifest-path src-tauri/Cargo.toml --features native-ui --bin james-native
```

Die Vorschau übernimmt standardmäßig Einstellungen, Verlauf und Gedächtnis der regulären Windows-App.
Beide Programme sperren das gemeinsame Profil beim Start. Die reguläre App vor einem Wechsel auch im Infobereich beenden.
Bei älteren Installern ohne Profilsperre gilt das ebenfalls. Die Einrichtung von Modellen und Konten erfolgt derzeit in der regulären App.

Für lokale Tests mit den Debug-Builds kann `JAMES_NATIVE_PROFILE` auf einen absoluten, separaten Ordner zeigen.
Mit einer `settings.json` mit dem Inhalt `{"provider":"mock","setup_done":true}` steht dort ein Demo-Anbieter zur Verfügung.

`cargo test --locked --manifest-path src-tauri/Cargo.toml --all-features --all-targets` prüft
auch die nativen Sprachbausteine. `native-voice` ist für diese Bausteine separat zuschaltbar.
Die Tests mit echten Whisper- und Supertonic-Modellen brauchen installierte Modelldateien.

## Stand

- [x] 1. Gemeinsamer Kern mit Host-Schnittstelle für beide Oberflächen
- [x] 2. Slint-Grundgerüst für Chat, Freigaben, Meldungen und Markdown
- [ ] 3. Verlauf und Gedächtnis vorhanden. Einrichtung, Konten und Aufträge fehlen in der nativen Ansicht.
- [ ] 4. Panels
- [ ] 5. Stimme nativ
- [ ] 6. Desktop ohne Tauri
- [ ] 7. Umschalten
