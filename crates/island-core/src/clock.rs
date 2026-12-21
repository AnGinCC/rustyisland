//! Pure locale-aware time and date formatting (adapted from rustyfiles' `rf-win/src/dock/clock.rs`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockFormats {
    pub time: String,
    pub date: String,
    pub am: String,
    pub pm: String,
}

impl Default for ClockFormats {
    fn default() -> Self {
        Self {
            time: "HH:mm".into(),
            date: "dd.MM.yyyy".into(),
            am: "AM".into(),
            pm: "PM".into(),
        }
    }
}

/// Locale day-of-week and month names (`0 = Monday .. 6 = Sunday`, `0 = January .. 11 = December`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleNames {
    pub days_short: [String; 7],
    pub months_short: [String; 12],
    pub months_full: [String; 12],
}

impl Default for LocaleNames {
    fn default() -> Self {
        Self {
            days_short: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map(String::from),
            months_short: [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ]
            .map(String::from),
            months_full: [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ]
            .map(String::from),
        }
    }
}

/// Day of week for a Gregorian calendar date, `0 = Monday .. 6 = Sunday` (Sakamoto's algorithm).
pub fn weekday_mon0(year: i32, month: u8, day: u8) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = (month as usize).clamp(1, 12);
    let d = i32::from(day.clamp(1, 31));
    let mut y = year;
    if m < 3 {
        y -= 1;
    }
    let sun0 = (y + y / 4 - y / 100 + y / 400 + T[m - 1] + d).rem_euclid(7) as usize;
    (sun0 + 6) % 7
}

/// Formats a Windows locale time/date pattern (`h/hh`, `H/HH`, `m/mm`, `s/ss`, `t/tt`, `d/dd/ddd/dddd`, `M/MM/MMM/MMMM`, `y/yy/yyyy`, `'quoted'`).
pub fn format_pattern(
    pattern: &str,
    t: &ClockTime,
    am: &str,
    pm: &str,
    names: Option<&LocaleNames>,
) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        out.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if !matches!(c, 'd' | 'M' | 'y' | 'h' | 'H' | 'm' | 's' | 't') {
            out.push(c);
            i += 1;
            continue;
        }
        let mut n = 1;
        while chars.get(i + n) == Some(&c) {
            n += 1;
        }
        let hour12 = if t.hour.is_multiple_of(12) {
            12
        } else {
            t.hour % 12
        };
        let two = |v: u32| format!("{v:02}");
        match c {
            'd' => match (n, names) {
                (1, _) => out.push_str(&t.day.to_string()),
                (3.., Some(ln)) => {
                    out.push_str(&ln.days_short[weekday_mon0(i32::from(t.year), t.month, t.day)])
                }
                _ => out.push_str(&two(u32::from(t.day))),
            },
            'M' => match (n, names) {
                (1, _) => out.push_str(&t.month.to_string()),
                (3, Some(ln)) => {
                    out.push_str(&ln.months_short[(t.month as usize).clamp(1, 12) - 1])
                }
                (4.., Some(ln)) => {
                    out.push_str(&ln.months_full[(t.month as usize).clamp(1, 12) - 1])
                }
                _ => out.push_str(&two(u32::from(t.month))),
            },
            'y' => match n {
                1 => out.push_str(&(t.year % 100).to_string()),
                2 => out.push_str(&two(u32::from(t.year % 100))),
                _ => out.push_str(&format!("{:04}", t.year)),
            },
            'h' => out.push_str(&if n == 1 {
                hour12.to_string()
            } else {
                two(u32::from(hour12))
            }),
            'H' => out.push_str(&if n == 1 {
                t.hour.to_string()
            } else {
                two(u32::from(t.hour))
            }),
            'm' => out.push_str(&if n == 1 {
                t.minute.to_string()
            } else {
                two(u32::from(t.minute))
            }),
            's' => out.push_str(&if n == 1 {
                t.second.to_string()
            } else {
                two(u32::from(t.second))
            }),
            't' => {
                let word = if t.hour < 12 { am } else { pm };
                if n == 1 {
                    out.extend(word.chars().next());
                } else {
                    out.push_str(word);
                }
            }
            _ => {}
        }
        i += n;
    }
    out
}

/// Formats any `(hour, minute)` (e.g. a calendar event start time) using the user's system 12h vs 24h pattern.
pub fn format_time_hm(hour: u8, minute: u8, fmt: &ClockFormats) -> String {
    let t = ClockTime {
        year: 2026,
        month: 1,
        day: 1,
        hour: hour.min(23),
        minute: minute.min(59),
        second: 0,
    };
    format_pattern(&fmt.time, &t, &fmt.am, &fmt.pm, None)
}

/// Short human-friendly date for the idle notch (e.g. `"Sun, Dec 20"`).
pub fn format_short_date(t: &ClockTime, names: &LocaleNames) -> String {
    let dow = &names.days_short[weekday_mon0(i32::from(t.year), t.month, t.day)];
    let mon = &names.months_short[(t.month as usize).clamp(1, 12) - 1];
    format!("{dow}, {mon} {}", t.day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(h: u8, m: u8) -> ClockTime {
        ClockTime {
            year: 2026,
            month: 12,
            day: 20,
            hour: h,
            minute: m,
            second: 7,
        }
    }

    #[test]
    fn us_12h_and_eu_24h_formats() {
        let us = ClockFormats {
            time: "h:mm tt".into(),
            date: "M/d/yyyy".into(),
            am: "AM".into(),
            pm: "PM".into(),
        };
        let fr = ClockFormats {
            time: "HH:mm".into(),
            date: "dd/MM/yyyy".into(),
            am: "AM".into(),
            pm: "PM".into(),
        };
        assert_eq!(format_time_hm(0, 0, &us), "12:00 AM");
        assert_eq!(format_time_hm(0, 0, &fr), "00:00");
        assert_eq!(format_time_hm(12, 0, &us), "12:00 PM");
        assert_eq!(format_time_hm(12, 0, &fr), "12:00");
        assert_eq!(format_time_hm(14, 5, &us), "2:05 PM");
        assert_eq!(format_time_hm(14, 5, &fr), "14:05");
        assert_eq!(format_time_hm(9, 30, &us), "9:30 AM");
    }

    #[test]
    fn quoted_literals_and_short_date() {
        let names = LocaleNames::default();
        assert_eq!(
            format_pattern("HH 'h' mm", &at(14, 5), "AM", "PM", Some(&names)),
            "14 h 05"
        );
        assert_eq!(
            format_pattern("'it''s' H", &at(7, 3), "AM", "PM", Some(&names)),
            "it's 7"
        );
        // 2026-12-20 is Sunday (mon0 = 6)
        assert_eq!(weekday_mon0(2026, 12, 20), 6);
        assert_eq!(format_short_date(&at(14, 5), &names), "Sun, Dec 20");
    }
}
