//! The clipboard: watched for new text, and written to when an entry is clicked.
//!
//! Windows has no cheap "changed" callback without a window of our own, but it counts changes
//! (`GetClipboardSequenceNumber`), so the thread asks that number four times a second and reads the clipboard only when it moved.

use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::core::w;

use super::{Event, Tx};

const CF_UNICODETEXT: u32 = 13;

/// Password managers mark what they put on the clipboard with these (Windows' own "exclude from history" formats):
/// such a copy is never recorded.
fn marked_sensitive() -> bool {
    unsafe {
        let exclude = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        let no_history = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if exclude != 0 && IsClipboardFormatAvailable(exclude).is_ok() {
            return true;
        }
        if no_history != 0 && IsClipboardFormatAvailable(no_history).is_ok() {
            if let Ok(h) = GetClipboardData(no_history) {
                let g = HGLOBAL(h.0);
                let p = GlobalLock(g) as *const u32;
                let value = if p.is_null() { 1 } else { *p };
                let _ = GlobalUnlock(g);
                return value == 0;
            }
        }
        false
    }
}

fn read_text() -> Option<String> {
    unsafe {
        // another program may hold the clipboard for a moment
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if !opened {
            return None;
        }
        let text = (|| {
            if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() || marked_sensitive() {
                return None;
            }
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            let _ = GlobalUnlock(g);
            Some(s)
        })();
        let _ = CloseClipboard();
        text
    }
}

pub fn spawn(tx: Tx) {
    std::thread::spawn(move || {
        let mut last = unsafe { GetClipboardSequenceNumber() };
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let now = unsafe { GetClipboardSequenceNumber() };
            if now == last {
                continue;
            }
            last = now;
            if !super::CLIPBOARD_ON.load(std::sync::atomic::Ordering::Relaxed) {
                continue;
            }
            if let Some(text) = read_text() {
                if tx.send(Event::Clip(text)).is_err() {
                    return;
                }
            }
        }
    });
}

/// Puts `text` on the clipboard (a click on an entry).
pub fn set_text(text: &str) -> bool {
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let ok = (|| {
            EmptyClipboard().ok()?;
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let g = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).ok()?;
            let p = GlobalLock(g) as *mut u16;
            if p.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            let _ = GlobalUnlock(g);
            // on success the clipboard owns the memory
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(g.0))).ok()?;
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}
