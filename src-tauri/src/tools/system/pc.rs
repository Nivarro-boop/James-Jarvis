//! Mehr PC-Steuerung: Fenster anordnen, Windows-Einstellungen schalten, Ordner aufräumen.

use super::{blocking_error, find_window, text_arg, win, Outcome, Risk, Tool, ToolCtx};
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

// ---------- Fenster anordnen ----------

/// Rechteck in Bildschirmpunkten: links, oben, Breite, Höhe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

/// Linke oder rechte Hälfte des Arbeitsbereichs (ohne Taskleiste).
fn half(work: Area, right: bool) -> Area {
    let left_width = work.width / 2;
    if right {
        Area {
            x: work.x + left_width,
            y: work.y,
            width: work.width - left_width,
            height: work.height,
        }
    } else {
        Area {
            width: left_width,
            ..work
        }
    }
}

/// Fensterrechteck so vergrößern, dass der sichtbare Rahmen genau `target` füllt. Windows 10/11 zeichnen
/// um viele Fenster einen unsichtbaren Rand; ohne Ausgleich bliebe zwischen zwei Fenstern eine Lücke.
fn with_invisible_border(target: Area, outer: Area, visible: Area) -> Area {
    let left = visible.x - outer.x;
    let top = visible.y - outer.y;
    let right = (outer.x + outer.width) - (visible.x + visible.width);
    let bottom = (outer.y + outer.height) - (visible.y + visible.height);
    let border = |value: i32| value.clamp(0, 24);
    Area {
        x: target.x - border(left),
        y: target.y - border(top),
        width: target.width + border(left) + border(right),
        height: target.height + border(top) + border(bottom),
    }
}

mod place {
    use super::{with_invisible_border, Area};
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOZORDER, SW_RESTORE,
    };

    fn area(rect: RECT) -> Area {
        Area {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        }
    }

    /// Arbeitsbereich des Bildschirms, auf dem das Fenster liegt.
    pub fn work_area(value: isize) -> Option<Area> {
        let hwnd = super::win::hwnd(value);
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe { GetMonitorInfoW(monitor, &mut info) }
            .as_bool()
            .then(|| area(info.rcWork))
    }

    /// Stellt das Fenster wieder her (nicht maximiert) und legt seinen sichtbaren Rahmen auf `target`.
    pub fn put(value: isize, target: Area) {
        let hwnd = super::win::hwnd(value);
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let mut outer = RECT::default();
        let _ = unsafe { GetWindowRect(hwnd, &mut outer) };
        let visible = super::win::frame(value);
        let goal = with_invisible_border(target, area(outer), area(visible));
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                goal.x,
                goal.y,
                goal.width,
                goal.height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }
}

pub struct ArrangeWindows;

#[async_trait]
impl Tool for ArrangeWindows {
    fn name(&self) -> &'static str {
        "arrange_windows"
    }
    fn description(&self) -> &'static str {
        "Ordnet Programmfenster an: left oder right legt ein Fenster auf die linke oder rechte Bildschirmhälfte, \
         side_by_side legt zwei Fenster nebeneinander (window links, second_window rechts), \
         show_desktop minimiert alle Fenster (Desktop zeigen). Fenster per Teil des Titels oder Programmnamen, z. B. 'Word' oder 'chrome'."
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {
            "layout": { "type": "string", "enum": ["left", "right", "side_by_side", "show_desktop"], "description": "Anordnung" },
            "window": { "type": "string", "description": "Teil des Fenstertitels oder Programmname (nicht bei show_desktop)" },
            "second_window": { "type": "string", "description": "Nur bei side_by_side: das rechte Fenster" }
        }, "required": ["layout"] })
    }
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn label(&self, args: &Value) -> String {
        match text_arg(args, "layout").as_str() {
            "show_desktop" => "Desktop zeigen (alle Fenster minimieren)".into(),
            "side_by_side" => format!(
                "Nebeneinander: {} | {}",
                text_arg(args, "window"),
                text_arg(args, "second_window")
            ),
            "right" => format!("Rechts anordnen: {}", text_arg(args, "window")),
            _ => format!("Links anordnen: {}", text_arg(args, "window")),
        }
    }
    async fn run(&self, args: Value, _ctx: &ToolCtx) -> Result<Outcome> {
        let layout = text_arg(&args, "layout");
        let first = text_arg(&args, "window");
        let second = text_arg(&args, "second_window");
        tokio::task::spawn_blocking(move || arrange(&layout, &first, &second))
            .await
            .map_err(blocking_error)?
    }
}

