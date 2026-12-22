//! "Start with Windows": a value in the current user's Run key (no administrator rights, removable from Task Manager).

use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

const RUN: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub fn set(enabled: bool) {
    if enabled {
        if let Ok(exe) = std::env::current_exe() {
            set_to(&exe);
        }
    } else {
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, PCWSTR(w!("rustyisland").0));
        }
    }
}

pub fn set_to(exe: &std::path::Path) {
    let value = HSTRING::from(format!("\"{}\"", exe.display()));
    unsafe {
        let bytes = std::slice::from_raw_parts(value.as_ptr() as *const u8, (value.len() + 1) * 2);
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("rustyisland"), REG_SZ.0, Some(bytes.as_ptr() as *const _), bytes.len() as u32);
    }
}

/// Where Windows keeps Task Manager's "Disabled" switch for Run entries.
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");

/// Whether the entry was switched off in Task Manager (Windows then skips it at sign-in).
pub fn disabled_by_windows() -> bool {
    let mut data = [0u8; 12];
    let mut len = data.len() as u32;
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, APPROVED, w!("rustyisland"), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr() as *mut _), Some(&mut len))
    };
    read.is_ok() && data[0] & 1 == 1
}

/// The user switched "start with Windows" on here: forget an older "Disabled".
pub fn allow() {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, w!("rustyisland"));
    }
}
