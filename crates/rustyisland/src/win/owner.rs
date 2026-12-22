//! Watching the program the island belongs to (rustyfiles): asked to "close with rustyfiles", the island leaves when it
//! does. Two ways to know whom to watch: a `--quit-with <pid>` argument (the launcher passes its own), or the settings'
//! switch, which follows every running process with the launcher's exe name.

use std::collections::HashMap;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};

pub struct OwnerWatch {
    /// pid -> process handle (SYNCHRONIZE), opened once and kept until it exits.
    handles: HashMap<u32, HANDLE>,
    /// Follow every process whose exe file is this name instead of fixed pids.
    exe: Option<String>,
    /// A watched process was seen running; an empty `handles` after that means it left.
    seen: bool,
    /// Since when none has been running.
    gone_since: Option<std::time::Instant>,
}

/// rustyfiles starting up (at sign-in, or restarting after an update) has moments with no process: wait this long.
const GRACE: std::time::Duration = std::time::Duration::from_secs(20);

/// Every running process as (pid, exe file name).
fn processes() -> Vec<(u32, String)> {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
        let mut out = Vec::new();
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        out
    }
}

fn open(pid: u32) -> Option<HANDLE> {
    unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok() }
}

impl OwnerWatch {
    /// Watch one process (the `--quit-with` argument).
    pub fn pid(pid: u32) -> Self {
        let mut w = OwnerWatch { handles: HashMap::new(), exe: None, seen: true, gone_since: None };
        if let Some(h) = open(pid) {
            w.handles.insert(pid, h);
        }
        w
    }

    /// Watch every process running `exe` (e.g. "rustyfiles.exe"); ones that start later are picked up too.
    pub fn exe(exe: &str) -> Self {
        OwnerWatch { handles: HashMap::new(), exe: Some(exe.to_string()), seen: false, gone_since: None }
    }

    /// Called now and then: true once a process that was watched has exited (or, for `pid`, was already gone).
    pub fn gone(&mut self) -> bool {
        self.handles.retain(|_, h| unsafe { WaitForSingleObject(*h, 0) == WAIT_TIMEOUT });
        if let Some(name) = &self.exe {
            for (pid, exe) in processes() {
                if exe.eq_ignore_ascii_case(name) && !self.handles.contains_key(&pid) {
                    if let Some(h) = open(pid) {
                        self.handles.insert(pid, h);
                    }
                }
            }
        }
        self.seen |= !self.handles.is_empty();
        if !self.seen || !self.handles.is_empty() {
            self.gone_since = None;
            return false;
        }
        // one given process is gone for good; a name may come back
        self.exe.is_none() || self.gone_since.get_or_insert_with(std::time::Instant::now).elapsed() >= GRACE
    }
}

impl Drop for OwnerWatch {
    fn drop(&mut self) {
        for (_, h) in self.handles.drain() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}