fn arrange(layout: &str, first: &str, second: &str) -> Result<Outcome> {
    use windows::Win32::UI::WindowsAndMessaging::SW_MINIMIZE;
    if layout == "show_desktop" {
        let windows = win::app_windows();
        let count = windows.iter().filter(|w| !w.minimized).count();
        for window in windows.iter().filter(|w| !w.minimized) {
            win::show(window.hwnd, SW_MINIMIZE);
        }
        return Ok(Outcome::text(format!(
            "Desktop frei: {count} Fenster minimiert."
        )));
    }
    let left = find_window(first)?;
    let work = place::work_area(left.hwnd)
        .ok_or_else(|| anyhow!("Der Bildschirm wurde nicht gefunden."))?;
    match layout {
        "left" | "right" => {
            place::put(left.hwnd, half(work, layout == "right"));
            win::bring_to_front(left.hwnd);
            let side = if layout == "right" { "rechts" } else { "links" };
            Ok(Outcome::text(format!(
                "„{}“ liegt jetzt {side}.",
                left.title
            )))
        }
        "side_by_side" => {
            let right = find_window(second)?;
            if right.hwnd == left.hwnd {
                bail!("Bitte zwei verschiedene Fenster nennen.");
            }
            place::put(left.hwnd, half(work, false));
            place::put(right.hwnd, half(work, true));
            win::bring_to_front(right.hwnd);
            win::bring_to_front(left.hwnd);
            Ok(Outcome::text(format!(
                "Nebeneinander: „{}“ links, „{}“ rechts.",
                left.title, right.title
            )))
        }
        other => bail!("Unbekannte Anordnung „{other}“."),
    }
}

// ---------- Windows-Einstellungen ----------

/// Seiten der Windows-Einstellungen, die James öffnen darf.
const SETTINGS_PAGES: &[(&str, &str)] = &[
    ("wifi", "ms-settings:network-wifi"),
    ("bluetooth", "ms-settings:bluetooth"),
    ("display", "ms-settings:display"),
    ("night_light", "ms-settings:nightlight"),
    ("sound", "ms-settings:sound"),
    ("notifications", "ms-settings:notifications"),
    ("focus", "ms-settings:focus"),
    ("power", "ms-settings:powersleep"),
    ("battery", "ms-settings:batterysaver"),
    ("apps", "ms-settings:appsfeatures"),
    ("default_apps", "ms-settings:defaultapps"),
    ("startup_apps", "ms-settings:startupapps"),
    ("storage", "ms-settings:storagesense"),
    ("windows_update", "ms-settings:windowsupdate"),
    ("mouse", "ms-settings:mousetouchpad"),
    ("keyboard", "ms-settings:keyboard"),
    ("colors", "ms-settings:colors"),
    ("background", "ms-settings:personalization-background"),
    ("privacy", "ms-settings:privacy"),
    ("network", "ms-settings:network-status"),
    ("vpn", "ms-settings:network-vpn"),
    ("printers", "ms-settings:printers"),
    ("about", "ms-settings:about"),
];

fn settings_uri(page: &str) -> Option<&'static str> {
    SETTINGS_PAGES
        .iter()
        .find(|(name, _)| *name == page)
        .map(|(_, uri)| *uri)
}

