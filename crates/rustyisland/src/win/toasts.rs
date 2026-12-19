//! Notifications: Windows' toasts, read through the notification listener.
//!
//! Windows asks the user once (Settings > Privacy > Notifications) before a program may read them; until then
//! `ToastAccess(false)` goes to the view, which says so in the Notifications tab.

use std::collections::HashSet;
use std::time::Duration;

use island_core::notifications::Notif;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

use super::{Event, Tx, unix_now};

fn logo(n: &UserNotification) -> Option<std::sync::Arc<super::image::Raw>> {
    let info = n.AppInfo().ok()?.DisplayInfo().ok()?;
    let r = info.GetLogo(windows::Foundation::Size { Width: 64.0, Height: 64.0 }).ok()?;
    super::image::decode(&super::image::read_stream(&r)?, 96)
}

fn convert(n: &UserNotification) -> Option<Notif> {
    let app = n.AppInfo().ok()?.DisplayInfo().ok()?.DisplayName().ok()?.to_string();
    let binding = n.Notification().ok()?.Visual().ok()?.GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?).ok()?;
    let mut lines = binding.GetTextElements().ok()?.into_iter().map(|t| t.Text().map(|s| s.to_string()).unwrap_or_default());
    let title = lines.next().unwrap_or_default();
    let body = lines.collect::<Vec<_>>().join("\n");
    Some(Notif { id: n.Id().ok()?, app, title, body, at: unix_now() })
}

pub fn spawn(tx: Tx) {
    std::thread::spawn(move || {
        super::init_com();
        let Ok(listener) = UserNotificationListener::Current() else {
            let _ = tx.send(Event::ToastAccess(false));
            return;
        };
        let allowed = listener.RequestAccessAsync().and_then(|o| o.join()).map(|s| s == UserNotificationListenerAccessStatus::Allowed).unwrap_or(false);
        let _ = tx.send(Event::ToastAccess(allowed));
        if !allowed {
            return;
        }
        let mut known: HashSet<u32> = HashSet::new();
        let mut first = true;
        loop {
            if !super::TOASTS_ON.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(800));
                continue;
            }
            if let Ok(list) = listener.GetNotificationsAsync(NotificationKinds::Toast).and_then(|o| o.join()) {
                let mut now_ids = HashSet::new();
                for n in list {
                    let Ok(id) = n.Id() else { continue };
                    now_ids.insert(id);
                    // what was already in the Action Center when the island started is not news
                    if !first && !known.contains(&id) {
                        if let Some(notif) = convert(&n) {
                            if tx.send(Event::Toast(notif, logo(&n))).is_err() {
                                return;
                            }
                        }
                    }
                }
                known = now_ids;
                first = false;
            }
            std::thread::sleep(Duration::from_millis(800));
        }
    });
}
