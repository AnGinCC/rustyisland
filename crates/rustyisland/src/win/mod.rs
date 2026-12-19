//! Everything that talks to Windows. Only built on Windows; the logic it feeds lives in `island-core`.

pub mod clipboard;
pub mod cover;
pub mod instance;
pub mod log;
pub mod media;
pub mod toasts;
pub mod startup;
pub mod window;

use island_core::notifications::Notif;

/// What the background threads tell the view. The view drains them every frame.
pub enum Event {
    Clip(String),
    Toast(Notif),
    /// Windows refused (or allowed) reading notifications.
    ToastAccess(bool),
    Media(Vec<media::Row>),
    /// A second start of the program: show the settings.
    OpenSettings,
    Quit,
}

use std::sync::atomic::AtomicBool;

/// The settings' switches, read by the background threads: a feature that is off does not even look.
pub static CLIPBOARD_ON: AtomicBool = AtomicBool::new(true);
pub static TOASTS_ON: AtomicBool = AtomicBool::new(true);
pub static MUSIC_ON: AtomicBool = AtomicBool::new(true);

pub type Tx = std::sync::mpsc::Sender<Event>;

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Every background thread talks to WinRT, which wants COM started on the thread first.
pub fn init_com() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}
