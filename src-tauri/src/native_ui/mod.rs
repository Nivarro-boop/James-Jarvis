//! Native Oberfläche mit Slint: dasselbe James, aber ohne WebView.
//! Der Kern meldet alles über `UiEvent`; hier wird daraus der Zustand des Slint-Fensters.
//! Stand und offene Teile: docs/NATIVE-OBERFLAECHE.md.

mod markdown;

slint::include_modules!();

use crate::events::UiEvent;
use crate::host::{Host, HostRef, WindowAction};
use crate::AppState;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// Ordner von Einstellungen, Schlüsseln und Datenbank; derselbe wie bei der Tauri-App.
fn config_dir() -> anyhow::Result<std::path::PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("JAMES_NATIVE_PROFILE") {
        let path = std::path::PathBuf::from(path);
        anyhow::ensure!(
            path.is_absolute(),
            "JAMES_NATIVE_PROFILE braucht einen absoluten Pfad."
        );
        return Ok(path);
    }
    let base = dirs::config_dir()
        .ok_or_else(|| anyhow::anyhow!("Kein Ordner für Einstellungen gefunden."))?;
    Ok(base.join("local.jarvis.assistant"))
}

struct SlintHost {
    ui: slint::Weak<AppWindow>,
}

impl Host for SlintHost {
    fn emit(&self, event: UiEvent) {
        let _ = self.ui.upgrade_in_event_loop(move |ui| {
            VIEW.with(|view| view.borrow_mut().apply(&ui, event));
        });
    }

    fn notify(&self, title: &str, body: &str) {
        // Windows-Mitteilungen ohne Tauri kommen in Etappe 6; bis dahin zeigt das Fenster den Hinweis.
        let text = format!("{title}: {body}");
        let _ = self.ui.upgrade_in_event_loop(move |ui| {
            ui.set_notice_text(text.into());
        });
    }

    fn window(&self, action: WindowAction) {
        let _ = self.ui.upgrade_in_event_loop(move |ui| {
            let window = ui.window();
            match action {
                WindowAction::Show => {
                    let _ = ui.show();
                    window.set_minimized(false);
                }
                WindowAction::Minimize => window.set_minimized(true),
                WindowAction::ToggleMaximize => window.set_maximized(!window.is_maximized()),
                WindowAction::Hide => {
                    let _ = ui.hide();
                }
                WindowAction::Close => {
                    let _ = slint::quit_event_loop();
                }
            }
        });
    }

    fn update_hotkey(&self, old: &str, new: &str) -> Result<(), String> {
        if old == new {
            return Ok(());
        }
        Err("Globale Tastenkürzel sind in der nativen Vorschau noch nicht verfügbar.".into())
    }

    fn set_autostart(&self, _enabled: bool) -> Result<(), String> {
        Err("Autostart ist in der nativen Vorschau noch nicht verfügbar.".into())
    }
}

struct StreamingReply {
    turn: u64,
    row: usize,
    text: String,
}

enum Confirmation {
    Tool {
        id: String,
        title: String,
        detail: String,
    },
    Link(reqwest::Url),
    DeleteConversation(i64),
}

/// Zustand der Ansicht; lebt nur im Oberflächen-Thread.
#[derive(Default)]
struct View {
    messages: Rc<VecModel<ChatItem>>,
    activities: Rc<VecModel<ActivityItem>>,
    activity_ids: Vec<String>,
    streaming: Option<StreamingReply>,
    stream_timer: slint::Timer,
    scroll_timer: slint::Timer,
    confirms: VecDeque<Confirmation>,
}

thread_local! {
    /// Der Kern, für Ereignisse, die neue Einstellungen zeigen.
    static APP: RefCell<Option<Arc<AppState>>> = const { RefCell::new(None) };
    static VIEW: RefCell<View> = RefCell::new(View::default());
}

fn segments(text: &str) -> ModelRc<Segment> {
    let parts = markdown::split(text)
        .into_iter()
        .map(|part| match part {
            markdown::Part::Code(code) => Segment {
                code: true,
                rich: Default::default(),
                plain: code.into(),
            },
            markdown::Part::Text(text) => Segment {
                code: false,
                rich: slint::StyledText::from_markdown(&markdown::escape_html(&text))
                    .unwrap_or_else(|_| slint::StyledText::from_plain_text(&text)),
                plain: text.into(),
            },
        })
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(parts))
}

