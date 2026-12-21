//! Pure calendar arithmetic, rustyfiles `.ics` parser (with `VALARM` reminders and recurrences),
//! feed merging, week strip, and upcoming-event reminder selection.

use std::collections::HashSet;

/// A proleptic Gregorian civil date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

/// Local wall-clock time (hour 0..=23, minute 0..=59).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalTime {
    pub hour: u8,
    pub minute: u8,
}

impl CalTime {
    pub fn new(hour: u8, minute: u8) -> Self {
        Self {
            hour: hour.min(23),
            minute: minute.min(59),
        }
    }

    pub fn total_minutes(self) -> i32 {
        i32::from(self.hour) * 60 + i32::from(self.minute)
    }
}

pub fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
pub fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Inverse of [`days_from_civil`].
pub fn civil_from_days(z: i64) -> CalDate {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    CalDate {
        year: year as i32,
        month: m as u8,
        day: d as u8,
    }
}

impl CalDate {
    pub fn from_ymd(year: i32, month: u8, day: u8) -> Option<Self> {
        let max = days_in_month(year, month);
        (max > 0 && day >= 1 && day <= max).then_some(Self { year, month, day })
    }

    pub fn to_epoch_days(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    pub fn add_days(self, n: i64) -> Self {
        civil_from_days(self.to_epoch_days() + n)
    }

    pub fn days_since(self, other: Self) -> i64 {
        self.to_epoch_days() - other.to_epoch_days()
    }

    pub fn add_months(self, n: i32) -> Self {
        let total =
            i64::from(self.year) * 12 + i64::from(self.month.saturating_sub(1)) + i64::from(n);
        let year = total.div_euclid(12) as i32;
        let month = total.rem_euclid(12) as u8 + 1;
        let day = self.day.min(days_in_month(year, month).max(1));
        Self { year, month, day }
    }

    /// `0 = Monday .. 6 = Sunday`.
    pub fn weekday_mon0(self) -> u8 {
        ((self.to_epoch_days() + 3).rem_euclid(7)) as u8
    }
}

/// The 7 days of `anchor`'s week starting on `first_dow` (`0 = Monday .. 6 = Sunday`).
pub fn week_strip(anchor: CalDate, first_dow: u8) -> [CalDate; 7] {
    let first = first_dow % 7;
    let back = (i64::from(anchor.weekday_mon0()) - i64::from(first)).rem_euclid(7);
    let start = anchor.add_days(-back);
    std::array::from_fn(|i| start.add_days(i as i64))
}

/// The month of `anchor` as weeks of 7 (`first_dow`: `0 = Monday .. 6 = Sunday`): `None` pads the days of the neighbouring months.
pub fn month_grid(anchor: CalDate, first_dow: u8) -> Vec<[Option<CalDate>; 7]> {
    let first_of = CalDate { day: 1, ..anchor };
    let lead = (i64::from(first_of.weekday_mon0()) - i64::from(first_dow % 7)).rem_euclid(7) as usize;
    let days = days_in_month(anchor.year, anchor.month) as usize;
    let mut cells: Vec<Option<CalDate>> = vec![None; lead];
    cells.extend((0..days).map(|i| Some(first_of.add_days(i as i64))));
    while cells.len() % 7 != 0 {
        cells.push(None);
    }
    cells.chunks(7).map(|w| std::array::from_fn(|i| w[i])).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    Day(CalDate),
    Local(CalDate, CalTime),
    Utc(CalDate, CalTime),
}

impl When {
    fn local(self, utc_offset_mins: i32) -> (CalDate, Option<CalTime>) {
        match self {
            When::Day(d) => (d, None),
            When::Local(d, t) => (d, Some(t)),
            When::Utc(d, t) => {
                let total = d.to_epoch_days() * 1440
                    + i64::from(t.total_minutes())
                    + i64::from(utc_offset_mins);
                let day = civil_from_days(total.div_euclid(1440));
                let mins = total.rem_euclid(1440) as i32;
                (
                    day,
                    Some(CalTime::new((mins / 60) as u8, (mins % 60) as u8)),
                )
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    freq: Freq,
    interval: u32,
    count: Option<u32>,
    until: Option<When>,
    by_day: Vec<u8>, // 0 = Monday .. 6 = Sunday
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalEvent {
    uid: String,
    summary: String,
    location: String,
    start: When,
    end: Option<When>,
    duration_mins: Option<i64>,
    rule: Option<Rule>,
    except: Vec<When>,
    reminder_mins: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalOccurrence {
    pub day: CalDate,
    /// `None` for whole-day events.
    pub start: Option<CalTime>,
    pub end: Option<CalTime>,
    pub summary: String,
    pub location: String,
    /// Reminder lead time in minutes before `start` from `VALARM` `TRIGGER` (e.g. `-PT15M` -> `Some(15)`).
    pub reminder_mins: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpcomingEvent {
    pub summary: String,
    pub start: CalTime,
    /// Signed minutes until event start (`<= 0` while in progress).
    pub minutes_until: i32,
    pub in_progress: bool,
}

const MAX_SPAN_DAYS: i64 = 366;
const MAX_STEPS: u32 = 50_000;
const MAX_REMINDER_MINS: u32 = 7 * 1440;

#[derive(Default)]
struct Draft {
    uid: String,
    summary: String,
    location: String,
    start: Option<When>,
    end: Option<When>,
    duration_days: Option<i64>,
    duration_mins: Option<i64>,
    rule: Option<Rule>,
    except: Vec<When>,
    recurrence_id: Option<When>,
    reminder_mins: Option<u32>,
    cancelled: bool,
}

impl Draft {
    fn take_event_prop(&mut self, name: &str, params: &str, value: &str) {
        match name {
            "UID" => self.uid = value.to_string(),
            "SUMMARY" => self.summary = unescape(value),
            "LOCATION" => self.location = unescape(value),
            "STATUS" => self.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
            "DTSTART" => self.start = parse_when(params, value),
            "DTEND" => self.end = parse_when(params, value),
            "DURATION" => {
                if let Some((days, mins)) = parse_duration(value) {
                    self.duration_days = days;
                    self.duration_mins = mins;
                }
            }
            "RRULE" => self.rule = parse_rule(value),
            "EXDATE" => {
                for part in value.split(',') {
                    if let Some(w) = parse_when(params, part) {
                        self.except.push(w);
                    }
                }
            }
            "RECURRENCE-ID" => self.recurrence_id = parse_when(params, value),
            _ => {}
        }
    }

    fn take_alarm_prop(&mut self, name: &str, value: &str) {
        if name == "TRIGGER"
            && let Some(mins) = parse_alarm_trigger_mins(value)
        {
            self.reminder_mins = Some(self.reminder_mins.map_or(mins, |prev| prev.max(mins)));
        }
    }
}

/// Parses an iCalendar text (stripping rustyfiles' optional `X-RUSTYFILES-FEED:...` first line).
pub fn parse_ics(text: &str) -> Vec<CalEvent> {
    let body = match text.split_once('\n') {
        Some((first, rest)) if first.trim_start().starts_with("X-RUSTYFILES-FEED:") => rest,
        _ => text,
    };
    let mut events = Vec::new();
    let mut moved: Vec<(String, When)> = Vec::new();
    let mut cur: Option<Draft> = None;
    let mut alarm_depth = 0u32;

    for line in unfold(body) {
        let Some((name, params, value)) = split_property(&line) else {
            continue;
        };
        match (name.as_str(), cur.as_mut()) {
            ("BEGIN", None) if value.eq_ignore_ascii_case("VEVENT") => {
                cur = Some(Draft::default());
                alarm_depth = 0;
            }
            ("BEGIN", Some(_)) if value.eq_ignore_ascii_case("VALARM") => {
                alarm_depth += 1;
            }
            ("END", Some(_)) if value.eq_ignore_ascii_case("VALARM") => {
                alarm_depth = alarm_depth.saturating_sub(1);
            }
            ("END", Some(_)) if value.eq_ignore_ascii_case("VEVENT") && alarm_depth == 0 => {
                let d = cur.take().unwrap_or_default();
                if d.cancelled {
                    if let Some(day) = d.recurrence_id {
                        moved.push((d.uid, day));
                    }
                    continue;
                }
                if let Some(day) = d.recurrence_id {
                    moved.push((d.uid.clone(), day));
                }
                if let Some(start) = d.start {
                    let end = match (d.end, start, d.duration_days) {
                        (Some(e), _, _) => Some(e),
                        (None, When::Day(s), Some(days)) if days > 0 => {
                            Some(When::Day(s.add_days(days)))
                        }
                        _ => None,
                    };
                    events.push(CalEvent {
                        uid: d.uid,
                        summary: d.summary,
                        location: d.location,
                        start,
                        end,
                        duration_mins: d.duration_mins,
                        rule: if d.recurrence_id.is_some() {
                            None
                        } else {
                            d.rule
                        },
                        except: d.except,
                        reminder_mins: d.reminder_mins,
                    });
                }
            }
            (_, Some(d)) => {
                if alarm_depth > 0 {
                    d.take_alarm_prop(&name, &value);
                } else {
                    d.take_event_prop(&name, &params, &value);
                }
            }
            _ => {}
        }
    }

    for e in events.iter_mut().filter(|e| e.rule.is_some()) {
        for (uid, day) in &moved {
            if *uid == e.uid && !e.except.contains(day) {
                e.except.push(*day);
            }
        }
    }
    events
}

/// Expands events falling within `from..=to` in local time (`utc_offset_mins = local - UTC`).
pub fn expand_occurrences(
    events: &[CalEvent],
    from: CalDate,
    to: CalDate,
    utc_offset_mins: i32,
) -> Vec<CalOccurrence> {
    let mut out = Vec::new();
    for e in events {
        let (first_day, start_time) = e.start.local(utc_offset_mins);
        let span = match (e.start, e.end) {
            (When::Day(s), Some(When::Day(end))) => end.days_since(s).clamp(1, MAX_SPAN_DAYS),
            _ => 1,
        };
        let end_time = match (start_time, e.end, e.duration_mins) {
            (Some(st), Some(end_w), _) => {
                let (end_day, et) = end_w.local(utc_offset_mins);
                et.map(|t| {
                    if end_day > first_day && t <= st {
                        CalTime::new(23, 59)
                    } else {
                        t
                    }
                })
            }
            (Some(st), None, Some(mins)) if mins > 0 => {
                let end_total = (i64::from(st.total_minutes()) + mins).min(23 * 60 + 59) as i32;
                Some(CalTime::new((end_total / 60) as u8, (end_total % 60) as u8))
            }
            _ => None,
        };

        let mut push = |start_day: CalDate| {
            for k in 0..span {
                let day = start_day.add_days(k);
                if day >= from && day <= to {
                    out.push(CalOccurrence {
                        day,
                        start: start_time,
                        end: end_time,
                        summary: e.summary.clone(),
                        location: e.location.clone(),
                        reminder_mins: e.reminder_mins,
                    });
                }
            }
        };

        match &e.rule {
            None => push(first_day),
            Some(r) => {
                let except: Vec<CalDate> = e
                    .except
                    .iter()
                    .map(|w| w.local(utc_offset_mins).0)
                    .collect();
                let until = r.until.map(|u| u.local(utc_offset_mins).0);
                for start_day in rule_starts(first_day, r, until, to) {
                    if !except.contains(&start_day) && start_day.add_days(span - 1) >= from {
                        push(start_day);
                    }
                }
            }
        }
    }
    sort_occurrences(&mut out);
    out
}

/// Merges occurrences across multiple `.ics` feeds, deduplicating shared events and keeping the earliest reminder.
pub fn merge_feeds(lists: Vec<Vec<CalOccurrence>>) -> Vec<CalOccurrence> {
    let mut out: Vec<CalOccurrence> = Vec::new();
    let mut index: HashSet<(CalDate, Option<CalTime>, String, String)> = HashSet::new();
    for list in lists {
        for o in list {
            let key = (o.day, o.start, o.summary.clone(), o.location.clone());
            if index.insert(key) {
                out.push(o);
            } else if let Some(existing) = out.iter_mut().find(|x| {
                x.day == o.day
                    && x.start == o.start
                    && x.summary == o.summary
                    && x.location == o.location
            }) {
                existing.reminder_mins = match (existing.reminder_mins, o.reminder_mins) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };
                if existing.end.is_none() {
                    existing.end = o.end;
                }
            }
        }
    }
    sort_occurrences(&mut out);
    out
}

fn sort_occurrences(list: &mut [CalOccurrence]) {
    list.sort_by(|a, b| {
        (a.day, a.start.is_some(), a.start, &a.summary).cmp(&(
            b.day,
            b.start.is_some(),
            b.start,
            &b.summary,
        ))
    });
}

/// Selects the soonest timed event whose reminder window has started (including midnight rollover) and hasn't ended yet.
pub fn upcoming_reminder(
    occs: &[CalOccurrence],
    today: CalDate,
    now: CalTime,
    default_lead_mins: u32,
) -> Option<UpcomingEvent> {
    let tomorrow = today.add_days(1);
    let now_mins = now.total_minutes();
    let mut best: Option<UpcomingEvent> = None;

    for occ in occs {
        if occ.day != today && occ.day != tomorrow {
            continue;
        }
        let Some(start) = occ.start else { continue };
        let day_offset = occ.day.days_since(today) as i32 * 1440;
        let delta_start = day_offset + start.total_minutes() - now_mins;
        let lead = occ
            .reminder_mins
            .unwrap_or(default_lead_mins)
            .min(MAX_REMINDER_MINS) as i32;
        let duration_mins = match occ.end {
            Some(end) if end > start => (end.total_minutes() - start.total_minutes()).max(15),
            _ => 15,
        };
        if delta_start <= lead && delta_start + duration_mins > 0 {
            let cand = UpcomingEvent {
                summary: occ.summary.clone(),
                start,
                minutes_until: delta_start,
                in_progress: delta_start <= 0,
            };
            if best
                .as_ref()
                .is_none_or(|b| cand.minutes_until < b.minutes_until)
            {
                best = Some(cand);
            }
        }
    }
    best
}

fn rule_starts(first: CalDate, r: &Rule, until: Option<CalDate>, to: CalDate) -> Vec<CalDate> {
    let mut out = Vec::new();
    let interval = i64::from(r.interval.max(1));
    let last = until.map_or(to, |u| u.min(to));
    let mut made = 0u32;
    let full = |made: u32| r.count.is_some_and(|c| made >= c);

    match r.freq {
        Freq::Weekly if !r.by_day.is_empty() => {
            let week0 = first.add_days(-i64::from(first.weekday_mon0()));
            let mut days = r.by_day.clone();
            days.sort_unstable();
            days.dedup();
            for step in 0..MAX_STEPS {
                let week = week0.add_days(i64::from(step) * interval * 7);
                if week > last {
                    break;
                }
                for &d in &days {
                    let day = week.add_days(i64::from(d));
                    if day < first {
                        continue;
                    }
                    if day > last || full(made) {
                        return out;
                    }
                    made += 1;
                    out.push(day);
                }
            }
        }
        _ => {
            for step in 0..MAX_STEPS {
                let n = i64::from(step) * interval;
                let day = match r.freq {
                    Freq::Daily => Some(first.add_days(n)),
                    Freq::Weekly => Some(first.add_days(n * 7)),
                    Freq::Monthly => add_months_exact(first, n),
                    Freq::Yearly => add_months_exact(first, n * 12),
                };
                let Some(day) = day else { continue };
                if day > last || full(made) {
                    break;
                }
                made += 1;
                out.push(day);
            }
        }
    }
    out
}

fn add_months_exact(d: CalDate, n: i64) -> Option<CalDate> {
    let total = i64::from(d.year) * 12 + i64::from(d.month.saturating_sub(1)) + n;
    let year = i32::try_from(total.div_euclid(12)).ok()?;
    let month = total.rem_euclid(12) as u8 + 1;
    CalDate::from_ymd(year, month, d.day)
}

fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        match line.strip_prefix([' ', '\t']) {
            Some(rest) if !out.is_empty() => out.last_mut().unwrap().push_str(rest),
            _ => out.push(line.to_string()),
        }
    }
    out
}

fn split_property(line: &str) -> Option<(String, String, String)> {
    let mut quoted = false;
    let colon = line.char_indices().find(|&(_, c)| {
        if c == '"' {
            quoted = !quoted;
        }
        c == ':' && !quoted
    })?;
    let (head, value) = (&line[..colon.0], &line[colon.0 + 1..]);
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    Some((
        name.trim().to_ascii_uppercase(),
        params.to_string(),
        value.trim().to_string(),
    ))
}

fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn parse_ymd(s: &str) -> Option<CalDate> {
    if s.len() < 8 || !s.is_ascii() {
        return None;
    }
    let y = s[0..4].parse().ok()?;
    let m = s[4..6].parse().ok()?;
    let d = s[6..8].parse().ok()?;
    CalDate::from_ymd(y, m, d)
}

fn parse_when(params: &str, value: &str) -> Option<When> {
    let v = value.trim();
    let up = params.to_ascii_uppercase();
    let date_only = up.contains("VALUE=DATE") && !up.contains("VALUE=DATE-TIME");
    if date_only || v.len() == 8 {
        return parse_ymd(v).map(When::Day);
    }
    let (body, utc) = match v.strip_suffix(['Z', 'z']) {
        Some(b) => (b, true),
        None => (v, false),
    };
    if body.len() < 15 || body.as_bytes()[8] != b'T' || !body.is_ascii() {
        return None;
    }
    let date = parse_ymd(&body[0..8])?;
    let h: u8 = body[9..11].parse().ok()?;
    let min: u8 = body[11..13].parse().ok()?;
    let _sec: u8 = body[13..15].parse().ok()?;
    if h > 23 || min > 59 || _sec > 60 {
        return None;
    }
    let time = CalTime::new(h, min);
    Some(if utc {
        When::Utc(date, time)
    } else {
        When::Local(date, time)
    })
}

/// Parses an ISO 8601 duration like `P3D`, `P1W`, `PT1H30M`, `PT15M`, returning `(whole_days, timed_minutes)`.
fn parse_duration(v: &str) -> Option<(Option<i64>, Option<i64>)> {
    let v = v.trim().trim_start_matches('+');
    let body = v.strip_prefix('P')?;
    let (date_part, time_part) = match body.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (body, None),
    };
    let mut days = 0i64;
    let mut num = String::new();
    for c in date_part.chars() {
        if c.is_ascii_digit() {
            num.push(c);
        } else {
            let val: i64 = num.parse().ok()?;
            num.clear();
            match c {
                'W' => days = days.checked_add(val.checked_mul(7)?)?,
                'D' => days = days.checked_add(val)?,
                _ => return None,
            }
        }
    }
    let mut mins = 0i64;
    let mut has_time = false;
    if let Some(tp) = time_part {
        has_time = true;
        for c in tp.chars() {
            if c.is_ascii_digit() {
                num.push(c);
            } else {
                let val: i64 = num.parse().ok()?;
                num.clear();
                match c {
                    'H' => mins = mins.checked_add(val.checked_mul(60)?)?,
                    'M' => mins = mins.checked_add(val)?,
                    'S' => mins = mins.checked_add(val / 60)?,
                    _ => return None,
                }
            }
        }
    }
    if has_time {
        let total = days.checked_mul(1440)?.checked_add(mins)?;
        Some((None, Some(total)))
    } else {
        Some((Some(days), None))
    }
}

/// Parses a `VALARM` `TRIGGER` value (negative duration before event start, e.g. `-PT15M`, `-PT1H30M`, `-P1D`, `-PT0S`).
pub fn parse_alarm_trigger_mins(v: &str) -> Option<u32> {
    let v = v.trim();
    if v == "-PT0S" || v == "PT0S" || v == "PT0M" || v == "-PT0M" {
        return Some(0);
    }
    let rest = v.strip_prefix('-')?;
    let (days, mins) = parse_duration(rest)?;
    let total = match (days, mins) {
        (_, Some(m)) => m,
        (Some(d), None) => d.checked_mul(1440)?,
        _ => return None,
    };
    Some(total.clamp(0, i64::from(MAX_REMINDER_MINS)) as u32)
}

fn parse_rule(v: &str) -> Option<Rule> {
    let mut freq = None;
    let (mut interval, mut count, mut until, mut by_day) = (1u32, None, None, Vec::new());
    for part in v.split(';') {
        let (k, val) = part.split_once('=')?;
        match k.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = match val.trim().to_ascii_uppercase().as_str() {
                    "DAILY" => Some(Freq::Daily),
                    "WEEKLY" => Some(Freq::Weekly),
                    "MONTHLY" => Some(Freq::Monthly),
                    "YEARLY" => Some(Freq::Yearly),
                    _ => None,
                };
            }
            "INTERVAL" => interval = val.trim().parse().ok().unwrap_or(1).max(1),
            "COUNT" => count = val.trim().parse().ok(),
            "UNTIL" => until = parse_when("", val.trim()),
            "BYDAY" => {
                for item in val.split(',') {
                    let s = item.trim().to_ascii_uppercase();
                    let code = s.get(s.len().saturating_sub(2)..).unwrap_or("");
                    let dow = match code {
                        "MO" => Some(0),
                        "TU" => Some(1),
                        "WE" => Some(2),
                        "TH" => Some(3),
                        "FR" => Some(4),
                        "SA" => Some(5),
                        "SU" => Some(6),
                        _ => None,
                    };
                    if let Some(d) = dow {
                        by_day.push(d);
                    }
                }
            }
            _ => {}
        }
    }
    Some(Rule {
        freq: freq?,
        interval,
        count,
        until,
        by_day,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn month_grid_pads_to_whole_weeks() {
        // December 2026 starts on a Tuesday and has 31 days.
        let d = CalDate { year: 2026, month: 12, day: 21 };
        let monday_first = month_grid(d, 0);
        assert_eq!(monday_first.len(), 5);
        assert_eq!(monday_first[0][0], None);
        assert_eq!(monday_first[0][1], Some(CalDate { year: 2026, month: 12, day: 1 }));
        assert_eq!(monday_first[4][3], Some(CalDate { year: 2026, month: 12, day: 31 }));
        let sunday_first = month_grid(d, 6);
        assert_eq!(sunday_first[0][2], Some(CalDate { year: 2026, month: 12, day: 1 }));
        let n: usize = sunday_first.iter().flatten().flatten().count();
        assert_eq!(n, 31);
    }

    use super::*;

    fn d(y: i32, m: u8, day: u8) -> CalDate {
        CalDate::from_ymd(y, m, day).unwrap()
    }

    #[test]
    fn civil_roundtrip_and_week_strip() {
        for date in [d(2024, 2, 29), d(2026, 12, 20), d(2026, 1, 1)] {
            assert_eq!(civil_from_days(date.to_epoch_days()), date);
        }
        // 2026-12-20 is Sunday (mon0 = 6)
        assert_eq!(d(2026, 12, 20).weekday_mon0(), 6);
        let mon_week = week_strip(d(2026, 12, 20), 0);
        assert_eq!(mon_week[0], d(2026, 12, 14));
        assert_eq!(mon_week[6], d(2026, 12, 20));
        let sun_week = week_strip(d(2026, 12, 20), 6);
        assert_eq!(sun_week[0], d(2026, 12, 20));
        assert_eq!(sun_week[6], d(2026, 12, 26));
    }

    #[test]
    fn parses_rustyfiles_header_folded_lines_and_valarm_without_clobbering_summary() {
        let ics = concat!(
            "X-RUSTYFILES-FEED:0123456789abcdef\r\n",
            "BEGIN:VCALENDAR\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:evt-1\r\n",
            "SUMMARY:Design Re\r\n",
            " view\\, Final\r\n",
            "LOCATION:Room 4\r\n",
            "DTSTART:20261220T140000Z\r\n",
            "DTEND:20261220T150000Z\r\n",
            "BEGIN:VALARM\r\n",
            "ACTION:DISPLAY\r\n",
            "SUMMARY:Reminder\r\n",
            "DESCRIPTION:Alarm text\r\n",
            "TRIGGER:-PT15M\r\n",
            "END:VALARM\r\n",
            "BEGIN:VALARM\r\n",
            "TRIGGER;VALUE=DURATION:-PT1H30M\r\n",
            "END:VALARM\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n",
        );
        let events = parse_ics(ics);
        assert_eq!(events.len(), 1);
        let occs = expand_occurrences(&events, d(2026, 12, 20), d(2026, 12, 21), 60);
        assert_eq!(occs.len(), 1);
        assert_eq!(occs[0].summary, "Design Review, Final");
        assert_eq!(occs[0].location, "Room 4");
        assert_eq!(occs[0].start, Some(CalTime::new(15, 0)));
        assert_eq!(occs[0].end, Some(CalTime::new(16, 0)));
        assert_eq!(
            occs[0].reminder_mins,
            Some(90),
            "keeps earliest VALARM trigger"
        );
    }

    #[test]
    fn rrule_exdate_override_cancel_and_multiday_allday() {
        let ics = "\
BEGIN:VCALENDAR
BEGIN:VEVENT
UID:standup
SUMMARY:Standup
DTSTART:20261214T090000
DURATION:PT30M
RRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4
EXDATE:20261216T090000
END:VEVENT
BEGIN:VEVENT
UID:standup
RECURRENCE-ID:20261221T090000
SUMMARY:Moved Standup
DTSTART:20261221T100000
END:VEVENT
BEGIN:VEVENT
UID:trip
SUMMARY:Holiday
DTSTART;VALUE=DATE:20261220
DTEND;VALUE=DATE:20261222
END:VEVENT
END:VCALENDAR";
        let events = parse_ics(ics);
        let occs = expand_occurrences(&events, d(2026, 12, 14), d(2026, 12, 25), 0);
        let summaries: Vec<(&str, CalDate, Option<CalTime>)> = occs
            .iter()
            .map(|o| (o.summary.as_str(), o.day, o.start))
            .collect();
        assert_eq!(
            summaries,
            vec![
                ("Standup", d(2026, 12, 14), Some(CalTime::new(9, 0))),
                ("Holiday", d(2026, 12, 20), None),
                ("Holiday", d(2026, 12, 21), None),
                ("Moved Standup", d(2026, 12, 21), Some(CalTime::new(10, 0))),
                ("Standup", d(2026, 12, 23), Some(CalTime::new(9, 0))),
            ]
        );
    }

    #[test]
    fn alarm_triggers_and_upcoming_reminder_including_midnight_rollover() {
        assert_eq!(parse_alarm_trigger_mins("-PT15M"), Some(15));
        assert_eq!(parse_alarm_trigger_mins("-PT1H30M"), Some(90));
        assert_eq!(parse_alarm_trigger_mins("-P1D"), Some(1440));
        assert_eq!(parse_alarm_trigger_mins("-PT0S"), Some(0));
        assert_eq!(parse_alarm_trigger_mins("PT15M"), None);

        let occs = vec![
            CalOccurrence {
                day: d(2026, 12, 20),
                start: Some(CalTime::new(14, 0)),
                end: Some(CalTime::new(14, 30)),
                summary: "Call".into(),
                location: "".into(),
                reminder_mins: Some(20),
            },
            CalOccurrence {
                day: d(2026, 12, 21),
                start: Some(CalTime::new(0, 5)),
                end: Some(CalTime::new(0, 35)),
                summary: "Deploy".into(),
                location: "".into(),
                reminder_mins: Some(15),
            },
        ];
        // Too early
        assert_eq!(
            upcoming_reminder(&occs, d(2026, 12, 20), CalTime::new(13, 39), 10),
            None
        );
        // Right at reminder time (20m before)
        let u = upcoming_reminder(&occs, d(2026, 12, 20), CalTime::new(13, 40), 10).unwrap();
        assert_eq!(u.summary, "Call");
        assert_eq!(u.minutes_until, 20);
        assert!(!u.in_progress);
        // During event
        let u2 = upcoming_reminder(&occs, d(2026, 12, 20), CalTime::new(14, 15), 10).unwrap();
        assert!(u2.in_progress);
        assert_eq!(u2.minutes_until, -15);
        // After event ends
        assert_eq!(
            upcoming_reminder(&occs, d(2026, 12, 20), CalTime::new(14, 31), 10),
            None
        );
        // Midnight rollover for 00:05 event at 23:52
        let u3 = upcoming_reminder(&occs, d(2026, 12, 20), CalTime::new(23, 52), 10).unwrap();
        assert_eq!(u3.summary, "Deploy");
        assert_eq!(u3.minutes_until, 13);
    }

    #[test]
    fn merge_feeds_deduplicates_and_keeps_earliest_reminder() {
        let a = vec![CalOccurrence {
            day: d(2026, 12, 20),
            start: Some(CalTime::new(10, 0)),
            end: None,
            summary: "Sync".into(),
            location: "Zoom".into(),
            reminder_mins: Some(10),
        }];
        let b = vec![CalOccurrence {
            day: d(2026, 12, 20),
            start: Some(CalTime::new(10, 0)),
            end: Some(CalTime::new(11, 0)),
            summary: "Sync".into(),
            location: "Zoom".into(),
            reminder_mins: Some(30),
        }];
        let merged = merge_feeds(vec![a, b]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].reminder_mins, Some(30));
        assert_eq!(merged[0].end, Some(CalTime::new(11, 0)));
    }
}
