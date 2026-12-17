//! Mini nimmt ausschließlich die Clientfläche des gewählten HWND auf.
//! Keine Aufnahme des Monitorrechtecks, auch nicht als Ausweichlösung.
mod beacon;
mod observe;
use super::{encode_jpeg, fit_size, win, Capture};
use crate::mini::{Action, Desktop, Frame, Point, Screen, Stop, Target};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::mem::size_of;
use std::time::Duration;
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush,
        GetDC, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    },
    Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS, PW_CLIENTONLY},
    UI::{
        HiDpi::{
            SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        },
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::{
            GetAncestor, GetClassNameW, GetClientRect, GetCursorPos, GetForegroundWindow,
            GetGUIThreadInfo, GetWindowDisplayAffinity, GetWindowLongW, GetWindowThreadProcessId,
            IsHungAppWindow, IsIconic, IsWindowVisible, SetCursorPos, SetForegroundWindow,
            WindowFromPoint, GA_ROOT, GUITHREADINFO, GWL_STYLE, PW_RENDERFULLCONTENT,
        },
    },
};

pub struct Windows;

const CHANGED: &str = "Das Fenster hat sich geändert. Prüfe eine neue Vorschau.";
const FOCUS: &str = "Das Fenster hat keinen sicheren Eingabefokus. Bitte übernimm selbst.";

fn control_allowed(program: &str) -> bool {
    matches!(
        program,
        "notepad.exe"
            | "wordpad.exe"
            | "mspaint.exe"
            | "calc.exe"
            | "calculatorapp.exe"
            | "winword.exe"
            | "powerpnt.exe"
            | "excel.exe"
            | "soffice.bin"
    )
}

fn pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

fn eligible() -> impl Iterator<Item = (HWND, Target)> {
    win::app_windows().into_iter().filter_map(|w| {
        let hwnd = win::hwnd(w.hwnd);
        let program = w.program.to_ascii_lowercase();
        if w.minimized
            || program.is_empty()
            || matches!(
                program.as_str(),
                "cmd.exe"
                    | "powershell.exe"
                    | "pwsh.exe"
                    | "conhost.exe"
                    | "windowsterminal.exe"
                    | "keepass.exe"
                    | "keepassxc.exe"
                    | "1password.exe"
                    | "bitwarden.exe"
                    | "credentialuibroker.exe"
                    | "consent.exe"
                    | "logonui.exe"
                    | "james.exe"
            )
        {
            return None;
        }
        let process = pid(hwnd);
        if process == 0 || win::own_window(hwnd) {
            return None;
        }
        let id = format!("{}:{process}", w.hwnd);
        Some((
            hwnd,
            Target {
                id,
                title: w.title,
                program: w.program,
                control: control_allowed(&program),
            },
        ))
    })
}

pub fn windows() -> Vec<Target> {
    eligible().map(|(_, target)| target).collect()
}

fn find(id: &str) -> Result<(HWND, Target)> {
    eligible()
        .find(|(_, target)| target.id == id)
        .context("Öffne das gewählte Fenster erneut und aktualisiere die Liste.")
}

struct Pixels(DPI_AWARENESS_CONTEXT);
impl Pixels {
    fn new() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for Pixels {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

fn dimensions(hwnd: HWND) -> Result<(i32, i32)> {
    let mut rect = RECT::default();
    let mut affinity = 0;
    unsafe {
        ensure!(
            IsWindowVisible(hwnd).as_bool()
                && !IsIconic(hwnd).as_bool()
                && !IsHungAppWindow(hwnd).as_bool()
                && IsWindowEnabled(hwnd).as_bool(),
            "Das Fenster muss geöffnet sein und darf keinen Dialog blockieren."
        );
        if GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok() && affinity != 0 {
            bail!("Das Fenster ist gegen Aufnahmen geschützt.");
        }
        GetClientRect(hwnd, &mut rect)?;
    }
    let (w, h) = (rect.right, rect.bottom);
    ensure!(
        (32..=8192).contains(&w) && (32..=8192).contains(&h) && w * h <= 20_000_000,
        "Passe die Fenstergröße für die Aufnahme an."
    );
    Ok((w, h))
}

fn focus(hwnd: HWND) -> Result<HWND> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let thread = GetWindowThreadProcessId(hwnd, None);
        ensure!(thread != 0, "{CHANGED}");
        GetGUIThreadInfo(thread, &mut info)?;
        ensure!(
            info.hwndMenuOwner.is_invalid()
                && info.hwndCapture.is_invalid()
                && info.hwndMoveSize.is_invalid(),
            "{FOCUS}"
        );
        if !info.hwndFocus.is_invalid() {
            ensure!(GetAncestor(info.hwndFocus, GA_ROOT) == hwnd, "{FOCUS}");
            let mut class = [0u16; 128];
            let length = GetClassNameW(info.hwndFocus, &mut class).max(0) as usize;
            if String::from_utf16_lossy(&class[..length])
                .to_lowercase()
                .contains("edit")
                && GetWindowLongW(info.hwndFocus, GWL_STYLE) & 0x20 != 0
            {
                bail!("Bitte bediene Passwortfelder selbst.");
            }
        }
        Ok(info.hwndFocus)
    }
}

