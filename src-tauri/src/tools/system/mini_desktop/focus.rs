//! Ein inaktiver Editor kann den Tastaturfokus vollständig freigeben.
//! Nur ein eindeutig bekanntes Dokument darf dann als erwartetes Ziel dienen.
//! Vor SendInput muss Windows genau dieses HWND als tatsächlichen Fokus melden.
use super::{pid, CHANGED, FOCUS};
use anyhow::{bail, ensure, Result};
use std::mem::size_of;
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM},
    UI::{
        Input::KeyboardAndMouse::IsWindowEnabled,
        WindowsAndMessaging::{
            EnumChildWindows, GetAncestor, GetClassNameW, GetGUIThreadInfo, GetWindowLongW,
            GetWindowThreadProcessId, IsWindowVisible, ES_MULTILINE, ES_PASSWORD, ES_READONLY,
            GA_ROOT, GUITHREADINFO, GWL_STYLE,
        },
    },
};

fn class_name(hwnd: HWND) -> String {
    let mut name = [0u16; 128];
    let length = unsafe { GetClassNameW(hwnd, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..length]).to_ascii_lowercase()
}

pub(super) fn current(hwnd: HWND) -> Result<HWND> {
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
        let field = info.hwndFocus;
        if !field.is_invalid() {
            ensure!(
                GetAncestor(field, GA_ROOT) == hwnd && pid(field) == pid(hwnd),
                "{FOCUS}"
            );
            let class = class_name(field);
            ensure!(!class.is_empty(), "{FOCUS}");
            if class.contains("edit") && GetWindowLongW(field, GWL_STYLE) & ES_PASSWORD != 0 {
                bail!("Bitte bediene Passwortfelder selbst.");
            }
        }
        Ok(field)
    }
}

fn document(program: &str, class: &str, style: i32) -> bool {
    match program {
        "notepad.exe" | "wordpad.exe" => {
            (class == "edit" || class.starts_with("richedit"))
                && style & (ES_MULTILINE | ES_PASSWORD | ES_READONLY) == ES_MULTILINE
        }
        "winword.exe" => class == "_wwg",
        "excel.exe" => class == "excel7",
        _ => false,
    }
}

struct Search<'a> {
    root: HWND,
    program: &'a str,
    process: u32,
    candidate: Option<HWND>,
}

unsafe extern "system" fn collect(child: HWND, param: LPARAM) -> BOOL {
    let search = &mut *(param.0 as *mut Search<'_>);
    if IsWindowVisible(child).as_bool()
        && IsWindowEnabled(child).as_bool()
        && pid(child) == search.process
        && GetAncestor(child, GA_ROOT) == search.root
        && document(
            search.program,
            &class_name(child),
            GetWindowLongW(child, GWL_STYLE),
        )
    {
        if search.candidate.is_some() {
            search.candidate = None;
            return BOOL(0);
        }
        search.candidate = Some(child);
    }
    BOOL(1)
}

pub(super) fn expected(hwnd: HWND, program: &str) -> Result<HWND> {
    let field = current(hwnd)?;
    let program = program.to_ascii_lowercase();
    if !field.is_invalid()
        || !matches!(
            program.as_str(),
            "notepad.exe" | "wordpad.exe" | "winword.exe" | "excel.exe"
        )
    {
        return Ok(field);
    }
    let mut search = Search {
        root: hwnd,
        process: pid(hwnd),
        program: &program,
        candidate: None,
    };
    // EnumChildWindows ist synchron. Kein Text und keine fremden Fenster werden gelesen.
    unsafe {
        let _ = EnumChildWindows(
            hwnd,
            Some(collect),
            LPARAM(&mut search as *mut Search<'_> as isize),
        );
    }
    Ok(search.candidate.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_known_editor_document_is_a_focus_candidate() {
        assert!(document("notepad.exe", "edit", ES_MULTILINE));
        assert!(document("notepad.exe", "richeditd2dpt", ES_MULTILINE));
        assert!(document("wordpad.exe", "richedit50w", ES_MULTILINE));
        for style in [0, ES_MULTILINE | ES_PASSWORD, ES_MULTILINE | ES_READONLY] {
            assert!(!document("notepad.exe", "edit", style));
        }
        assert!(!document("notepad.exe", "combobox", ES_MULTILINE));
        assert!(!document("excel.exe", "edit", ES_MULTILINE));
        assert!(!document("other.exe", "edit", ES_MULTILINE));
        assert!(document("winword.exe", "_wwg", 0));
        assert!(document("excel.exe", "excel7", 0));
    }
}
