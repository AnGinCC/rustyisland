//! "Start with Windows": a value in the current user's Run key (no administrator rights, removable from Task Manager).
//!
//! The value does not name the exe: the store keeps each version in its own folder and deletes old ones, so an entry
//! pointing at `<id>/<version>/rustyisland.exe` dies at the first update that lands while the island is not running
//! (nothing then rewrites it). Instead the entry runs a tiny launcher script from the island's data folder — a path
//! that never changes — and the script resolves `installed.json` at sign-in, starting whatever version is current.

use std::path::{Path, PathBuf};

use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE: PCWSTR = w!("rustyisland");

/// The launcher script's path: inside the island's data folder, which does not change between versions.
fn launcher_path() -> Option<PathBuf> {
    Some(crate::app::data_dir()?.join("launch.vbs"))
}

/// VBScript that starts the version `installed.json` names, falling back to `fallback` (the exe that wrote it, for
/// installs without the store's manifest). `dir` is the add-on folder that holds `installed.json` and the versions.
fn launcher_vbs(dir: &Path, fallback: &Path) -> String {
    format!(
        r#"' Starts the installed version of rustyisland: the store keeps each version in its own folder.
Set fso = CreateObject("Scripting.FileSystemObject")
Set sh = CreateObject("WScript.Shell")
dir = "{dir}"
ver = ""
exe = ""
On Error Resume Next
Set f = fso.OpenTextFile(dir & "\installed.json", 1)
If Err.Number = 0 Then
    j = f.ReadAll
    f.Close
    Set re = New RegExp
    re.IgnoreCase = True
    re.Global = True
    re.Pattern = """(version|exe)""\s*:\s*""([^""]+)"""
    For Each m In re.Execute(j)
        k = LCase(m.SubMatches(0))
        v = m.SubMatches(1)
        If k = "version" And ver = "" Then ver = v
        If k = "exe" And exe = "" Then exe = v
    Next
End If
On Error GoTo 0
ok = (ver <> "" And exe <> "" And InStr(ver, "\") = 0 And InStr(ver, "/") = 0 And InStr(ver, ":") = 0 And ver <> ".." _
    And InStr(exe, "\") = 0 And InStr(exe, "/") = 0 And InStr(exe, ":") = 0 And exe <> "..")
ran = False
If ok Then
    p = dir & "\" & ver & "\" & exe
    If fso.FileExists(p) Then
        sh.Run """" & p & """", 0, False
        ran = True
    End If
End If
If Not ran Then
    fb = "{fallback}"
    If fso.FileExists(fb) Then sh.Run """" & fb & """", 0, False
End If
"#,
        dir = dir.display(),
        fallback = fallback.display()
    )
}

pub fn set(enabled: bool) {
    if enabled {
        if let Ok(exe) = std::env::current_exe() {
            set_to(&exe);
        }
    } else {
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, VALUE);
        }
        if let Some(p) = launcher_path() {
            let _ = std::fs::remove_file(p);
        }
    }
}

pub fn set_to(exe: &std::path::Path) {
    let Some(vbs) = launcher_path() else {
        // No data folder (no APPDATA): the old direct entry is the only option.
        set_run_value(&format!("\"{}\"", exe.display()));
        return;
    };
    // `<id>/<version>/<exe>` -> the add-on folder holding `installed.json`.
    let Some(addon) = exe.parent().and_then(|v| v.parent()) else {
        set_run_value(&format!("\"{}\"", exe.display()));
        return;
    };
    if let Some(dir) = vbs.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&vbs, launcher_vbs(addon, exe)).is_err() {
        set_run_value(&format!("\"{}\"", exe.display()));
        return;
    }
    let wscript = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32")
        .join("wscript.exe");
    set_run_value(&format!("\"{}\" \"{}\"", wscript.display(), vbs.display()));
}

fn set_run_value(value: &str) {
    let value = HSTRING::from(value);
    unsafe {
        let bytes = std::slice::from_raw_parts(value.as_ptr() as *const u8, (value.len() + 1) * 2);
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, VALUE, REG_SZ.0, Some(bytes.as_ptr() as *const _), bytes.len() as u32);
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
