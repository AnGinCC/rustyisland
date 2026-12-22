//! Battery levels of connected devices: tidying Windows' device names, telling what each one is, and keeping one entry
//! per device (a headset shows up once per Bluetooth service).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mouse,
    Keyboard,
    Headphones,
    Speaker,
    Controller,
    Pen,
    Phone,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub kind: Kind,
    pub percent: u8,
}

const SERVICE_TAILS: [&str; 5] = [" hands-free ag", " hands-free", " avrcp transport", " stereo", " le"];

/// The device's own name, without the Bluetooth service Windows appends.
pub fn clean_name(name: &str) -> String {
    let mut n = name.trim();
    'again: loop {
        for tail in SERVICE_TAILS {
            let cut = n.len().wrapping_sub(tail.len());
            if n.len() > tail.len() && n.is_char_boundary(cut) && n[cut..].eq_ignore_ascii_case(tail) {
                n = n[..cut].trim_end();
                continue 'again;
            }
        }
        return n.to_string();
    }
}

pub fn kind_of(name: &str) -> Kind {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["mouse", "mx master", "mx anywhere", "trackpad", "touchpad"]) {
        Kind::Mouse
    } else if has(&["keyboard", "mx keys", "keychron", "keys-to-go"]) {
        Kind::Keyboard
    } else if has(&["headphone", "headset", "fokus", "earbud", "buds", "airpods", "wh-", "wf-", "earphone"]) {
        Kind::Headphones
    } else if has(&["speaker", "soundcore", "boombox", "jbl flip", "jbl charge"]) {
        Kind::Speaker
    } else if has(&["controller", "gamepad", "xbox", "dualsense", "dualshock", "joy-con"]) {
        Kind::Controller
    } else if has(&["pen", "stylus"]) && !has(&["open"]) {
        Kind::Pen
    } else if has(&["phone", "galaxy s", "pixel "]) {
        Kind::Phone
    } else {
        Kind::Other
    }
}

/// What Windows says about one of a device's entries.
#[derive(Clone, Debug)]
pub struct Reading {
    pub name: String,
    pub battery: Option<u8>,
    pub connected: Option<bool>,
}

/// One entry per device, in name order; levels above 100 are not real. A device's entries each tell part of the story
/// (one has the level, another knows it is connected), so it counts as gone only when none says it is there and one
/// says it is not.
pub fn collect(found: impl IntoIterator<Item = Reading>) -> Vec<Device> {
    let all: Vec<Reading> = found.into_iter().map(|r| Reading { name: clean_name(&r.name), ..r }).collect();
    let mut out: Vec<Device> = Vec::new();
    for r in &all {
        let Some(percent) = r.battery.filter(|p| *p <= 100) else { continue };
        if r.name.is_empty() || out.iter().any(|d| d.name.eq_ignore_ascii_case(&r.name)) {
            continue;
        }
        let same = || all.iter().filter(|o| o.name.eq_ignore_ascii_case(&r.name));
        let gone = same().any(|o| o.connected == Some(false)) && !same().any(|o| o.connected == Some(true));
        if !gone {
            out.push(Device { kind: kind_of(&r.name), name: r.name.clone(), percent });
        }
    }
    out.sort_by_key(|d| d.name.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_headset_listed_per_service_is_one_device() {
        let r = |name: &str, battery, connected| Reading { name: name.into(), battery, connected };
        // the level sits on an entry that says "not connected"; the device's own entry says it is
        let d = collect([
            r("WH-1000XM4 Hands-Free AG", Some(80), Some(false)),
            r("WH-1000XM4", None, Some(true)),
            r("Old Mouse", Some(40), Some(false)),
            r("x", Some(255), None),
        ]);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].name.as_str(), d[0].kind), ("WH-1000XM4", Kind::Headphones));
    }

    #[test]
    fn a_headset_as_windows_reports_it() {
        let r = |name: &str, battery, connected| Reading { name: name.into(), battery, connected };
        let d = collect([
            r("Noble FoKus Artemis Avrcp Transport", None, Some(false)),
            r("Noble FoKus Artemis", None, Some(true)),
            r("Noble FoKus Artemis Hands-Free AG", Some(82), Some(false)),
        ]);
        assert_eq!((d.len(), d[0].name.as_str(), d[0].percent), (1, "Noble FoKus Artemis", 82));
        assert_eq!(d[0].kind, Kind::Headphones);
    }

    #[test]
    fn kinds_follow_the_name() {
        assert_eq!(kind_of("MX Master 3S"), Kind::Mouse);
        assert_eq!(kind_of("Keychron K2"), Kind::Keyboard);
        assert_eq!(kind_of("Xbox Wireless Controller"), Kind::Controller);
        assert_eq!(kind_of("Gadget"), Kind::Other);
    }
}
