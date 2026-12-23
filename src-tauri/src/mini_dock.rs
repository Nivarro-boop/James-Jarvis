//! Kleine, verschiebbare Ansicht im selben WebView. Der Aufrufer kann nur den
//! festen Mini-Modus ein- oder ausschalten, keine beliebigen Fenster verändern.
use crate::AppState;
use anyhow::{ensure, Context, Result};
use tauri::{LogicalSize, Manager, PhysicalPosition, PhysicalSize, State, WebviewWindow};

#[derive(Clone, Copy)]
pub struct Layout {
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    maximized: bool,
    on_top: bool,
}

impl Layout {
    fn restore(&self, window: &WebviewWindow) -> Result<()> {
        window.set_always_on_top(self.on_top)?;
        if window.is_maximized()? {
            window.unmaximize()?;
        }
        let minimum = window
            .config()
            .app
            .windows
            .iter()
            .find(|config| config.label == window.label())
            .and_then(|config| Some(LogicalSize::new(config.min_width?, config.min_height?)));
        window.set_min_size(minimum)?;
        window.set_position(self.position)?;
        window.set_size(self.size)?;
        if self.maximized {
            window.maximize()?;
        }
        Ok(())
    }
}

pub fn restore(window: &WebviewWindow, state: &AppState) -> Result<()> {
    let mut slot = state.mini_layout.lock().unwrap();
    if let Some(layout) = *slot {
        layout.restore(window)?;
        *slot = None;
    }
    Ok(())
}

fn pin(window: &WebviewWindow, state: &AppState) -> Result<()> {
    let mut slot = state.mini_layout.lock().unwrap();
    if slot.is_some() {
        return Ok(());
    }
    ensure!(!window.is_fullscreen()?, "Beende zuerst den Vollbildmodus.");
    let monitor = window
        .current_monitor()?
        .context("Bildschirm nicht verfügbar.")?;
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let px = |distance: f64| (distance * scale).round() as u32;
    let padding = px(15.0);
    let width = px(422.0);
    let height = px(755.0).min(area.size.height.saturating_sub(2 * padding));
    ensure!(
        area.size.width > width + 2 * padding && height >= px(440.0),
        "Der Bildschirm ist zu klein für die angeheftete Ansicht."
    );
    let x = area.position.x + (area.size.width - width - padding) as i32;
    let y = area.position.y + padding as i32;
    let maximized = window.is_maximized()?;
    let on_top = window.is_always_on_top()?;
    if maximized {
        window.unmaximize()?;
    }
    let previous = Layout {
        position: window.outer_position()?,
        size: window.inner_size()?,
        maximized,
        on_top,
    };
    *slot = Some(previous);
    let changed = (|| -> Result<()> {
        window.set_min_size(Some(LogicalSize::new(360.0, 440.0)))?;
        window.set_size(PhysicalSize::new(width, height))?;
        window.set_position(PhysicalPosition::new(x, y))?;
        window.set_always_on_top(true)?;
        Ok(())
    })();
    if changed.is_err() && previous.restore(window).is_ok() {
        *slot = None;
    }
    changed
}

#[tauri::command]
pub fn mini_dock(
    window: WebviewWindow,
    state: State<'_, AppState>,
    pinned: bool,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Diese Ansicht gehört nur zum Hauptfenster.".into());
    }
    let result = if pinned {
        pin(&window, &state)
    } else {
        restore(&window, &state)
    };
    result.map_err(|error| error.to_string())
}