fn assistant_item(text: &str, streaming: bool, note: &str) -> ChatItem {
    ChatItem {
        user: false,
        segments: segments(text),
        text: text.into(),
        streaming,
        note: note.into(),
    }
}

fn mode_for(state: &str) -> &'static str {
    match state {
        "listening" | "hearing" => "listening",
        "transcribing" | "thinking" => "thinking",
        "speaking" => "speaking",
        _ => "idle",
    }
}

impl View {
    fn apply(&mut self, ui: &AppWindow, event: UiEvent) {
        match event {
            UiEvent::State { state } => {
                ui.set_mode(mode_for(&state).into());
                let busy = state != "idle";
                ui.set_busy(busy);
                ui.set_status_text(
                    match state.as_str() {
                        "thinking" => "James denkt nach …",
                        "transcribing" => "James schreibt mit …",
                        "listening" | "hearing" => "James hört zu …",
                        _ => "",
                    }
                    .into(),
                );
                if !busy {
                    self.finish_streaming();
                    self.scroll(ui);
                }
            }
            UiEvent::UserText { text, .. } => {
                self.finish_streaming();
                self.activities.clear();
                self.activity_ids.clear();
                self.messages.push(ChatItem {
                    user: true,
                    segments: ModelRc::default(),
                    text: text.into(),
                    streaming: false,
                    note: SharedString::default(),
                });
                self.scroll(ui);
            }
            UiEvent::AssistantDelta { turn, text } => {
                self.append_delta(turn, &text);
                // Das Modell kann mehr Textstücke liefern, als das Fenster zeichnen kann.
                if !self.stream_timer.running() {
                    let weak = ui.as_weak();
                    self.stream_timer.start(
                        slint::TimerMode::SingleShot,
                        Duration::from_millis(32),
                        move || {
                            if let Some(ui) = weak.upgrade() {
                                VIEW.with(|view| {
                                    let view = view.borrow();
                                    if let Some(reply) = &view.streaming {
                                        view.messages.set_row_data(
                                            reply.row,
                                            assistant_item(&reply.text, true, ""),
                                        );
                                        view.scroll(&ui);
                                    }
                                });
                            }
                        },
                    );
                }
            }
            UiEvent::AssistantDone { turn, text } => {
                self.complete_reply(turn, &text);
                self.scroll(ui);
            }
            UiEvent::ConversationCleared => {
                self.streaming = None;
                self.stream_timer.stop();
                self.scroll_timer.stop();
                self.messages.clear();
                self.activities.clear();
                self.activity_ids.clear();
                self.confirms
                    .retain(|confirm| !matches!(confirm, Confirmation::Tool { .. }));
                self.show_confirm(ui);
                ui.invoke_scroll_to_end();
            }
            UiEvent::Activity {
                id, label, status, ..
            } => {
                let item = ActivityItem {
                    label: label.into(),
                    status: status.into(),
                };
                match self.activity_ids.iter().position(|known| *known == id) {
                    Some(row) => self.activities.set_row_data(row, item),
                    None => {
                        self.activity_ids.push(id);
                        self.activities.push(item);
                    }
                }
            }
            UiEvent::Confirm {
                id, title, detail, ..
            } => {
                self.confirms
                    .push_back(Confirmation::Tool { id, title, detail });
                self.show_confirm(ui);
            }
            UiEvent::ConfirmResolved { id } => {
                self.confirms.retain(|confirm| {
                    !matches!(confirm, Confirmation::Tool { id: open, .. } if *open == id)
                });
                self.show_confirm(ui);
            }
            UiEvent::Error { message } => ui.set_error_text(message.into()),
            UiEvent::SettingsChanged => APP.with(|app| {
                if let Some(state) = app.borrow().as_ref() {
                    show_settings(ui, state);
                }
            }),
            UiEvent::Panel { title, .. } => ui.set_notice_text(
                format!("Die Ansicht „{title}“ ist in der nativen Vorschau noch nicht verfügbar.")
                    .into(),
            ),
            UiEvent::Reminder { text, late, .. } => ui.set_notice_text(
                if late {
                    format!("Verpasste Erinnerung: {text}")
                } else {
                    format!("Erinnerung: {text}")
                }
                .into(),
            ),
            UiEvent::Routine { prompt, text, .. } => {
                let title: String = prompt.chars().take(40).collect();
                self.messages
                    .push(assistant_item(&text, false, &format!("Routine: {title}")));
                self.scroll(ui);
            }
            _ => {}
        }
    }