/// „on“/„off“ (auch „an“, „aus“, true, false) als Wahrheitswert.
fn switch_value(args: &Value) -> Result<bool> {
    if let Some(on) = args["on"].as_bool() {
        return Ok(on);
    }
    match text_arg(args, "value").to_lowercase().as_str() {
        "on" | "an" | "ein" | "true" | "1" => Ok(true),
        "off" | "aus" | "false" | "0" => Ok(false),
        _ => bail!("Bitte angeben, ob ein- oder ausgeschaltet werden soll (value: on oder off)."),
    }
}

pub struct WindowsSetting;

#[async_trait]
impl Tool for WindowsSetting {
    fn name(&self) -> &'static str {
        "windows_setting"
    }
    fn description(&self) -> &'static str {
        "Schaltet Windows-Einstellungen: dark_mode (dunkles Design für Windows und Apps), wifi oder bluetooth \
         ein- oder ausschalten (value: on/off). open_page öffnet eine Seite der Windows-Einstellungen (page), \
         z. B. display, sound, night_light, notifications, focus, power, apps, startup_apps, storage, windows_update."
    }
    fn parameters(&self) -> Value {
        let pages: Vec<&str> = SETTINGS_PAGES.iter().map(|(name, _)| *name).collect();
        json!({ "type": "object", "properties": {
            "setting": { "type": "string", "enum": ["dark_mode", "wifi", "bluetooth", "open_page"], "description": "Was geschaltet oder geöffnet wird" },
            "value": { "type": "string", "enum": ["on", "off"], "description": "Bei dark_mode, wifi und bluetooth: ein oder aus" },
            "page": { "type": "string", "enum": pages, "description": "Nur bei open_page" }
        }, "required": ["setting"] })
    }
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn label(&self, args: &Value) -> String {
        let on = switch_value(args).unwrap_or(true);
        let state = if on { "ein" } else { "aus" };
        match text_arg(args, "setting").as_str() {
            "dark_mode" if on => "Dunkles Design einschalten".into(),
            "dark_mode" => "Helles Design einschalten".into(),
            "wifi" => format!("WLAN {state}schalten"),
            "bluetooth" => format!("Bluetooth {state}schalten"),
            _ => format!("Windows-Einstellungen öffnen: {}", text_arg(args, "page")),
        }
    }
    async fn run(&self, args: Value, _ctx: &ToolCtx) -> Result<Outcome> {
        match text_arg(&args, "setting").as_str() {
            "open_page" => {
                let page = text_arg(&args, "page");
                let uri = settings_uri(&page)
                    .ok_or_else(|| anyhow!("Diese Seite der Einstellungen kenne ich nicht."))?;
                open_settings(uri)?;
                Ok(Outcome::text(format!("Einstellungen geöffnet: {page}.")))
            }
            "dark_mode" => {
                let dark = switch_value(&args)?;
                tokio::task::spawn_blocking(move || set_dark_mode(dark))
                    .await
                    .map_err(blocking_error)??;
                Ok(Outcome::text(if dark {
                    "Dunkles Design ist eingeschaltet."
                } else {
                    "Helles Design ist eingeschaltet."
                }))
            }
            kind @ ("wifi" | "bluetooth") => {
                let on = switch_value(&args)?;
                let wifi = kind == "wifi";
                let changed = tokio::task::spawn_blocking(move || set_radio(wifi, on))
                    .await
                    .map_err(blocking_error)??;
                let name = if wifi { "WLAN" } else { "Bluetooth" };
                let state = if on { "ein" } else { "aus" };
                Ok(Outcome::text(if changed == 0 {
                    format!("Kein {name}-Adapter gefunden.")
                } else {
                    format!("{name} ist {state}geschaltet.")
                }))
            }
            other => bail!("Unbekannte Einstellung „{other}“."),
        }
    }
}

fn open_settings(uri: &str) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("explorer.exe")
        .arg(uri)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| anyhow!("Die Windows-Einstellungen ließen sich nicht öffnen."))?;
    Ok(())
}

