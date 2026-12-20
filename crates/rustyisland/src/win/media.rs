//! Music: Windows' media sessions (what shows in the volume flyout): what plays, and play/pause, previous, next.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

use std::sync::Arc;

use super::image::{self, Raw};
use super::{Event, Tx};

#[derive(Clone, Debug)]
pub struct Row {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Seconds.
    pub position: f64,
    pub duration: f64,
    /// When it last started playing, seconds on the thread's clock (see `island_core::media::Session::since`).
    pub since: f64,
    /// The cover (full size, at most 256 px) and a tiny copy of it that makes a soft background.
    pub cover: Option<Arc<Raw>>,
    pub blur: Option<Arc<Raw>>,
    /// The player's own icon.
    pub icon: Option<Arc<Raw>>,
}

pub enum Cmd {
    Toggle(String),
    Next(String),
    Previous(String),
    /// Pause these players (another one started and "pause the others" is on).
    Pause(Vec<String>),
    /// Seconds from the start.
    Seek(String, f64),
    /// 0 to 1.
    Volume(f32),
}

/// 100 ns units since 1601-01-01, the scale Windows' media timeline uses.
fn now_ticks() -> i64 {
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() / 100).unwrap_or(0) as i64;
    unix + 116_444_736_000_000_000
}

fn find(mgr: &Manager, app: &str) -> Option<Session> {
    mgr.GetSessions().ok()?.into_iter().find(|s| s.SourceAppUserModelId().map(|a| a.to_string()).as_deref() == Ok(app))
}

type Cover = (Option<Arc<Raw>>, Option<Arc<Raw>>);

/// What the thread remembers between two reads: a cover is decoded once per song, an icon once per player.
#[derive(Default)]
struct Cache {
    seen: HashMap<String, (bool, f64)>,
    covers: HashMap<String, Cover>,
    icons: HashMap<String, Option<Arc<Raw>>>,
}

fn read(mgr: &Manager, clock: &Instant, cache: &mut Cache) -> Vec<Row> {
    let mut rows = Vec::new();
    let Ok(sessions) = mgr.GetSessions() else { return rows };
    for s in sessions {
        let Ok(app) = s.SourceAppUserModelId() else { continue };
        let app = app.to_string();
        let (mut title, mut artist) = (String::new(), String::new());
        let mut props = None;
        if let Ok(op) = s.TryGetMediaPropertiesAsync() {
            if let Ok(p) = op.join() {
                title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                props = Some(p);
            }
        }
        let key = format!("{app}\u{1}{title}\u{1}{artist}");
        if !cache.covers.contains_key(&key) {
            if cache.covers.len() > 8 {
                cache.covers.clear();
            }
            let bytes = props.as_ref().and_then(|p| p.Thumbnail().ok()).and_then(|t| image::read_stream(&t));
            let cover = bytes.as_deref().and_then(|b| image::decode(b, 256));
            let blur = bytes.as_deref().and_then(image::tiny);
            cache.covers.insert(key.clone(), (cover, blur));
        }
        let (cover, blur) = cache.covers.get(&key).cloned().unwrap_or((None, None));
        let icon = cache.icons.entry(app.clone()).or_insert_with(|| super::appicon::for_app(&app)).clone();
        let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|st| st == Status::Playing).unwrap_or(false);
        let (mut position, mut duration) = (0.0, 0.0);
        if let Ok(t) = s.GetTimelineProperties() {
            // TimeSpan is in 100 ns ticks
            let secs = |d: windows::Foundation::TimeSpan| d.Duration as f64 / 10_000_000.0;
            let start = t.StartTime().map(secs).unwrap_or(0.0);
            position = t.Position().map(secs).unwrap_or(0.0) - start;
            duration = t.EndTime().map(secs).unwrap_or(0.0) - start;
            // the position is as old as the player's last report: bring it up to now while it plays
            if playing {
                let updated = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
                if updated > 0 {
                    position += ((now_ticks() - updated).max(0) as f64 / 10_000_000.0).min(600.0);
                }
            }
            if duration > 0.0 {
                position = position.min(duration);
            }
            position = position.max(0.0);
        }
        let now = clock.elapsed().as_secs_f64();
        let entry = cache.seen.entry(app.clone()).or_insert((playing, now));
        if entry.0 != playing {
            *entry = (playing, now);
        }
        rows.push(Row { app, title, artist, playing, position, duration, since: entry.1, cover, blur, icon });
    }
    rows
}

pub fn spawn(tx: Tx) -> mpsc::Sender<Cmd> {
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    std::thread::spawn(move || {
        super::init_com();
        let Some(mgr) = Manager::RequestAsync().ok().and_then(|op| op.join().ok()) else { return };
        let clock = Instant::now();
        let mut cache = Cache::default();
        loop {
            // a command is carried out at once; with none, the sessions are read once a second
            let cmd = cmd_rx.recv_timeout(Duration::from_millis(1000));
            match cmd {
                Ok(Cmd::Toggle(app)) => {
                    if let Some(s) = find(&mgr, &app) {
                        let _ = s.TryTogglePlayPauseAsync().and_then(|o| o.join());
                    }
                }
                Ok(Cmd::Next(app)) => {
                    if let Some(s) = find(&mgr, &app) {
                        let _ = s.TrySkipNextAsync().and_then(|o| o.join());
                    }
                }
                Ok(Cmd::Previous(app)) => {
                    if let Some(s) = find(&mgr, &app) {
                        let _ = s.TrySkipPreviousAsync().and_then(|o| o.join());
                    }
                }
                Ok(Cmd::Seek(app, secs)) => {
                    if let Some(s) = find(&mgr, &app) {
                        let _ = s.TryChangePlaybackPositionAsync((secs * 10_000_000.0) as i64).and_then(|o| o.join());
                    }
                }
                Ok(Cmd::Volume(v)) => super::volume::set(v),
                Ok(Cmd::Pause(apps)) => {
                    for app in apps {
                        if let Some(s) = find(&mgr, &app) {
                            let _ = s.TryPauseAsync().and_then(|o| o.join());
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            if super::MUSIC_ON.load(std::sync::atomic::Ordering::Relaxed) {
                if tx.send(Event::Media(read(&mgr, &clock, &mut cache))).is_err() {
                    return;
                }
            } else if tx.send(Event::Media(Vec::new())).is_err() {
                return;
            }
            if let Some(v) = super::volume::get() {
                let _ = tx.send(Event::Volume(v));
            }
        }
    });
    cmd_tx
}
