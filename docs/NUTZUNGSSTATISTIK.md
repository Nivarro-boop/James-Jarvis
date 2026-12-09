# Anonyme Nutzungsstatistik

James kann zählen, welche Funktionen benutzt werden, und diese Zähler einmal am Tag an das eingebaute Supabase-Projekt des Entwicklers schicken. So sieht der Entwickler, was gebraucht wird und wo Fehler auftreten.

## Zustimmung

- Beim ersten Start fragt James: „Hilfst du, James zu verbessern?“. Ohne „Ja, anonym zählen“ zählt James nichts.
- Unter **Einstellungen → Datenschutz** lässt sich die Statistik jederzeit ein- und ausschalten.
- „Gesendete Daten löschen lassen“ löscht die lokalen Zähler und bittet den Server, alles zu dieser Installation zu löschen. Danach bekommt die Installation eine neue Kennung.
- Fehlt im Build das eingebaute Supabase-Projekt (`src-tauri/supabase.local.json`), zeigt James „Nicht eingerichtet“ und zählt nichts.

## Was gezählt wird

- wie oft James startet und antwortet (`start`, `turn`)
- welche Werkzeuge und Funktionen benutzt werden, nur mit Namen (`tool:get_weather`, `open:models`, `learn:explain_done`)
- welche Art KI und Stimme eingestellt ist (`provider:local`, `tts:martin`)
- wie viele Fehler auftreten, ohne Fehlertext (`error`, `tool_error:…`)
- App-Version und Betriebssystem

Nie dabei: Gesprächsinhalte, Dateien, Namen, Orte, Schlüssel oder Anmeldungen. Der Rust-Kern nimmt nur Ereignisse aus festen Bereichen an, deren Name aus a–z, 0–9 und `_` besteht (höchstens 40 Zeichen). Freier Text kann deshalb nicht in die Statistik gelangen.

Die Kennung ist eine zufällige UUID. Sie hat keinen Bezug zu Konto, Name oder Gerät.

## Ablauf

1. James zählt pro Tag in der lokalen Datenbank (Tabelle `usage_stats`, höchstens 300 verschiedene Ereignisse pro Tag).
2. Zwei Minuten nach dem Start und danach alle sechs Stunden schickt James abgeschlossene Tage an die Funktion `james_usage_report`.
3. Nach erfolgreichem Senden löscht James den Tag lokal. Nicht gesendete Tage verfallen nach 30 Tagen.

## Server einrichten (Entwickler)

Die Statistik landet im selben Supabase-Projekt wie die eingebaute Konto-Anmeldung (`src-tauri/supabase.local.json`).

1. In Supabase den **SQL Editor** öffnen.
2. Den Inhalt von [`supabase/migrations/20261209000000_james_usage.sql`](../supabase/migrations/20261209000000_james_usage.sql) einfügen und **Run** klicken.

Alternativ mit der CLI: `npx supabase db push`.

Das SQL legt die Tabelle `james_usage` an. Niemand kann sie direkt lesen oder schreiben. Die App ruft nur zwei Funktionen auf:

- `james_usage_report` prüft Tag, Ereignisnamen und Zahlen und speichert die Zähler. Ungültige Namen werden übersprungen.
- `james_usage_forget` löscht alle Zeilen einer Kennung.

## Auswerten

Im SQL Editor:

```sql
-- Funktionen der letzten sieben Tage, nach Zahl der Installationen
select * from public.james_usage_overview
where day > current_date - 7
order by day desc, installs desc;

-- aktive Installationen pro Tag
select day, count(distinct install) as installs
from public.james_usage
where event = 'start'
group by day
order by day desc;
```

## Hinweise zum Datenschutz

Die Kennung ist pseudonym, nicht anonym im Sinne der DSGVO: Über sie lassen sich die Tage einer Installation verbinden. Deshalb fragt James vorher, und die Daten lassen sich löschen. Supabase sieht beim Senden die IP-Adresse; die Tabelle speichert sie nicht. Für eine Veröffentlichung gehört die Statistik in die Datenschutzerklärung. Alte Zähler lassen sich nach 13 Monaten löschen (Befehl am Ende der SQL-Datei).
