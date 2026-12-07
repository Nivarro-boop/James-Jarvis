import { useEffect, useState } from "react";
import { Cloud, CloudOff, RefreshCw } from "lucide-react";
import { getBackend, isDesktop, type CloudStatus } from "./backend";
import { emailProblem, lastSyncText, passwordProblem, projectHost, storedSummary } from "./accountLogic";
import { useStore } from "./store";

const messageOf = (error: unknown) => error instanceof Error ? error.message : String(error);
const SUPABASE_NEW = "https://supabase.com/dashboard/new";

/**
 * Konto bei Supabase: Gespräche, Gedächtnis, Notizen, Aufgaben, Fähigkeiten und Profil
 * werden abgeglichen, damit sie auf jedem PC mit demselben Konto da sind.
 * Passwörter gehen nur an Supabase; die Anmeldung liegt verschlüsselt auf diesem PC.
 */
export function Account() {
  const [status, setStatus] = useState<CloudStatus | null>(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [mode, setMode] = useState<"in" | "up">("in");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const [url, setUrl] = useState("");
  const [key, setKey] = useState("");
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [editProject, setEditProject] = useState(false);

  useEffect(() => {
    let current = true;
    void getBackend().then(b => b.cloudStatus()).then(s => { if (current) setStatus(s); })
      .catch(e => { if (current) setError(messageOf(e)); });
    // Der Abgleich im Hintergrund meldet jeden Schritt.
    const off = useStore.subscribe((state, previous) => {
      if (state.cloudStatus && state.cloudStatus !== previous.cloudStatus) setStatus(state.cloudStatus);
    });
    return () => { current = false; off(); };
  }, []);

  const run = async (label: string, action: () => Promise<string | void>) => {
    setBusy(label); setError(""); setNotice("");
    try { const done = await action(); if (done) setNotice(done); }
    catch (e) { setError(messageOf(e)); }
    finally { setBusy(""); }
  };
  const copySql = () => run("sql", async () => {
    const sql = await (await getBackend()).cloudSchema();
    await navigator.clipboard.writeText(sql);
    return "SQL kopiert. Jetzt in Supabase unter „SQL Editor“ einfügen und auf „Run“ klicken.";
  });
  const open = (target: string) => void getBackend().then(b => b.openUrl(target))
    .catch(() => setError("Die Seite konnte nicht geöffnet werden. Bitte Internetverbindung und Standardbrowser prüfen."));

  if (!status) return <div className="setting-card account"><p className="local-scan" role="status"><span className="spinner" aria-hidden="true" />Konto wird geprüft …</p>{error && <p className="local-error">{error}</p>}</div>;
  return <>
    {!isDesktop && <p className="muted">Vorschau im Browser: Das Konto ist hier nur eine Demo ohne echte Anmeldung.</p>}
    {body(status)}
    {error && <p className="local-error" role="alert">{error}</p>}
    {notice && <p className="settings-notice" role="status">{notice}</p>}
  </>;

  function body(s: CloudStatus) {
    if (!s.configured || editProject) return setup(s);
    if (!s.signed_in) return signIn(s);
    return signedIn(s);
  }

  function setup(s: CloudStatus) {
    const connect = () => run("connect", async () => {
      const next = await (await getBackend()).cloudConfigure(url, key);
      setStatus(next); setKey(""); setEditProject(false);
      return "Projekt verbunden. Jetzt ein Konto anlegen oder anmelden.";
    });
    return <div className="setting-card account">
      <h4><Cloud aria-hidden="true" /> Konto einrichten</h4>
      <p>Mit einem Konto sind Gespräche, Gedächtnis, Notizen, Aufgaben und gelernte Fähigkeiten auf jedem PC da und gehen nicht verloren. Gespeichert wird in deinem eigenen, kostenlosen Supabase-Projekt.</p>
      <ol className="account-steps">
        <li>Auf supabase.com ein kostenloses Konto und ein neues Projekt anlegen (Region Frankfurt passt gut).</li>
        <li>„SQL kopieren“, in Supabase links <strong>SQL Editor</strong> öffnen, einfügen und <strong>Run</strong> klicken.</li>
        <li>Unter <strong>Project Settings → API</strong> die Projekt-Adresse und den öffentlichen Schlüssel (<em>anon</em> oder <em>publishable</em>) kopieren und hier einfügen.</li>
      </ol>
      <div className="setting-actions">
        <button type="button" onClick={() => open(SUPABASE_NEW)}>supabase.com öffnen ↗</button>
        <button type="button" disabled={!!busy} onClick={() => void copySql()}>SQL kopieren</button>
      </div>
      <label>Projekt-Adresse<input value={url} onChange={e => setUrl(e.target.value)} placeholder="https://abcdefgh.supabase.co" autoComplete="off" spellCheck={false} /></label>
      <label>Öffentlicher Schlüssel<input type="password" value={key} onChange={e => setKey(e.target.value)} placeholder="sb_publishable_… oder eyJ…" autoComplete="off" spellCheck={false} /></label>
      <p className="muted">Nie den geheimen Schlüssel (<em>service_role</em> oder <em>sb_secret_…</em>) eintragen; James lehnt ihn ab. Der öffentliche Schlüssel ist ungefährlich: Jede Person sieht nur ihre eigenen Daten.</p>
      <div className="setting-actions">
        <button type="button" className="primary" disabled={!!busy || !url.trim() || !key.trim()} onClick={() => void connect()}>{busy === "connect" ? "Prüfe …" : "Projekt verbinden"}</button>
        {editProject && <button type="button" disabled={!!busy} onClick={() => setEditProject(false)}>Abbrechen</button>}
        {s.configured && !s.builtin && editProject && <button type="button" className="link-btn" disabled={!!busy} onClick={() => void run("reset", async () => { setStatus(await (await getBackend()).cloudReset()); setEditProject(false); return "Projekt getrennt."; })}>Projekt trennen</button>}
      </div>
      <details><summary>Tipp: Bestätigungs-Mail</summary><p>Supabase schickt nach dem Registrieren eine Bestätigungs-Mail und erlaubt davon nur wenige pro Stunde. Wer das Projekt nur für sich und die Familie nutzt, kann unter <strong>Authentication → Sign In / Providers → Email</strong> „Confirm email“ ausschalten. Dann ist man nach dem Registrieren sofort angemeldet.</p></details>
    </div>;
  }

  function signIn(s: CloudStatus) {
    const submit = () => run("auth", async () => {
      const problem = emailProblem(email) || (mode === "up" ? passwordProblem(password, repeat) : password ? "" : "Bitte das Passwort eingeben.");
      if (problem) throw new Error(problem);
      const b = await getBackend();
      if (mode === "up") {
        const result = await b.cloudSignUp(email, password);
        setPassword(""); setRepeat("");
        if (result.confirm) { setMode("in"); return "Konto angelegt. Bitte den Link in der Bestätigungs-Mail öffnen und dich dann hier anmelden."; }
        setStatus(await b.cloudStatus());
        return "Konto angelegt und angemeldet. James gleicht jetzt ab.";
      }
      setStatus(await b.cloudSignIn(email, password));
      setPassword("");
      return "Angemeldet. James gleicht jetzt ab.";
    });
    return <div className="setting-card account">
      <h4><CloudOff aria-hidden="true" /> {mode === "up" ? "Konto anlegen" : "Anmelden"} <span className="connection">{projectHost(s.url)}</span></h4>
      <div className="segmented" role="radiogroup" aria-label="Anmelden oder Konto anlegen">
        <button type="button" role="radio" aria-checked={mode === "in"} onClick={() => { setMode("in"); setError(""); }}>Anmelden</button>
        <button type="button" role="radio" aria-checked={mode === "up"} onClick={() => { setMode("up"); setError(""); }}>Neues Konto</button>
      </div>
      <form className="account-form" onSubmit={e => { e.preventDefault(); void submit(); }}>
        <label>E-Mail<input type="email" value={email} onChange={e => setEmail(e.target.value)} autoComplete="username" required /></label>
        <label>Passwort<input type="password" value={password} onChange={e => setPassword(e.target.value)} autoComplete={mode === "up" ? "new-password" : "current-password"} required /></label>
        {mode === "up" && <label>Passwort wiederholen<input type="password" value={repeat} onChange={e => setRepeat(e.target.value)} autoComplete="new-password" required /></label>}
        {mode === "up" && <p className="muted">Mindestens 8 Zeichen. Was schon auf diesem PC liegt, kommt nach der Anmeldung ins Konto.</p>}
        <div className="setting-actions">
          <button type="submit" className="primary" disabled={!!busy}>{busy === "auth" ? "Bitte warten …" : mode === "up" ? "Konto anlegen" : "Anmelden"}</button>
          {!s.builtin && <button type="button" className="link-btn" disabled={!!busy} onClick={() => { setUrl(s.url); setEditProject(true); setError(""); setNotice(""); }}>Anderes Projekt</button>}
        </div>
      </form>
    </div>;
  }

  function signedIn(s: CloudStatus) {
    const b = getBackend();
    return <div className="setting-card account">
      <h4><Cloud aria-hidden="true" /> Angemeldet <span className="connection">{s.email}</span></h4>
      <p className="account-state" role="status">
        {s.syncing ? <><span className="spinner" aria-hidden="true" />Gleicht ab …</>
          : s.error ? <><span className="local-error">{s.error}</span>{s.error.includes("SQL") && <button type="button" disabled={!!busy} onClick={() => void copySql()}>SQL kopieren</button>}</>
          : <>{lastSyncText(s.last_sync)}{s.pending > 0 ? ` · ${s.pending} Änderung${s.pending === 1 ? "" : "en"} warten` : ""}</>}
      </p>
      <p className="muted">Auf diesem PC: {storedSummary(s.stored)}.</p>
      <label className="check"><input type="checkbox" checked={s.auto} disabled={!!busy} onChange={e => { const on = e.target.checked; void run("auto", async () => { setStatus(await (await b).cloudSetAuto(on)); }); }} /> Automatisch abgleichen (kurz nach Änderungen und alle 5 Minuten)</label>
      <div className="setting-actions">
        <button type="button" className="primary" disabled={!!busy || s.syncing} onClick={() => void run("sync", async () => { const next = await (await b).cloudSync(); setStatus(next); return next.summary || "Abgeglichen."; })}><RefreshCw aria-hidden="true" /> Jetzt abgleichen</button>
        <button type="button" disabled={!!busy} onClick={() => void run("out", async () => { setStatus(await (await b).cloudSignOut()); setConfirmDelete(false); return "Abgemeldet. Alles bleibt auf diesem PC und im Konto."; })}>Abmelden</button>
      </div>
      <details className="account-danger"><summary>Konto löschen</summary>
        <p>Löscht das Konto und alles, was darin gespeichert ist, endgültig. Auf diesem PC bleibt alles erhalten.</p>
        {!confirmDelete ? <button type="button" className="danger" disabled={!!busy} onClick={() => setConfirmDelete(true)}>Konto löschen …</button>
          : <div className="setting-actions"><button type="button" className="danger" disabled={!!busy} onClick={() => void run("delete", async () => { setStatus(await (await b).cloudDeleteAccount()); setConfirmDelete(false); return "Konto gelöscht. Auf diesem PC ist alles noch da."; })}>{busy === "delete" ? "Lösche …" : "Ja, endgültig löschen"}</button>
            <button type="button" disabled={!!busy} onClick={() => setConfirmDelete(false)}>Abbrechen</button></div>}
      </details>
    </div>;
  }
}
