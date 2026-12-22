//! Moving over to a newer version the store has just installed beside this one.

use std::path::PathBuf;

/// The newer installed program, once it is on disk.
pub fn installed_elsewhere() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let json = std::fs::read_to_string(exe.parent()?.parent()?.join("installed.json")).ok()?;
    island_core::update::other_version(&exe, &json).filter(|p| p.is_file())
}

/// Starts `exe` with our arguments; it waits for this process to end before taking over.
pub fn hand_over(exe: &std::path::Path) -> bool {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--after") {
        args.drain(i..(i + 2).min(args.len()));
    }
    args.extend(["--after".to_string(), std::process::id().to_string()]);
    std::process::Command::new(exe).args(args).spawn().is_ok()
}