fn set_dark_mode(dark: bool) -> Result<()> {
    use windows::core::w;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD};
    use windows::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };
    let light: u32 = if dark { 0 } else { 1 };
    for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                name,
                REG_DWORD.0,
                Some(&light as *const u32 as *const _),
                4,
            )
        };
        if status.is_err() {
            bail!("Das Design ließ sich nicht umstellen.");
        }
    }
    // Offene Programme sofort informieren, sonst wechseln sie erst später.
    let topic = w!("ImmersiveColorSet");
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(topic.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
    Ok(())
}

/// Schaltet alle WLAN- oder Bluetooth-Adapter. Liefert, wie viele es gibt.
fn set_radio(wifi: bool, on: bool) -> Result<usize> {
    use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
    let denied = || {
        anyhow!("Windows erlaubt James das Schalten gerade nicht. Prüfe Einstellungen → Datenschutz → Funkempfang.")
    };
    let access = Radio::RequestAccessAsync()
        .and_then(|operation| operation.get())
        .map_err(|_| denied())?;
    if access != RadioAccessStatus::Allowed {
        return Err(denied());
    }
    let kind = if wifi {
        RadioKind::WiFi
    } else {
        RadioKind::Bluetooth
    };
    let state = if on { RadioState::On } else { RadioState::Off };
    let radios = Radio::GetRadiosAsync()
        .and_then(|operation| operation.get())
        .map_err(|_| anyhow!("Die Funkadapter ließen sich nicht abfragen."))?;
    let mut count = 0;
    for radio in radios {
        if radio.Kind().ok() != Some(kind) {
            continue;
        }
        count += 1;
        let result = radio
            .SetStateAsync(state)
            .and_then(|operation| operation.get())
            .map_err(|_| anyhow!("Der Adapter ließ sich nicht schalten."))?;
        if result != RadioAccessStatus::Allowed {
            return Err(denied());
        }
    }
    Ok(count)
}

// ---------- Ordner aufräumen ----------

/// Unterordner je Dateiart. Was keiner Art zugeordnet ist, bleibt liegen.
const KINDS: &[(&str, &[&str])] = &[
    (
        "Bilder",
        &[
            "jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "heif", "svg", "tif", "tiff",
            "ico", "avif",
        ],
    ),
    (
        "Videos",
        &["mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v", "flv"],
    ),
    (
        "Musik",
        &["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma"],
    ),
    (
        "Dokumente",
        &[
            "pdf", "doc", "docx", "odt", "rtf", "txt", "md", "xls", "xlsx", "ods", "csv", "ppt",
            "pptx", "odp", "epub",
        ],
    ),
    ("Archive", &["zip", "rar", "7z", "tar", "gz", "bz2", "xz"]),
    ("Programme", &["exe", "msi", "msix", "appx", "appinstaller"]),
];

/// Frisch geänderte Dateien bleiben liegen: Sie werden womöglich gerade heruntergeladen oder bearbeitet.
const FRESH: Duration = Duration::from_secs(120);

fn kind_of(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_string_lossy().to_lowercase();
    KINDS
        .iter()
        .find(|(_, extensions)| extensions.contains(&extension.as_str()))
        .map(|(kind, _)| *kind)
}

/// Freier Name im Zielordner: „Bild.png“, sonst „Bild (2).png“, „Bild (3).png“ …
fn free_name(folder: &Path, name: &Path, taken: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let first = folder.join(name);
    if !taken(&first) {
        return Some(first);
    }
    let stem = name.file_stem()?.to_string_lossy().into_owned();
    let extension = name
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..1000)
        .map(|n| folder.join(format!("{stem} ({n}){extension}")))
        .find(|candidate| !taken(candidate))
}

