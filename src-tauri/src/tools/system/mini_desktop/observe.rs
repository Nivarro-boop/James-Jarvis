//! Namen und Positionen im selben Koordinatensystem wie die Vorschau. Die Windows-
//! Barrierefreiheit liefert Bedienelemente. OCR ergänzt frei gezeichnete Texte.
use super::{dimensions, find, pid, Pixels, CHANGED};
use crate::mini::{Frame, Role, Screen, Source, Spot};
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::ClientToScreen,
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    },
    UI::Accessibility::*,
};

fn spot(label: String, source: Source, rect: RECT) -> Option<Spot> {
    let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
    if label.is_empty()
        || rect.right <= rect.left
        || rect.bottom <= rect.top
        || rect.left < 0
        || rect.top < 0
    {
        return None;
    }
    Some(Spot {
        role: Role::Text,
        label: label.chars().take(240).collect(),
        source,
        x: ((rect.left + rect.right) / 2) as u32,
        y: ((rect.top + rect.bottom) / 2) as u32,
        width: (rect.right - rect.left) as u32,
        height: (rect.bottom - rect.top) as u32,
    })
}

// Die Namen der Konstanten stammen aus dem Windows-SDK.
#[allow(non_upper_case_globals)]
fn control_role(kind: UIA_CONTROLTYPE_ID) -> Role {
    match kind {
        UIA_ButtonControlTypeId
        | UIA_SplitButtonControlTypeId
        | UIA_CheckBoxControlTypeId
        | UIA_RadioButtonControlTypeId => Role::Button,
        UIA_EditControlTypeId | UIA_ComboBoxControlTypeId => Role::Field,
        UIA_MenuItemControlTypeId => Role::Menu,
        UIA_HyperlinkControlTypeId => Role::Link,
        UIA_TextControlTypeId => Role::Text,
        _ => Role::Other,
    }
}

fn controls(hwnd: HWND, frame: &Frame, spots: &mut Vec<Spot>) -> Result<()> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _apartment = Apartment;
        let automation: IUIAutomation2 =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        automation.SetConnectionTimeout(900)?;
        automation.SetTransactionTimeout(1200)?;
        let root = automation.ElementFromHandle(hwnd)?;
        let cache = automation.CreateCacheRequest()?;
        cache.SetAutomationElementMode(AutomationElementMode_None)?;
        for property in [
            UIA_NamePropertyId,
            UIA_ControlTypePropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_IsPasswordPropertyId,
            UIA_IsEnabledPropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_ProcessIdPropertyId,
        ] {
            cache.AddProperty(property)?;
        }
        let mut origin = POINT::default();
        ensure!(ClientToScreen(hwnd, &mut origin).as_bool(), "{CHANGED}");
        let els = root.FindAllBuildCache(
            TreeScope_Descendants,
            &automation.ControlViewCondition()?,
            &cache,
        )?;
        let owner = pid(hwnd);
        let (w, h) = frame.native;
        for i in 0..els.Length()?.min(800) {
            let Ok(el) = els.GetElement(i) else { continue };
            if el.CachedProcessId().ok() != Some(owner as i32)
                || !el.CachedIsOffscreen().is_ok_and(|v| !v.as_bool())
                || !el.CachedIsPassword().is_ok_and(|v| !v.as_bool())
                || !el.CachedIsEnabled().is_ok_and(|v| v.as_bool())
            {
                continue;
            }
            let (Ok(rect), Ok(name)) = (el.CachedBoundingRectangle(), el.CachedName()) else {
                continue;
            };
            if name.is_empty()
                || name.len() > 240
                || rect.left < origin.x
                || rect.top < origin.y
                || rect.right > origin.x + w
                || rect.bottom > origin.y + h
                || rect.right <= rect.left
                || rect.bottom <= rect.top
            {
                continue;
            }
            let x = |v: i32| (v - origin.x) * frame.width as i32 / w;
            let y = |v: i32| (v - origin.y) * frame.height as i32 / h;
            let local = RECT {
                left: x(rect.left),
                right: x(rect.right),
                top: y(rect.top),
                bottom: y(rect.bottom),
            };
            if let Some(mut item) = spot(name.to_string(), Source::Control, local) {
                item.role = el
                    .CachedControlType()
                    .map(control_role)
                    .unwrap_or(Role::Other);
                spots.push(item);
                if spots.len() >= 200 {
                    break;
                }
            }
        }
        Ok(())
    }
}

fn ocr(frame: &Frame, spots: &mut Vec<Spot>) -> Result<()> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    let bytes = STANDARD.decode(frame.image.trim_start_matches("data:image/jpeg;base64,"))?;
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
    writer.WriteBytes(&bytes)?;
    writer.StoreAsync()?.get()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
    let bitmap = decoder
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore)?
        .get()?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let lines = engine.RecognizeAsync(&bitmap)?.get()?.Lines()?;
    for i in 0..lines.Size()?.min(180) {
        let line = lines.GetAt(i)?;
        let words = line.Words()?;
        let mut bbox = RECT {
            left: frame.width as i32,
            top: frame.height as i32,
            right: 0,
            bottom: 0,
        };
        for j in 0..words.Size()?.min(100) {
            let word = words.GetAt(j)?;
            let r = word.BoundingRect()?;
            let rect = RECT {
                left: r.X as i32,
                top: r.Y as i32,
                right: (r.X + r.Width).ceil() as i32,
                bottom: (r.Y + r.Height).ceil() as i32,
            };
            bbox.left = bbox.left.min(rect.left);
            bbox.top = bbox.top.min(rect.top);
            bbox.right = bbox.right.max(rect.right);
            bbox.bottom = bbox.bottom.max(rect.bottom);
            if j < 60 && spots.len() < 1200 && words.Size()? > 1 {
                if let Some(item) = spot(word.Text()?.to_string(), Source::Word, rect) {
                    spots.push(item);
                }
            }
        }
        if let Some(item) = spot(line.Text()?.to_string(), Source::Line, bbox) {
            spots.push(item);
        }
    }
    Ok(())
}

pub(super) fn inspect(frame: &Frame) -> Result<Screen> {
    let _dpi = Pixels::new();
    let (hwnd, target) = find(&frame.target.id)?;
    ensure!(
        frame.target == target && dimensions(hwnd)? == frame.native,
        "{CHANGED}"
    );
    let mut screen = Screen::default();
    let controls = controls(hwnd, frame, &mut screen.spots);
    let text = ocr(frame, &mut screen.spots);
    ensure!(controls.is_ok()||text.is_ok()||!screen.spots.is_empty(),
        "Keine Fenstererkennung verfügbar. Prüfe das Windows-OCR-Sprachpaket oder markiere die Stelle selbst.");
    ensure!(
        find(&target.id)?.1 == target && dimensions(hwnd)? == frame.native,
        "{CHANGED}"
    );
    Ok(screen)
}
