use crate::{
    mini::{Api, Controller, Session, Target, Task, View},
    tools::system::mini_desktop::{windows, Windows},
    AppState, BusyReset,
};
use std::sync::{atomic::Ordering, Arc};
use tauri::State;

fn allowed(state: &AppState) -> Result<(), String> {
    let settings = state.settings.lock().unwrap();
    if !settings.setup_done || !settings.tool_permissions.pc {
        return Err("Aktiviere das Recht „PC“ in den Datenschutzeinstellungen.".into());
    }
    Ok(())
}

fn reserve(state: &AppState) -> Result<BusyReset, String> {
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("Beende zuerst den anderen laufenden Auftrag.".into());
    }
    let guard = BusyReset(state.busy.clone());
    allowed(state)?;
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
    let controller = state.mini.clone();
    let stop = controller.begin(&session_id).map_err(|e| e.to_string())?;
    controller.expire(session_id.clone(), stop.clone());
    let result = stop
        .until(Session::preview(Arc::new(Windows), window_id))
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
    task: Option<Task>,
) -> Result<View, String> {
    let _guard = reserve(&state)?;
    let key = state
        .secrets
        .get("openai_api_key")
        .ok_or("Hinterlege einen OpenAI-API-Schlüssel in den Einstellungen.")?;
    let api = Api {
        client: &state.http,
        key: &key,
        #[cfg(test)]
        fixture: None,
    };
    let (stop, mut session) = state
        .mini
        .checkout(&session_id, &ticket)
        .map_err(|e| e.to_string())?;
    let result = stop
        .until(session.advance(Arc::new(Windows), &api, &stop, task))
        .await;
    finish(&state.mini, &session_id, &stop, result.map(|_| session))
}

#[tauri::command]
pub fn mini_cancel(state: State<'_, AppState>, session_id: String) {
    state.mini.cancel(Some(&session_id));
}
