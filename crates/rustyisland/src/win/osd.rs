//! Hides the shell's own volume / brightness / media OSD while the island runs, so the island's
//! mini OSD is the only one on screen. Windows keeps those popups in one dedicated host window —
//! `XamlExplorerHostIslandWindow` on Windows 11, `NativeHWNDHost` on Windows 10 — which we find by
//! its class hierarchy and keep minimized on a timer. Same approach as HideVolumeOSD and
//! FluentFlyout; undocumented internals, so a Windows update can break it. The host is restored on
//! exit.

#![allow(non_snake_case)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{KEYEVENTF_KEYUP, VK_VOLUME_MUTE, keybd_event};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, IsWindow, ShowWindow, SW_MINIMIZE, SW_RESTORE,
};
use windows::core::w;

use super::log::log;

const TICK: Duration = Duration::from_millis(250);

static STOP: AtomicUsize = AtomicUsize::new(0);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
/// The host window we minimized, kept so `shutdown` can restore it.
static OSD: AtomicUsize = AtomicUsize::new(0);

fn find_osd() -> Option<HWND> {
    unsafe {
        // Windows 11 (incl. 25H2): XamlExplorerHostIslandWindow > composition bridge > XAML source.
        let mut after = None;
        while let Ok(outer) = FindWindowExW(None, after, w!("XamlExplorerHostIslandWindow"), None) {
            after = Some(outer);
            let Ok(inner) =
                FindWindowExW(Some(outer), None, w!("Windows.UI.Composition.DesktopWindowContentBridge"), None)
            else {
                continue;
            };
            if FindWindowExW(Some(inner), None, w!("DesktopWindowXamlSource"), None).is_ok() {
                return Some(outer);
            }
        }
        // Same host without requiring the XAML source child.
        let mut after = None;
        while let Ok(outer) = FindWindowExW(None, after, w!("XamlExplorerHostIslandWindow"), None) {
            after = Some(outer);
            if FindWindowExW(Some(outer), None, w!("Windows.UI.Composition.DesktopWindowContentBridge"), None).is_ok() {
                return Some(outer);
            }
        }
        // Windows 10 classic OSD.
        let mut after = None;
        while let Ok(outer) = FindWindowExW(None, after, w!("NativeHWNDHost"), None) {
            after = Some(outer);
            if FindWindowExW(Some(outer), None, w!("DirectUIHWND"), None).is_ok() {
                return Some(outer);
            }
        }
        None
    }
}

/// The host only exists once Windows has shown an OSD; two mute presses create it (mute on, then
/// off again) so the very first volume change doesn't flash the real popup.
fn trigger_creation() {
    unsafe {
        for _ in 0..2 {
            keybd_event(VK_VOLUME_MUTE.0 as u8, 0, Default::default(), 0);
            keybd_event(VK_VOLUME_MUTE.0 as u8, 0, KEYEVENTF_KEYUP, 0);
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

fn valid(hwnd: HWND) -> bool {
    hwnd.0 as usize != 0 && unsafe { IsWindow(Some(hwnd)).as_bool() }
}

fn run() {
    let mut hwnd = HWND::default();
    let mut triggered = false;
    loop {
        if STOP.load(Ordering::Relaxed) != 0 {
            break;
        }
        if !valid(hwnd) {
            hwnd = find_osd().unwrap_or_default();
            if !valid(hwnd) && !triggered {
                triggered = true;
                trigger_creation();
            }
        }
        if valid(hwnd) {
            OSD.store(hwnd.0 as usize, Ordering::Relaxed);
            unsafe {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
        }
        std::thread::sleep(TICK);
    }
}

/// Starts the watchdog thread (idempotent).
pub fn spawn() {
    let mut t = THREAD.lock().unwrap();
    if t.is_some() {
        return;
    }
    STOP.store(0, Ordering::Relaxed);
    *t = Some(std::thread::Builder::new().name("ri-osd".into()).spawn(run).unwrap());
    drop(t);
    log("osd watchdog started");
}

/// Stops the thread and restores the OSD host. Called on exit; safe to call twice.
pub fn shutdown() {
    STOP.store(1, Ordering::Relaxed);
    let t = THREAD.lock().unwrap().take();
    if let Some(t) = t {
        let _ = t.join();
    }
    let old = OSD.swap(0, Ordering::Relaxed);
    if old != 0 {
        unsafe {
            let _ = ShowWindow(HWND(old as *mut _), SW_RESTORE);
        }
    }
    log("osd watchdog stopped");
}
