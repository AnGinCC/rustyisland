//! Everything that talks to Windows. Only built on Windows; the logic it feeds lives in `island-core`.

pub mod clipboard;
pub mod cover;
pub mod media;
pub mod toasts;
pub mod window;

use island_core::notifications::Notif;

/// What the background threads tell the view. The view drains them every frame.
pub enum Event {
    Clip(String),
    Toast(Notif),
    /// Windows refused (or allowed) reading notifications.
    ToastAccess(bool),
    Media(Vec<media::Row>),
}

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
