//! Everything that talks to Windows. Only built on Windows; the logic it feeds lives in `island-core`.

pub mod appicon;
pub mod brightness;
pub mod calendar;
pub mod clipboard;
pub mod devices;
pub mod cover;
pub mod image;
pub mod instance;
pub mod log;
pub mod media;
pub mod osd;
pub mod owner;
pub mod startup;
pub mod sysinfo;
pub mod toasts;
pub mod update;
pub mod volume;
pub mod window;

use island_core::calendar::CalOccurrence;
use island_core::cover::Cover;
use island_core::notifications::Notif;

/// What the background threads tell the view. The view drains them when polled.
pub enum Event {
    Clip(String),
    ClipImage(clipboard::ClipImage),
    /// A toast, its app icon, and whether it should trigger a peek banner (false for startup seed).
    Toast {
        notif: Notif,
        icon: Option<std::sync::Arc<image::Raw>>,
        peek: bool,
    },
    /// The speakers' volume (0 to 1), mute state, and whether an external change triggered it (for OSD).
    Volume {
        level: f32,
        muted: bool,
        external: bool,
    },
    /// Display brightness changed externally (0 to 1).
    Brightness(f32),
    /// System battery, locale 12h/24h time, date, and calendar names.
    SysInfo(sysinfo::SysInfo),
    /// Rusty calendar `.ics` feed snapshot.
    Calendar {
        has_feeds: bool,
        occurrences: Vec<CalOccurrence>,
    },
    /// Windows refused (or allowed) reading notifications.
    ToastAccess(bool),
    /// A website's own icon, fetched after its notification was already shown.
    ToastIcon { id: u32, icon: std::sync::Arc<image::Raw> },
    Media(Vec<media::Row>),
    Devices(Vec<island_core::devices::Device>),
    /// The right-click menu closed, with the chosen item if any.
    Menu(Option<u32>),
    /// Foreground window coverage changed on the island's monitor.
    Cover(Cover),
    /// A second start of the program: show the settings.
    OpenSettings,
    Quit,
}

use std::sync::atomic::AtomicBool;

/// Kept always-on since tabs cannot be disabled; retained for background worker compatibility.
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