fn pixels(hwnd: HWND, width: i32, height: i32) -> Result<Capture> {
    let (w, h) = fit_size(width, height, 1440);
    let mut output = Vec::with_capacity((w * h * 4) as usize);
    unsafe {
        let screen = GetDC(HWND::default());
        ensure!(!screen.is_invalid(), "Windows-Grafik ist nicht verfügbar.");
        let memory = CreateCompatibleDC(screen);
        ReleaseDC(HWND::default(), screen);
        ensure!(
            !memory.is_invalid(),
            "Das Fenster konnte nicht aufgenommen werden."
        );
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            if !bits.is_null() {
                let old = SelectObject(memory, bitmap);
                let flags = PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | PW_RENDERFULLCONTENT);
                if !old.is_invalid()
                    && PrintWindow(hwnd, memory, flags).as_bool()
                    && GdiFlush().as_bool()
                {
                    let source = std::slice::from_raw_parts(
                        bits as *const u8,
                        (width * height * 4) as usize,
                    );
                    for y in 0..h {
                        for x in 0..w {
                            let i = ((y * height / h * width + x * width / w) * 4) as usize;
                            output.extend_from_slice(&source[i..i + 4]);
                        }
                    }
                }
                SelectObject(memory, old);
            }
            let _ = DeleteObject(bitmap);
        }
        let _ = DeleteDC(memory);
    }
    ensure!(
        !output.is_empty()
            && output
                .chunks_exact(4)
                .any(|p| p[0] != 0 || p[1] != 0 || p[2] != 0),
        "Diese App liefert kein Fensterbild. Versuche ein anderes Fenster."
    );
    Ok(Capture {
        width: w,
        height: h,
        bgra: output,
        what: String::new(),
    })
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                mouseData: data as u32,
                ..Default::default()
            },
        },
    }
}

fn key(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> [INPUT; 2] {
    [flags, flags | KEYEVENTF_KEYUP].map(|flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    })
}

fn inputs(action: &Action) -> Result<Vec<INPUT>> {
    let click = [mouse(MOUSEEVENTF_LEFTDOWN, 0), mouse(MOUSEEVENTF_LEFTUP, 0)];
    Ok(match action {
        Action::Click { .. } => click.to_vec(),
        Action::DoubleClick { .. } => [click, click].concat(),
        Action::Move { .. } => vec![],
        Action::Scroll { scroll_y, .. } => {
            let ticks = -*scroll_y;
            vec![mouse(MOUSEEVENTF_WHEEL, ticks * 120)]
        }
        Action::Type { text } => text
            .encode_utf16()
            .flat_map(|u| key(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE))
            .collect(),
        Action::Keypress { key: name } => {
            let vk = match name.as_str() {
                "up" | "arrowup" => VK_UP,
                "down" | "arrowdown" => VK_DOWN,
                "left" | "arrowleft" => VK_LEFT,
                "right" | "arrowright" => VK_RIGHT,
                "tab" => VK_TAB,
                "home" => VK_HOME,
                "end" => VK_END,
                "pageup" => VK_PRIOR,
                "pagedown" => VK_NEXT,
                _ => bail!("Taste gesperrt."),
            };
            key(
                vk,
                0,
                if vk == VK_TAB {
                    KEYBD_EVENT_FLAGS(0)
                } else {
                    KEYEVENTF_EXTENDEDKEY
                },
            )
            .to_vec()
        }
    })
}

fn check_keys() -> Result<()> {
    for vk in [
        VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_MENU, VK_CONTROL, VK_SHIFT, VK_LWIN, VK_RWIN,
        VK_ESCAPE, VK_RETURN, VK_SPACE,
    ] {
        ensure!(
            unsafe { GetAsyncKeyState(vk.0 as i32) } >= 0,
            "Bitte lass Maus und Tastatur vor der Freigabe los."
        );
    }
    Ok(())
}

fn last_input() -> Result<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    ensure!(unsafe { GetLastInputInfo(&mut info) }.as_bool(), "{FOCUS}");
    Ok(info.dwTime)
}