    /// Zeigt ein gespeichertes Gespräch an Stelle des aktuellen.
    fn load(&mut self, ui: &AppWindow, lines: Vec<(String, String)>) {
        self.streaming = None;
        self.stream_timer.stop();
        self.activities.clear();
        self.activity_ids.clear();
        let items = lines
            .into_iter()
            .map(|(role, text)| {
                if role == "user" {
                    ChatItem {
                        user: true,
                        segments: ModelRc::default(),
                        text: text.into(),
                        streaming: false,
                        note: SharedString::default(),
                    }
                } else {
                    assistant_item(&text, false, "")
                }
            })
            .collect::<Vec<_>>();
        self.messages.set_vec(items);
        ui.invoke_scroll_to_end();
        self.scroll(ui);
    }

    fn append_delta(&mut self, turn: u64, text: &str) {
        if let Some(reply) = self.streaming.as_mut().filter(|reply| reply.turn == turn) {
            reply.text.push_str(text);
            return;
        }
        self.finish_streaming();
        let row = self.messages.row_count();
        self.messages.push(assistant_item("", true, ""));
        self.streaming = Some(StreamingReply {
            turn,
            row,
            text: text.into(),
        });
    }

    fn complete_reply(&mut self, turn: u64, text: &str) {
        let item = assistant_item(text, false, "");
        if self
            .streaming
            .as_ref()
            .is_some_and(|reply| reply.turn == turn)
        {
            if let Some(reply) = self.streaming.take() {
                self.stream_timer.stop();
                self.messages.set_row_data(reply.row, item);
            }
        } else {
            self.finish_streaming();
            self.messages.push(item);
        }
    }

    fn finish_streaming(&mut self) {
        self.stream_timer.stop();
        if let Some(reply) = self.streaming.take() {
            self.messages
                .set_row_data(reply.row, assistant_item(&reply.text, false, ""));
        }
    }

    fn show_confirm(&self, ui: &AppWindow) {
        let (title, detail, action) = match self.confirms.front() {
            Some(Confirmation::Tool { title, detail, .. }) => {
                (title.as_str(), detail.clone(), "Erlauben")
            }
            Some(Confirmation::Link(url)) => (
                "Link öffnen?",
                format!(
                    "Dieser lange Link kann Gesprächsinhalte an {} übertragen.",
                    url.host_str().unwrap_or_default()
                ),
                "Öffnen",
            ),
            Some(Confirmation::DeleteConversation(_)) => (
                "Gespräch löschen?",
                "Der gespeicherte Verlauf dieses Gesprächs wird gelöscht.".into(),
                "Löschen",
            ),
            None => {
                ui.set_confirm_open(false);
                return;
            }
        };
        ui.set_confirm_title(title.into());
        ui.set_confirm_detail(detail.into());
        ui.set_confirm_action(action.into());
        ui.set_confirm_open(true);
    }

    /// Erst nach dem nächsten Layout ist die neue Höhe bekannt.
    fn scroll(&self, ui: &AppWindow) {
        if self.scroll_timer.running() {
            return;
        }
        let weak = ui.as_weak();
        self.scroll_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(16),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.invoke_follow_latest();
                }
            },
        );
    }
}

fn model_label(provider: &str) -> (&'static str, bool) {
    match provider {
        "chatgpt" => ("ChatGPT", false),
        "openai" => ("OpenAI", false),
        "anthropic" => ("Claude", false),
        "gemini" => ("Gemini", false),
        "local" => ("KI auf diesem PC", true),
        "ollama" => ("Ollama", true),
        "lmstudio" => ("LM Studio", true),
        "mock" => ("Demo", true),
        _ => ("", false),
    }
}

fn show_settings(ui: &AppWindow, state: &AppState) {
    let settings = state.settings.lock().unwrap().clone();
    let (name, local) = model_label(&settings.provider);
    ui.set_model_name(name.into());
    ui.set_model_local(local);
    ui.set_user_name(settings.user_name.into());
    ui.set_setup_hint(!settings.setup_done && settings.provider != "mock");
}

