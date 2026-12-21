//! Reads rustyfiles' cached iCalendar feeds (`calendar.ics`, `calendar-*.ics`) from `%APPDATA%\rustyfiles`
//! (or `RUSTYFILES_CONFIG_DIR` when set) and emits merged occurrences whenever files or date change.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use island_core::calendar::{self, CalDate, CalOccurrence};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

use super::{Event, Tx};

fn rustyfiles_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("RUSTYFILES_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    if let Some(p) = crate::app::portable() {
        return Some(p.rustyfiles.clone());
    }
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("rustyfiles"))
}

fn find_ics_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let Some(name) = p.file_name().and_then(|s| s.to_str()) else { return false };
            name == "calendar.ics" || (name.starts_with("calendar-") && name.ends_with(".ics"))
        })
        .collect();
    files.sort();
    files
}

fn today_and_offset() -> (CalDate, i32) {
    let st = unsafe { GetLocalTime() };
    let today = CalDate::from_ymd(i32::from(st.wYear), st.wMonth as u8, st.wDay as u8)
        .unwrap_or(CalDate { year: 2026, month: 1, day: 1 });
    let mut tzi = TIME_ZONE_INFORMATION::default();
    let mode = unsafe { GetTimeZoneInformation(&mut tzi) };
    // Windows Bias is UTC - Local (in minutes); negate to get Local - UTC.
    let bias = tzi.Bias
        + match mode {
            2 => tzi.DaylightBias,
            1 => tzi.StandardBias,
            _ => 0,
        };
    (today, -bias)
}

type Fingerprint = (CalDate, Vec<(PathBuf, u64, Option<SystemTime>)>);

fn fingerprint(files: &[PathBuf], today: CalDate) -> Fingerprint {
    let meta = files
        .iter()
        .map(|p| {
            let m = std::fs::metadata(p).ok();
            let len = m.as_ref().map(|x| x.len()).unwrap_or(0);
            let mtime = m.and_then(|x| x.modified().ok());
            (p.clone(), len, mtime)
        })
        .collect();
    (today, meta)
}

fn load_all(files: &[PathBuf], today: CalDate, utc_offset_mins: i32) -> Vec<CalOccurrence> {
    let from = today.add_days(-7);
    let to = today.add_days(62);
    let lists: Vec<Vec<CalOccurrence>> = files
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .map(|text| {
            let events = calendar::parse_ics(&text);
            calendar::expand_occurrences(&events, from, to, utc_offset_mins)
        })
        .collect();
    calendar::merge_feeds(lists)
}

pub fn spawn(tx: Tx) {
    let _ = std::thread::Builder::new().name("ri-calendar".into()).spawn(move || {
        let mut last_fp: Option<Fingerprint> = None;
        loop {
            let (today, offset) = today_and_offset();
            let files = rustyfiles_dir().map(|d| find_ics_files(&d)).unwrap_or_default();
            let fp = fingerprint(&files, today);
            if last_fp.as_ref() != Some(&fp) {
                let has_feeds = !files.is_empty();
                let occurrences = if has_feeds { load_all(&files, today, offset) } else { Vec::new() };
                last_fp = Some(fp);
                if tx.send(Event::Calendar { has_feeds, occurrences }).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(15));
        }
    });
}
