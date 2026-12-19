//! The island's window: no taskbar button, never takes focus, always on top; and the pointer, read from Windows.

use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW,
    SetWindowPos, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

pub fn hwnd(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// Tool window (no taskbar button, not in Alt+Tab), never activated by a click, above everything.
pub fn make_overlay(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as isize);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// While the pointer is not over the island, clicks go through the window to whatever lies below it.
pub fn set_click_through(hwnd: HWND, through: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let bit = WS_EX_TRANSPARENT.0 as isize;
        let new = if through { ex | bit } else { ex & !bit };
        if new != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
        }
    }
}

/// The pointer in physical screen pixels.
pub fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p).ok()? };
    Some((p.x, p.y))
}

use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, HRGN, RGN_AND, RGN_OR};
use windows::Win32::Graphics::Gdi::SetWindowRgn;
use windows::Win32::UI::WindowsAndMessaging::{SWP_NOZORDER, SetForegroundWindow};

/// Clips the window to the island's shape: whatever the window holds outside it (transparent margin, a backdrop that would
/// otherwise fill the whole window, a stray white frame) is simply not there. Physical px, window coordinates.
/// `top` and `bottom` are the corner radii.
pub fn set_region(hwnd: HWND, x0: i32, y0: i32, x1: i32, y1: i32, top: i32, bottom: i32) {
    unsafe {
        let h = (y1 - y0).max(1);
        let mid = y0 + h / 2;
        let cap = |r: i32| r.clamp(0, h / 2).min((x1 - x0) / 2);
        let (top, bottom) = (cap(top), cap(bottom));
        // the upper half with the top radius, the lower half with the bottom radius
        let part = |radius: i32, ya: i32, yb: i32| -> HRGN {
            let round = if radius > 0 {
                CreateRoundRectRgn(x0, y0, x1 + 1, y1 + 1, radius * 2, radius * 2)
            } else {
                CreateRectRgn(x0, y0, x1, y1)
            };
            let slab = CreateRectRgn(x0, ya, x1, yb);
            let _ = CombineRgn(Some(round), Some(round), Some(slab), RGN_AND);
            let _ = DeleteObject(slab.into());
            round
        };
        let upper = part(top, y0, mid);
        let lower = part(bottom, mid, y1);
        let _ = CombineRgn(Some(upper), Some(upper), Some(lower), RGN_OR);
        let _ = DeleteObject(lower.into());
        // the window owns the region from here on
        SetWindowRgn(hwnd, Some(upper), true);
    }
}

/// Nothing of the window is shown (a full-screen program is in front).
pub fn clear_region(hwnd: HWND) {
    unsafe {
        let empty = CreateRectRgn(0, 0, 0, 0);
        SetWindowRgn(hwnd, Some(empty), true);
    }
}

/// Moves and sizes the window, in physical px.
pub fn place(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// Another program's window can take the top of the stack (a maximized one, a menu): say it again now and then.
pub fn keep_on_top(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// The island takes keyboard focus while a text field is in use (the clipboard search), and gives it back after.
pub fn set_focusable(hwnd: HWND, focusable: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let bit = WS_EX_NOACTIVATE.0 as isize;
        let new = if focusable { ex & !bit } else { ex | bit };
        if new != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
        }
        if focusable {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::Foundation::{POINT as Pt, RECT};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

/// The monitor under a point (physical px): its rectangle and its scale (1.0 = 96 dpi).
pub fn monitor_at(x: i32, y: i32) -> Option<((i32, i32, i32, i32), f32)> {
    unsafe {
        let mon = MonitorFromPoint(Pt { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return None;
        }
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let r = mi.rcMonitor;
        Some(((r.left, r.top, r.right, r.bottom), dx as f32 / 96.0))
    }
}

/// Where the window is, physical px: (x, y, w, h).
pub fn placement(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r).ok()? };
    Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
}