/// Verschoben (Art, Anzahl) und übersprungen.
#[derive(Default, Debug)]
struct Tidied {
    moved: Vec<(&'static str, usize)>,
    skipped: usize,
}

fn tidy(folder: &Path) -> Result<Tidied> {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    let mut result = Tidied::default();
    let entries =
        std::fs::read_dir(folder).map_err(|_| anyhow!("Der Ordner ließ sich nicht lesen."))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.file_attributes() & (HIDDEN | SYSTEM) != 0 {
            continue;
        }
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let Some(kind) = kind_of(&path) else {
            continue;
        };
        let fresh = meta
            .modified()
            .ok()
            .and_then(|time| SystemTime::now().duration_since(time).ok())
            .is_none_or(|age| age < FRESH);
        if fresh {
            result.skipped += 1;
            continue;
        }
        let target_folder = folder.join(kind);
        if std::fs::create_dir_all(&target_folder).is_err() {
            result.skipped += 1;
            continue;
        }
        let Some(target) = free_name(&target_folder, Path::new(&name), |p| p.exists()) else {
            result.skipped += 1;
            continue;
        };
        if std::fs::rename(&path, &target).is_err() {
            // Meist in einem Programm geöffnet.
            result.skipped += 1;
            continue;
        }
        match result.moved.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, count)) => *count += 1,
            None => result.moved.push((kind, 1)),
        }
    }
    Ok(result)
}

pub struct TidyFolder;

#[async_trait]
impl Tool for TidyFolder {
    fn name(&self) -> &'static str {
        "tidy_folder"
    }
    fn description(&self) -> &'static str {
        "Räumt einen Ordner auf: verschiebt die Dateien darin je nach Art in Unterordner (Bilder, Videos, Musik, \
         Dokumente, Archive, Programme). Unbekannte Dateien, Ordner, versteckte und gerade erst geänderte Dateien \
         bleiben liegen; nichts wird gelöscht oder überschrieben. folder: downloads, desktop, documents, pictures, \
         music, videos oder ein Pfad im Benutzerordner."
    }
    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {
            "folder": { "type": "string", "description": "z. B. downloads (Standard) oder ein vollständiger Pfad" }
        } })
    }
    fn risk(&self) -> Risk {
        Risk::Confirm
    }
    fn label(&self, args: &Value) -> String {
        let folder = text_arg(args, "folder");
        let shown = if folder.is_empty() {
            "downloads".to_string()
        } else {
            folder
        };
        format!("Ordner aufräumen (Dateien nach Art in Unterordner verschieben): {shown}")
    }
    async fn run(&self, args: Value, _ctx: &ToolCtx) -> Result<Outcome> {
        let mut name = text_arg(&args, "folder");
        if name.is_empty() {
            name = "downloads".into();
        }
        let folder = super::user_folder(&name)?;
        if !folder.is_dir() {
            bail!("Diesen Ordner gibt es nicht.");
        }
        if super::lower(&folder) == super::lower(&super::weakly_canonical(&super::home()?)) {
            bail!("Den Benutzerordner selbst räumt James nicht um. Nenne einen Ordner darin, z. B. Downloads.");
        }
        let shown = folder.to_string_lossy().into_owned();
        let done = tokio::task::spawn_blocking(move || tidy(&folder))
            .await
            .map_err(blocking_error)??;
        let total: usize = done.moved.iter().map(|(_, n)| n).sum();
        if total == 0 {
            return Ok(Outcome::text(format!(
                "In {shown} gab es nichts einzusortieren{}.",
                if done.skipped > 0 {
                    format!(
                        " ({} Dateien sind gerade in Benutzung oder neu)",
                        done.skipped
                    )
                } else {
                    String::new()
                }
            )));
        }
        let parts: Vec<String> = done
            .moved
            .iter()
            .map(|(kind, n)| format!("{n} nach {kind}"))
            .collect();
        let mut text = format!(
            "{total} Dateien in {shown} einsortiert: {}.",
            parts.join(", ")
        );
        if done.skipped > 0 {
            text.push_str(&format!(
                " {} blieben liegen (neu oder geöffnet).",
                done.skipped
            ));
        }
        Ok(Outcome::text(text))
    }
}