/// Füllt die Liste einer Seitenansicht aus der Datenbank.
fn load_page(ui: &AppWindow, state: &AppState, page: &str) -> Result<(), String> {
    match page {
        "history" => {
            let rows = state.db.list_conversations().map_err(|e| e.to_string())?;
            let items = rows
                .iter()
                .map(|row| HistoryItem {
                    id: row["id"].as_i64().unwrap_or_default().to_string().into(),
                    title: row["title"].as_str().unwrap_or_default().into(),
                    updated: short_time(row["updated"].as_str().unwrap_or_default()).into(),
                })
                .collect::<Vec<_>>();
            ui.set_history(ModelRc::new(VecModel::from(items)));
        }
        "memory" => {
            let facts = state.db.list_memory().map_err(|e| e.to_string())?;
            let items = facts
                .into_iter()
                .map(|(id, fact)| MemoryItem {
                    id: id.to_string().into(),
                    fact: fact.into(),
                })
                .collect::<Vec<_>>();
            ui.set_memories(ModelRc::new(VecModel::from(items)));
        }
        _ => {}
    }
    Ok(())
}

/// „2026-12-11T19:04:05…“ wird „11.12.2026 19:04“; anderes bleibt, wie es ist.
fn short_time(stamp: &str) -> String {
    let date = stamp.get(..10).unwrap_or(stamp);
    let time = stamp.get(11..16).unwrap_or("");
    let parts: Vec<&str> = date.split('-').collect();
    match parts.as_slice() {
        [y, m, d] if y.len() == 4 => format!("{d}.{m}.{y} {time}").trim_end().to_string(),
        _ => stamp.to_string(),
    }
}

