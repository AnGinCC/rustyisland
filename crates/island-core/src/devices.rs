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
    } else if has(&["headphone", "headset", "earbud", "buds", "airpods", "wh-", "wf-", "earphone"]) {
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

/// One entry per device, in name order; levels above 100 are not real.
pub fn collect(found: impl IntoIterator<Item = (String, u8)>) -> Vec<Device> {
    let mut out: Vec<Device> = Vec::new();
    for (name, percent) in found {
        let name = clean_name(&name);
        if name.is_empty() || percent > 100 || out.iter().any(|d| d.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        out.push(Device { kind: kind_of(&name), name, percent });
    }
    out.sort_by_key(|d| d.name.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_headset_listed_per_service_is_one_device() {
        let d = collect([("WH-1000XM4 Hands-Free AG".to_string(), 80), ("WH-1000XM4".to_string(), 80), ("x".to_string(), 255)]);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].name.as_str(), d[0].kind), ("WH-1000XM4", Kind::Headphones));
    }

    #[test]
    fn kinds_follow_the_name() {
        assert_eq!(kind_of("MX Master 3S"), Kind::Mouse);
        assert_eq!(kind_of("Keychron K2"), Kind::Keyboard);
        assert_eq!(kind_of("Xbox Wireless Controller"), Kind::Controller);
        assert_eq!(kind_of("Gadget"), Kind::Other);
    }
}
