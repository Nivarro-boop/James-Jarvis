use crate::{
    agent::providers::{local::LocalProvider, Chunk, Msg, Provider, Turn},
    mini::{Brain, Controller, Desktop, Practice, Session, Target, Task, View, PRACTICE},
    tools::system::mini_desktop::{windows, Windows},
    AppState, BusyReset,
};
use std::sync::{atomic::Ordering, Arc};
use tauri::State;

// Nur das lokal konfigurierte, schon installierte Modell ist zulässig.
// Kein Provider-Routing, keine Schlüssel, keine Server (auch kein localhost).
fn local_file(state: &AppState) -> Option<String> {
    let mut file = state.settings.lock().unwrap().model_for("local");
    if file.is_empty() {
        file = crate::engine::STANDARD_FILE.into();
    }
    crate::engine::model_path(&file)
        .filter(|p| p.is_file())
        .map(|_| file)
}

#[async_trait::async_trait]
impl Brain for LocalProvider {
    async fn generate(&self, system: &'static str, input: String) -> anyhow::Result<String> {
        let messages = [Msg::user(input)];
        let turn = Turn {
            system,
            messages: &messages,
            tools: &[],
        };
        let mut text = String::new();
        let mut unexpected = false;
        self.run(turn, &mut |chunk| match chunk {
            Chunk::Text(s) => text.push_str(&s),
            Chunk::Done => {}
            _ => unexpected = true,
        })
        .await?;
        anyhow::ensure!(
            !unexpected,
            "Die lokale KI lieferte keinen gültigen Hinweis."
        );
        Ok(text)
    }
}

fn allowed(state: &AppState) -> Result<(), String> {
    let settings = state.settings.lock().unwrap();
    if !settings.tool_permissions.pc {
        return Err("Aktiviere das Recht „PC“ in den Datenschutzeinstellungen.".into());
    }
    Ok(())
}

fn reserve(state: &AppState) -> Result<BusyReset, String> {
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("Beende zuerst den anderen laufenden Auftrag.".into());
    }
    let guard = BusyReset(state.busy.clone());
    Ok(guard)
}

#[tauri::command]
pub fn mini_windows(state: State<'_, AppState>) -> Result<Vec<Target>, String> {
    allowed(&state)?;
    Ok(windows())
}

#[tauri::command]
pub async fn mini_preview(
    state: State<'_, AppState>,
    session_id: String,
    window_id: String,
) -> Result<View, String> {
    let _guard = reserve(&state)?;
    let desktop: Arc<dyn Desktop> = if window_id == PRACTICE {
        Arc::new(Practice::default())
    } else {
        allowed(&state)?;
        Arc::new(Windows)
    };
    let controller = state.mini.clone();
    let stop = controller.begin(&session_id).map_err(|e| e.to_string())?;
    controller.expire(session_id.clone(), stop.clone());
    let result = stop
        .until(Session::preview(desktop, window_id, local_file(&state)))
        .await;
    finish(&controller, &session_id, &stop, result)
}

fn finish(
    controller: &Controller,
    id: &str,
    stop: &crate::mini::Stop,
    result: anyhow::Result<Session>,
) -> Result<View, String> {
    match result.and_then(|session| controller.publish(id, stop, session)) {
        Ok(view) => Ok(view),
        Err(error) => {
            controller.cancel(Some(id));
            Err(error.to_string())
        }
    }
}

#[tauri::command]
pub async fn mini_step(
    state: State<'_, AppState>,
    session_id: String,
    ticket: String,
    task: Task,
) -> Result<View, String> {
    let _guard = reserve(&state)?;
    let local = local_file(&state).map(|file| LocalProvider { file });
    let (stop, mut session) = state
        .mini
        .checkout(&session_id, &ticket)
        .map_err(|e| e.to_string())?;
    if !session.is_practice() {
        if let Err(message) = allowed(&state) {
            state.mini.cancel(Some(&session_id));
            return Err(message);
        }
    }
    let result = stop
        .until(session.advance(local.as_ref().map(|model| model as &dyn Brain), &stop, task))
        .await;
    finish(&state.mini, &session_id, &stop, result.map(|_| session))
}

#[tauri::command]
pub fn mini_cancel(state: State<'_, AppState>, session_id: String) {
    state.mini.cancel(Some(&session_id));
}