pub fn run() {
    if let Err(error) = try_run() {
        let message = format!("James konnte nicht starten: {error:#}");
        eprintln!("{message}");
        #[cfg(all(windows, not(debug_assertions)))]
        {
            use windows::core::{w, PCWSTR};
            use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
            let message: Vec<u16> = message.encode_utf16().chain([0]).collect();
            unsafe {
                MessageBoxW(
                    None,
                    PCWSTR(message.as_ptr()),
                    w!("James"),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}

fn try_run() -> anyhow::Result<()> {
    let ui = AppWindow::new()?;
    VIEW.with(|view| {
        let view = view.borrow();
        ui.set_messages(ModelRc::from(view.messages.clone()));
        ui.set_activities(ModelRc::from(view.activities.clone()));
    });

    let host: HostRef = Arc::new(SlintHost { ui: ui.as_weak() });
    let dir = config_dir()?;
    let state = Arc::new(AppState::new(host, dir)?);
    crate::start_background(&state);
    show_settings(&ui, &state);
    if !state.startup_warnings.is_empty() {
        ui.set_notice_text(state.startup_warnings.join("\n\n").into());
    }

    {
        let state = state.clone();
        let weak = ui.as_weak();
        ui.on_send(move |text| {
            let Some(ui) = weak.upgrade() else { return };
            let text = text.trim().to_string();
            if text.is_empty()
                || ui.get_busy()
                || ui.get_confirm_open()
                || !ui.get_page().is_empty()
            {
                return;
            }
            ui.set_error_text(SharedString::default());
            match crate::send_message_core(&state, text, None, None) {
                Ok(()) => {
                    ui.set_draft(SharedString::default());
                    ui.set_busy(true);
                }
                Err(error) => ui.set_error_text(error.into()),
            }
        });
    }
    {
        let state = state.clone();
        ui.on_stop(move || crate::cancel_turn_core(&state));
    }
    {
        let state = state.clone();
        let weak = ui.as_weak();
        ui.on_new_conversation(move || {
            let (state, weak) = (state.clone(), weak.clone());
            crate::runtime::spawn(async move {
                if let Err(error) = crate::clear_history_core(&state).await {
                    let _ = weak.upgrade_in_event_loop(move |ui| ui.set_error_text(error.into()));
                }
            });
        });
    }
    {
        let state = state.clone();
        let weak = ui.as_weak();
        ui.on_confirm(move |approved| {
            let Some(ui) = weak.upgrade() else { return };
            let action = VIEW.with(|view| {
                let mut view = view.borrow_mut();
                let action = view.confirms.pop_front();
                view.show_confirm(&ui);
                action
            });
            let result = match action {
                Some(Confirmation::Tool { id, .. }) => {
                    crate::resolve_confirm_core(&state, id, approved)
                }
                Some(Confirmation::Link(url)) if approved => {
                    open::that(url.as_str()).map_err(|error| error.to_string())
                }
                Some(Confirmation::DeleteConversation(id)) if approved => {
                    crate::delete_conversation_core(&state, id)
                        .and_then(|_| load_page(&ui, &state, "history"))
                }
                _ => Ok(()),
            };
            if let Err(error) = result {
                ui.set_error_text(error.into());
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_open_link(move |link| {
            let Some(ui) = weak.upgrade() else { return };
            match crate::parse_http_url(&link) {
                Ok(url) if link.encode_utf16().count() > 200 || url.as_str().len() > 200 => {
                    VIEW.with(|view| {
                        let mut view = view.borrow_mut();
                        view.confirms.push_back(Confirmation::Link(url));
                        view.show_confirm(&ui);
                    });
                }
                Ok(url) => {
                    if let Err(error) = open::that(url.as_str()) {
                        ui.set_error_text(error.to_string().into());
                    }
                }
                Err(error) => ui.set_error_text(error.into()),
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_copy_text(move |text| {
            if let Err(error) = crate::tools::system::set_clipboard_text(&text) {
                if let Some(ui) = weak.upgrade() {
                    ui.set_error_text(format!("Kopieren ging nicht: {error}").into());
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_dismiss_error(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_error_text(SharedString::default());
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_dismiss_notice(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_notice_text(SharedString::default());
            }
        });
    }

    ui.set_version(env!("CARGO_PKG_VERSION").into());
    ui.set_max_memories(crate::memory::MAX_FACTS as i32);
    {
        let state = state.clone();
        let weak = ui.as_weak();
        ui.on_open_page(move |page| {
            let Some(ui) = weak.upgrade() else { return };
            if let Err(error) = load_page(&ui, &state, &page) {
                ui.set_error_text(error.into());
            }
            ui.set_page(page);
        });
    }
    {
        let state = state.clone();
        let weak = ui.as_weak();
        ui.on_open_conversation(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let Ok(id) = id.parse() else { return };
            match crate::open_conversation_core(&state, id) {
                Ok(lines) => {
                    VIEW.with(|view| view.borrow_mut().load(&ui, lines));
                    ui.set_page(SharedString::default());
                }
                Err(error) => ui.set_error_text(error.into()),
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_delete_conversation(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let Ok(id) = id.parse() else { return };
            VIEW.with(|view| {
                let mut view = view.borrow_mut();
                view.confirms
                    .push_back(Confirmation::DeleteConversation(id));
                view.show_confirm(&ui);
            });
        });
    }
    {
        let state = state.clone();
        let weak = ui.as_weak();
        ui.on_add_memory(move |fact| {
            let Some(ui) = weak.upgrade() else { return };
            match crate::add_memory_core(&state, fact.to_string())
                .and_then(|_| load_page(&ui, &state, "memory"))
            {
                Ok(()) => ui.set_memory_draft(SharedString::default()),
                Err(error) => ui.set_error_text(error.into()),
            }
        });
    }
    {
        let state = state.clone();
        let weak = ui.as_weak();
        ui.on_delete_memory(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let Ok(id) = id.parse() else { return };
            if let Err(error) =
                crate::delete_memory_core(&state, id).and_then(|_| load_page(&ui, &state, "memory"))
            {
                ui.set_error_text(error.into());
            }
        });
    }

    APP.with(|app| *app.borrow_mut() = Some(state));
    let result = ui.run();
    APP.with(|app| *app.borrow_mut() = None);
    result.map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_updates_preserve_a_routine_that_arrives_mid_reply() {
        let mut view = View::default();
        view.append_delta(1, "Ent");
        view.messages
            .push(assistant_item("Erinnerung", false, "Routine"));
        view.append_delta(1, "wurf");
        view.finish_streaming();
        assert_eq!(view.messages.row_data(0).unwrap().text, "Entwurf");
        assert_eq!(view.messages.row_data(1).unwrap().text, "Erinnerung");

        view.append_delta(2, "Teil");
        view.messages
            .push(assistant_item("Zweite Routine", false, ""));
        view.complete_reply(2, "Fertige Antwort");
        assert_eq!(view.messages.row_data(2).unwrap().text, "Fertige Antwort");
        assert_eq!(view.messages.row_data(3).unwrap().text, "Zweite Routine");
    }
}
