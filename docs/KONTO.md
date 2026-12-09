# Konto mit Supabase einrichten

Mit einem Konto speichert James Gespräche, Gedächtnis, Notizen, Aufgaben, gelernte Fähigkeiten und das Profil (Name, Stadt, Stimme) zusätzlich online. Melden Sie sich auf einem zweiten PC mit demselben Konto an, ist dort alles wieder da.

Gespeichert wird in einem eigenen Supabase-Projekt. Der kostenlose Plan reicht für eine Familie.

## Was nicht ins Konto geht

- API-Schlüssel, ChatGPT-Anmeldung und andere Zugänge bleiben verschlüsselt auf dem PC.
- Werkzeugfreigaben, Einnahmen und Aufträge bleiben ebenfalls auf dem PC.
- Jede Person sieht im Projekt nur ihre eigenen Daten. Die Datenbank sorgt dafür mit Row Level Security.

## 1. Projekt anlegen

1. Auf [supabase.com](https://supabase.com) ein kostenloses Konto anlegen.
2. **New project** wählen. Als Region passt **Central EU (Frankfurt)**.
3. Ein Datenbank-Passwort vergeben und gut aufheben. James braucht es nicht.

## 2. Tabelle anlegen

1. In James **Einstellungen → Konto** öffnen und **SQL kopieren** klicken.
   Das SQL steht auch in [`supabase/schema.sql`](../supabase/schema.sql).
2. In Supabase links den **SQL Editor** öffnen.
3. Das SQL einfügen und **Run** klicken. Die Meldung lautet „Success. No rows returned“.

Sie können das SQL mehrmals ausführen. Vorhandene Daten bleiben dabei erhalten.

### Alternative: mit der Supabase-CLI

Die Migration liegt in `supabase/migrations/`. Im Projektordner ausführen:

```powershell
npx supabase login
npx supabase init
npx supabase link --project-ref <projekt-kennung>
npx supabase db push
```

- `login` öffnet den Browser zur Anmeldung bei Supabase.
- `init` legt `supabase/config.toml` an. Die Frage nach VS-Code-Einstellungen mit „N“ beantworten.
- Die Projekt-Kennung ist der erste Teil der Project URL (`https://<projekt-kennung>.supabase.co`).
- `link` fragt nach dem Datenbank-Passwort aus Schritt 1.

## 3. Projekt mit James verbinden

1. In Supabase **Project Settings → API** (oder **API Keys**) öffnen.
2. Diese zwei Werte kopieren:
   - die **Project URL**, zum Beispiel `https://abcdefgh.supabase.co`
   - den öffentlichen Schlüssel: **anon public** oder **publishable** (`sb_publishable_…`)
3. Beide Werte in James unter **Einstellungen → Konto** einfügen und **Projekt verbinden** klicken.

> **Wichtig:** Tragen Sie nie den geheimen Schlüssel ein (`service_role` oder `sb_secret_…`). James lehnt ihn ab. Der öffentliche Schlüssel ist dafür gedacht, in Apps zu stehen.

## 4. Konto anlegen und anmelden

1. In James **Neues Konto** wählen.
2. E-Mail und ein Passwort mit mindestens 8 Zeichen eingeben.
3. Supabase schickt eine Bestätigungs-Mail. Den Link darin öffnen und danach in James anmelden.

Danach gleicht James selbst ab: kurz nach jeder Änderung und alle 5 Minuten. **Jetzt abgleichen** startet den Abgleich sofort.

### Tipp: ohne Bestätigungs-Mail

Supabase verschickt ohne eigenen Mailserver nur wenige Mails pro Stunde. Nutzen nur Sie und Ihre Familie das Projekt, können Sie die Bestätigung ausschalten:

**Authentication → Sign In / Providers → Email → „Confirm email“** ausschalten.

Nach dem Registrieren ist man dann sofort angemeldet.

## Projekt fest in James einbauen (optional)

Sollen alle Installationen dasselbe Projekt nutzen, ohne Eingabe, legen Sie vor dem Bauen die Datei `src-tauri/supabase.local.json` an:

```json
{ "url": "https://abcdefgh.supabase.co", "key": "sb_publishable_…" }
```

Die Datei steht in `.gitignore` und kommt nicht ins Repository. Nur der öffentliche Schlüssel gehört hinein.

## Wie der Abgleich funktioniert

- Jeder Eintrag hat eine feste Kennung und einen Zeitstempel der letzten Änderung. Die neuere Fassung gewinnt.
- Gelöschte Einträge werden auch im Konto gelöscht, auf allen PCs.
- Das Gespräch, das gerade offen ist, überschreibt James nie. Er schickt dessen Stand beim nächsten Abgleich hoch.
- Ohne Internet arbeitet James normal weiter. Er gleicht ab, sobald die Verbindung wieder da ist.

## Abmelden und Konto löschen

- **Abmelden**: Die Daten bleiben auf dem PC und im Konto.
- **Konto löschen**: Löscht das Konto und alles darin endgültig. Auf dem PC bleibt alles erhalten.

## Fehlerbehebung

| Meldung | Lösung |
| --- | --- |
| „Im Supabase-Projekt fehlt die Tabelle für James …“ | Schritt 2 ausführen: das SQL im SQL Editor laufen lassen. |
| „Bitte bestätige zuerst deine E-Mail-Adresse …“ | Den Link in der Bestätigungs-Mail öffnen oder „Confirm email“ ausschalten. |
| „Zu viele Versuche“ | Einige Minuten warten. Supabase begrenzt Anmeldungen und Mails. |
| „Der Schlüssel passt nicht zu diesem Supabase-Projekt.“ | Project URL und anon/publishable-Schlüssel aus demselben Projekt kopieren. |