fn send(hwnd: HWND, expected: &Frame, action: &Action, stop: &Stop, stamp: u32) -> Result<()> {
    let events = inputs(action)?;
    let (width, height) = expected.native;
    unsafe {
        ensure!(
            GetForegroundWindow() == hwnd && dimensions(hwnd)? == expected.native,
            "{FOCUS}"
        );
        let focused = focus(hwnd)?;
        if let Some((x, y)) = action.point() {
            let mut point = POINT {
                x: (x as i32) * width / expected.width as i32,
                y: (y as i32) * height / expected.height as i32,
            };
            ensure!(
                ClientToScreen(hwnd, &mut point).as_bool()
                    && GetAncestor(WindowFromPoint(point), GA_ROOT) == hwnd,
                "{FOCUS}"
            );
            ensure!(
                last_input()? == stamp,
                "Weitere Benutzereingabe erkannt. Mini hält an."
            );
            stop.check()?;
            SetCursorPos(point.x, point.y)?;
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor)?;
            ensure!(
                cursor == point && GetAncestor(WindowFromPoint(cursor), GA_ROOT) == hwnd,
                "{FOCUS}"
            );
        } else {
            ensure!(
                !focused.is_invalid()
                    && focused.0 as isize == expected.focus
                    && last_input()? == stamp,
                "{FOCUS}"
            );
        }
        check_keys()?;
        ensure!(
            GetForegroundWindow() == hwnd
                && format!("{}:{}", hwnd.0 as isize, pid(hwnd)) == expected.target.id,
            "{FOCUS}"
        );
        stop.check()?;
        if !events.is_empty() {
            let sent = SendInput(&events, size_of::<INPUT>() as i32);
            ensure!(
                sent as usize == events.len(),
                "Eingabe nicht vollständig bestätigt. Bitte prüfe das Fenster selbst."
            );
        }
    }
    Ok(())
}

impl Desktop for Windows {
    fn capture(&self, window: &str) -> Result<Frame> {
        let _dpi = Pixels::new();
        let (hwnd, target) = find(window)?;
        let native = dimensions(hwnd)?;
        let focus = focus(hwnd)?.0 as isize;
        let image = pixels(hwnd, native.0, native.1)?;
        ensure!(
            find(window)?.1 == target && dimensions(hwnd)? == native,
            "{CHANGED}"
        );
        let bytes = encode_jpeg(&image)?;
        Ok(Frame {
            target,
            native,
            focus,
            width: image.width as u32,
            height: image.height as u32,
            image: format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)),
        })
    }

    fn inspect(&self, frame: &Frame) -> Result<Screen> {
        observe::inspect(frame)
    }

    fn point(&self, frame: &Frame, point: Point, stop: &Stop) -> Result<()> {
        beacon::show(frame, point, stop)
    }

    fn apply(&self, expected: &Frame, action: &Action, stop: &Stop) -> Result<()> {
        self.apply_checked(expected, std::slice::from_ref(action), stop)
    }

    fn navigate(&self, expected: &Frame, actions: &[Action], stop: &Stop) -> Result<()> {
        ensure!(
            (2..=12).contains(&actions.len())
                && actions
                    .iter()
                    .all(|a| matches!(a, Action::Scroll { .. } | Action::Keypress { .. })),
            "Nur Navigation."
        );
        self.apply_checked(expected, actions, stop)
    }
}

impl Windows {
    fn apply_checked(&self, expected: &Frame, actions: &[Action], stop: &Stop) -> Result<()> {
        let _dpi = Pixels::new();
        for action in actions {
            action.validate(expected.width, expected.height)?;
        }
        let id = &expected.target.id;
        let (hwnd, target) = find(id)?;
        ensure!(target.control && target == expected.target, "{CHANGED}");
        if let Action::Type { text } = &actions[0] {
            ensure!(
                !matches!(
                    target.program.to_ascii_lowercase().as_str(),
                    "excel.exe" | "soffice.bin"
                ) || !text.trim_start().starts_with(['=', '+', '-', '@']),
                "Bitte gib Formeln selbst ein."
            );
        }
        let prior = unsafe { GetForegroundWindow() };
        ensure!(win::own_window(prior), "{FOCUS}");
        let stamp = last_input()?;
        ensure!(&self.capture(id)? == expected, "{CHANGED}");
        stop.check()?;
        check_keys()?;
        ensure!(
            last_input()? == stamp && unsafe { GetForegroundWindow() } == prior,
            "{FOCUS}"
        );
        ensure!(unsafe { SetForegroundWindow(hwnd) }.as_bool(), "{FOCUS}");
        std::thread::sleep(Duration::from_millis(95));
        let mut previous = stamp;
        let result = (|| -> Result<()> {
            let mut context = expected.clone();
            for (index, action) in actions.iter().enumerate() {
                if index > 0 {
                    std::thread::sleep(Duration::from_millis(330));
                    ensure!(find(id)?.1 == target, "{CHANGED}");
                    context.focus = focus(hwnd)?.0 as isize;
                }
                stop.check()?;
                check_keys()?;
                send(hwnd, &context, action, stop, previous)?;
                previous = last_input()?;
            }
            Ok(())
        })();
        std::thread::sleep(Duration::from_millis(320));
        if unsafe { GetForegroundWindow() } == hwnd && last_input().ok() == Some(previous) {
            let _ = unsafe { SetForegroundWindow(prior) };
            std::thread::sleep(Duration::from_millis(150));
        } else if result.is_ok() {
            bail!("Fensterwechsel oder weitere Eingabe erkannt. Prüfe bitte den letzten Schritt.");
        }
        result
    }
}
