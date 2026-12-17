//! Ein kleiner, klickdurchlässiger Ring markiert das Ziel in der echten App.
//! Der Hinweis bewegt weder den Mauszeiger noch aktiviert er eine Schaltfläche.
use super::{dimensions, find, last_input, win, Pixels, CHANGED, FOCUS};
use crate::mini::{Frame, Point, Stop};
use anyhow::{ensure, Result};
use std::time::{Duration, Instant};
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT},
        Graphics::Gdi::{
            ClientToScreen, CreatePen, CreateSolidBrush, DeleteObject, Ellipse, FillRect, GetDC,
            GetStockObject, ReleaseDC, SelectObject, NULL_BRUSH, PS_SOLID,
        },
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, GetAncestor, GetForegroundWindow,
                PeekMessageW, SetForegroundWindow, SetLayeredWindowAttributes, ShowWindow,
                WindowFromPoint, GA_ROOT, LWA_COLORKEY, MSG, PM_REMOVE, SW_SHOWNOACTIVATE,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
                WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
};

const KEY: COLORREF = COLORREF(0x00010203);
struct Ring(HWND);
impl Drop for Ring {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
impl Ring {
    fn new(pos: POINT) -> Result<Self> {
        unsafe {
            let ring = Self(CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                pos.x - 48,
                pos.y - 48,
                96,
                96,
                None,
                None,
                None,
                None,
            )?);
            SetLayeredWindowAttributes(ring.0, KEY, 255, LWA_COLORKEY)?;
            let _ = ShowWindow(ring.0, SW_SHOWNOACTIVATE);
            Ok(ring)
        }
    }

    fn draw(&self, time: f32) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, self.0, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            let dc = GetDC(self.0);
            if dc.is_invalid() {
                return;
            }
            let fill = CreateSolidBrush(KEY);
            FillRect(
                dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: 96,
                    bottom: 96,
                },
                fill,
            );
            let _ = DeleteObject(fill);
            let previous = SelectObject(dc, GetStockObject(NULL_BRUSH));
            let pulse = 29 + (5.0 * (time * 6.0).sin()).round() as i32;
            for (radius, width, color) in [
                (pulse, 4, 0x00352319),
                (pulse, 2, 0x00d6ee57),
                (17, 8, 0x00352319),
                (17, 5, 0x00d6ee57),
                (13, 2, 0x00ffffff),
            ] {
                let pen = CreatePen(PS_SOLID, width, COLORREF(color));
                let old = SelectObject(dc, pen);
                let _ = Ellipse(dc, 48 - radius, 48 - radius, 49 + radius, 49 + radius);
                SelectObject(dc, old);
                let _ = DeleteObject(pen);
            }
            SelectObject(dc, previous);
            ReleaseDC(self.0, dc);
        }
    }
}

pub(super) fn show(frame: &Frame, point: Point, stop: &Stop) -> Result<()> {
    let _dpi = Pixels::new();
    stop.check()?;
    let (hwnd, target) = find(&frame.target.id)?;
    ensure!(
        frame.target == target && dimensions(hwnd)? == frame.native,
        "{CHANGED}"
    );
    ensure!(
        point.x < frame.width && point.y < frame.height,
        "Ziel außerhalb des Fensters."
    );
    let local = POINT {
        x: point.x as i32 * frame.native.0 / frame.width as i32,
        y: point.y as i32 * frame.native.1 / frame.height as i32,
    };
    let prior = unsafe { GetForegroundWindow() };
    let stamp = last_input()?;
    ensure!(
        win::own_window(prior) && unsafe { SetForegroundWindow(hwnd) }.as_bool(),
        "{FOCUS}"
    );
    let result = (|| -> Result<()> {
        std::thread::sleep(Duration::from_millis(100));
        let mut pos = local;
        ensure!(
            unsafe {
                ClientToScreen(hwnd, &mut pos).as_bool()
                    && GetForegroundWindow() == hwnd
                    && GetAncestor(WindowFromPoint(pos), GA_ROOT) == hwnd
            },
            "{FOCUS}"
        );
        let ring = Ring::new(pos)?;
        let time = Instant::now();
        while time.elapsed() < Duration::from_secs(3) {
            stop.check()?;
            let mut check = local;
            unsafe {
                if GetForegroundWindow() != hwnd
                    || GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0
                    || GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0
                    || !ClientToScreen(hwnd, &mut check).as_bool()
                    || check != pos
                {
                    break;
                }
            }
            ring.draw(time.elapsed().as_secs_f32());
            std::thread::sleep(Duration::from_millis(32));
        }
        Ok(())
    })();
    if unsafe { GetForegroundWindow() } == hwnd && last_input().ok() == Some(stamp) {
        let _ = unsafe { SetForegroundWindow(prior) };
    }
    result
}
