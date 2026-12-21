//! Notifications: Windows' toasts, read through the notification listener.
//!
//! Seeds existing Action Center notifications quietly on startup (with app icons, no peek banner),
//! then peeks for new arrivals. Falls back through WinRT `GetLogo`, `shell:AppsFolder`, and running exe icons.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use island_core::notifications::Notif;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

use super::image::{self, Raw};
use super::{Event, Tx, unix_now};

fn resolve_logo(
    n: &UserNotification,
    aumid: &str,
    display: &str,
    cache: &mut HashMap<String, Option<Arc<Raw>>>,
) -> Option<Arc<Raw>> {
    // 1. Try WinRT toast app logo directly.
    let direct = n
        .AppInfo()
        .ok()
        .and_then(|ai| ai.DisplayInfo().ok())
        .and_then(|di| di.GetLogo(windows::Foundation::Size { Width: 64.0, Height: 64.0 }).ok())
        .and_then(|r| image::read_stream(&r))
        .and_then(|bytes| image::decode(&bytes, 96))
        .filter(|raw| image::has_visible_pixels(raw));
    if let Some(raw) = direct {
        if !aumid.is_empty() {
            cache.insert(aumid.to_string(), Some(raw.clone()));
        }
        return Some(raw);
    }

    // 2. Fallback to cached or freshly resolved AUMID / display-name app icon.
    let key = if !aumid.is_empty() { aumid } else { display };
    if key.is_empty() {
        return None;
    }
    if let Some(hit) = cache.get(key) {
        return hit.clone();
    }
    let found = (!aumid.is_empty())
        .then(|| super::appicon::for_app(aumid))
        .flatten()
        .or_else(|| (!display.is_empty() && display != aumid).then(|| super::appicon::for_app(display)).flatten());
    cache.insert(key.to_string(), found.clone());
    found
}

fn convert(n: &UserNotification) -> Option<(Notif, String, String)> {
    let id = n.Id().ok()?;
    let (aumid, mut app) = match n.AppInfo() {
        Ok(info) => (
            info.AppUserModelId().map(|s| s.to_string()).unwrap_or_default(),
            info.DisplayInfo().and_then(|d| d.DisplayName()).map(|s| s.to_string()).unwrap_or_default(),
        ),
        Err(_) => (String::new(), String::new()),
    };
    if app.trim().is_empty() || app.starts_with("ms-resource:") {
        app = if !aumid.is_empty() { super::appicon::app_display_fallback(&aumid) } else { "App".to_string() };
    }
    let binding = n.Notification().ok()?.Visual().ok()?.GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?).ok()?;
    let mut lines = binding.GetTextElements().ok()?.into_iter().map(|t| t.Text().map(|s| s.to_string()).unwrap_or_default());
    let title = lines.next().unwrap_or_default();
    let body = lines.collect::<Vec<_>>().join("\n");
    Some((Notif { id, app: app.clone(), title, body, at: unix_now() }, aumid, app))
}

pub fn spawn(tx: Tx) {
    std::thread::spawn(move || {
        super::init_com();
        let Ok(listener) = UserNotificationListener::Current() else {
            let _ = tx.send(Event::ToastAccess(false));
            return;
        };
        let allowed = listener
            .RequestAccessAsync()
            .and_then(|o| o.join())
            .map(|s| s == UserNotificationListenerAccessStatus::Allowed)
            .unwrap_or(false);
        let _ = tx.send(Event::ToastAccess(allowed));
        if !allowed {
            return;
        }
        let mut known: HashSet<u32> = HashSet::new();
        let mut icon_cache: HashMap<String, Option<Arc<Raw>>> = HashMap::new();
        let mut first = true;
        loop {
            if let Ok(list) = listener.GetNotificationsAsync(NotificationKinds::Toast).and_then(|o| o.join()) {
                let mut now_ids = HashSet::new();
                let mut items: Vec<UserNotification> = Vec::new();
                for n in list {
                    if let Ok(id) = n.Id() {
                        now_ids.insert(id);
                        items.push(n);
                    }
                }
                if first {
                    // Seed up to the latest 10 existing notifications quietly without peeking.
                    let start = items.len().saturating_sub(10);
                    for n in &items[start..] {
                        if let Some((notif, aumid, display)) = convert(n) {
                            let icon = resolve_logo(n, &aumid, &display, &mut icon_cache);
                            if tx.send(Event::Toast { notif, icon, peek: false }).is_err() {
                                return;
                            }
                        }
                    }
                } else {
                    for n in &items {
                        let Ok(id) = n.Id() else { continue };
                        if !known.contains(&id) {
                            if let Some((notif, aumid, display)) = convert(n) {
                                let icon = resolve_logo(n, &aumid, &display, &mut icon_cache);
                                if tx.send(Event::Toast { notif, icon, peek: true }).is_err() {
                                    return;
                                }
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
