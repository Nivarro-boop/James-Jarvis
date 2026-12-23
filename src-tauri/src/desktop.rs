use crate::events::UiEvent;
use crate::host::{Host, WindowAction};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter as _, Manager,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn register_hotkey(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    if hotkey.trim().is_empty() {
        return Ok(());
    }
    app.global_shortcut()
        .on_shortcut(hotkey, |app, _, event| {
            if event.state == ShortcutState::Pressed {
                show(app);
            }
        })
        .map_err(|e| format!("Hotkey konnte nicht registriert werden: {e}"))
}

pub fn update_hotkey(app: &AppHandle, old: &str, new: &str) -> Result<(), String> {
    if old == new {
        return Ok(());
    }
    register_hotkey(app, new)?;
    if !old.trim().is_empty() {
        let _ = app.global_shortcut().unregister(old);
    }
    Ok(())
}

pub fn set_autostart(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let manager = app.autolaunch();
    if enabled {
        manager.enable()
    } else {
        manager.disable()
    }
    .map_err(|e| format!("Autostart: {e}"))
}

pub fn setup(app: &AppHandle, hotkey: &str) -> Result<(), Box<dyn std::error::Error>> {
    let show_item = MenuItem::with_id(app, "show", "James öffnen", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Beenden", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &quit_item])?;
    TrayIconBuilder::new()
        .icon(tauri::include_image!("icons/tray.png"))
        .tooltip("James")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show(app),
            "quit" => app.exit(0),
            _ => (),
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        })
        .build(app)?;
    if let Some(window) = app.get_webview_window("main") {
        #[cfg(windows)]
        let _ = window_vibrancy::apply_acrylic(&window, Some((16, 22, 32, 190)));
        let w = window.clone();
        window.on_window_event(move |event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if let Some(state) = w.try_state::<crate::AppState>() {
                    state.wallet.cancel(None);
                    state.mini.cancel(None);
                    let _ = crate::mini_dock::restore(&w, &state);
                }
                let _ = w.hide();
            }
        });
    }
    // A shortcut can already be taken by another app; the window and tray remain usable.
    if let Err(e) = register_hotkey(app, hotkey) {
        eprintln!("{e}");
    }
    Ok(())
}

/// Windows-Benachrichtigung, auch wenn das Fenster verborgen ist (Erinnerungen, Routinen).
pub fn notify(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Host der Tauri-App: Ereignisse gehen als Tauri-Event "jarvis" an das Fenster "main".
pub struct TauriHost(pub AppHandle);

impl Host for TauriHost {
    fn emit(&self, event: UiEvent) {
        let _ = self.0.emit_to("main", "jarvis", event);
    }

    fn notify(&self, title: &str, body: &str) {
        notify(&self.0, title, body);
    }

    fn window(&self, action: WindowAction) {
        let Some(w) = self.0.get_webview_window("main") else {
            return;
        };
        match action {
            WindowAction::Show => show(&self.0),
            WindowAction::Minimize => {
                let _ = w.minimize();
            }
            WindowAction::ToggleMaximize => {
                let _ = if w.is_maximized().unwrap_or(false) {
                    w.unmaximize()
                } else {
                    w.maximize()
                };
            }
            WindowAction::Hide => {
                let _ = w.hide();
            }
            WindowAction::Close => {
                let _ = w.close();
            }
        }
    }

    fn update_hotkey(&self, old: &str, new: &str) -> Result<(), String> {
        update_hotkey(&self.0, old, new)
    }

    fn set_autostart(&self, enabled: bool) -> Result<(), String> {
        set_autostart(&self.0, enabled)
    }
}
