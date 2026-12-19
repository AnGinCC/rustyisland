//! One island at a time. Starting rustyisland again (the Open button in rustyfiles, say) does not stack a second island: it
//! tells the running one to show its settings. `rustyisland.exe --quit` closes the running one.

use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows::core::w;

use super::{Event, Tx};

/// Keeps the mutex for as long as the program runs.
pub struct Guard(#[allow(dead_code)] isize);

fn signal(name: windows::core::PCWSTR) {
    unsafe {
        if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, name) {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
        }
    }
}

/// `Some` when this is the only island (and the guard to keep); `None` when another runs (it has been told).
pub fn acquire(quit: bool) -> Option<Guard> {
    unsafe {
        let Ok(m) = CreateMutexW(None, true, w!("Local\\rustyisland.instance")) else { return Some(Guard(0)) };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if quit {
                signal(w!("Local\\rustyisland.quit"));
            } else {
                signal(w!("Local\\rustyisland.settings"));
            }
            let _ = CloseHandle(m);
            return None;
        }
        if quit {
            // nothing is running: nothing to close
            let _ = CloseHandle(m);
            return None;
        }
        Some(Guard(m.0 as isize))
    }
}

pub fn listen(tx: Tx) {
    unsafe {
        let settings = CreateEventW(None, false, false, w!("Local\\rustyisland.settings")).map(|h| h.0 as isize);
        let quit = CreateEventW(None, false, false, w!("Local\\rustyisland.quit")).map(|h| h.0 as isize);
        let (Ok(settings), Ok(quit)) = (settings, quit) else { return };
        std::thread::spawn(move || {
            loop {
                let s = unsafe { WaitForSingleObject(HANDLE(settings as *mut _), 250) };
                if s == WAIT_OBJECT_0 && tx.send(Event::OpenSettings).is_err() {
                    return;
                }
                let q = unsafe { WaitForSingleObject(HANDLE(quit as *mut _), 0) };
                if q == WAIT_OBJECT_0 {
                    let _ = tx.send(Event::Quit);
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
    }
}