pub fn all() -> Vec<std::sync::Arc<dyn Tool>> {
    vec![
        std::sync::Arc::new(ArrangeWindows),
        std::sync::Arc::new(WindowsSetting),
        std::sync::Arc::new(TidyFolder),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_split_the_work_area_without_gap() {
        let work = Area {
            x: 0,
            y: 0,
            width: 1921,
            height: 1040,
        };
        let (left, right) = (half(work, false), half(work, true));
        assert_eq!((left.x, left.width), (0, 960));
        assert_eq!((right.x, right.width), (960, 961));
        assert_eq!(left.height, 1040);
    }

    #[test]
    fn invisible_borders_are_added_back() {
        let target = Area {
            x: 0,
            y: 0,
            width: 960,
            height: 1040,
        };
        let outer = Area {
            x: 93,
            y: 100,
            width: 814,
            height: 607,
        };
        let visible = Area {
            x: 100,
            y: 100,
            width: 800,
            height: 600,
        };
        assert_eq!(
            with_invisible_border(target, outer, visible),
            Area {
                x: -7,
                y: 0,
                width: 974,
                height: 1047
            }
        );
    }

    #[test]
    fn files_are_sorted_by_kind() {
        assert_eq!(kind_of(Path::new("Urlaub.JPG")), Some("Bilder"));
        assert_eq!(kind_of(Path::new("Rechnung.pdf")), Some("Dokumente"));
        assert_eq!(kind_of(Path::new("setup.exe")), Some("Programme"));
        assert_eq!(kind_of(Path::new("film.crdownload")), None);
        assert_eq!(kind_of(Path::new("ohne_endung")), None);
    }

    #[test]
    fn names_never_overwrite() {
        let folder = Path::new("C:/x");
        let taken =
            |p: &Path| p == Path::new("C:/x/Bild.png") || p == Path::new("C:/x/Bild (2).png");
        assert_eq!(
            free_name(folder, Path::new("Bild.png"), taken).unwrap(),
            Path::new("C:/x/Bild (3).png")
        );
        assert_eq!(
            free_name(folder, Path::new("Neu.png"), taken).unwrap(),
            Path::new("C:/x/Neu.png")
        );
    }

    #[test]
    fn settings_switches_accept_german_words() {
        assert!(switch_value(&json!({"value": "an"})).unwrap());
        assert!(!switch_value(&json!({"value": "off"})).unwrap());
        assert!(switch_value(&json!({"on": true})).unwrap());
        assert!(switch_value(&json!({})).is_err());
        assert_eq!(settings_uri("display"), Some("ms-settings:display"));
        assert_eq!(settings_uri("C:/Windows"), None);
    }

    #[test]
    fn tidy_moves_old_files_and_leaves_the_rest() {
        let dir = std::env::temp_dir().join(format!("james-tidy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Bilder")).unwrap();
        for name in ["a.png", "b.pdf", "c.unbekannt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        std::fs::write(dir.join("Bilder").join("a.png"), b"alt").unwrap();
        // Ältere Änderungszeit, sonst gelten die Dateien als gerade heruntergeladen.
        let old = SystemTime::now() - Duration::from_secs(3600);
        for name in ["a.png", "b.pdf"] {
            let file = std::fs::File::options()
                .write(true)
                .open(dir.join(name))
                .unwrap();
            file.set_modified(old).unwrap();
        }
        std::fs::write(dir.join("neu.jpg"), b"x").unwrap();
        let done = tidy(&dir).unwrap();
        assert_eq!(done.skipped, 1);
        assert!(dir.join("Bilder").join("a (2).png").exists());
        assert_eq!(
            std::fs::read(dir.join("Bilder").join("a.png")).unwrap(),
            b"alt"
        );
        assert!(dir.join("Dokumente").join("b.pdf").exists());
        assert!(dir.join("c.unbekannt").exists());
        assert!(dir.join("neu.jpg").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
