//! Music: Windows' media sessions (what shows in the volume flyout): what plays, and play/pause, previous, next.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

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
}

pub enum Cmd {
    Toggle(String),
    Next(String),
    Previous(String),
    /// Pause these players (another one started and "pause the others" is on).
    Pause(Vec<String>),
}

fn find(mgr: &Manager, app: &str) -> Option<Session> {
    mgr.GetSessions().ok()?.into_iter().find(|s| s.SourceAppUserModelId().map(|a| a.to_string()).as_deref() == Ok(app))
}

fn read(mgr: &Manager, clock: &Instant, seen: &mut HashMap<String, (bool, f64)>) -> Vec<Row> {
    let mut rows = Vec::new();
    let Ok(sessions) = mgr.GetSessions() else { return rows };
    for s in sessions {
        let Ok(app) = s.SourceAppUserModelId() else { continue };
        let app = app.to_string();
        let (mut title, mut artist) = (String::new(), String::new());
        if let Ok(op) = s.TryGetMediaPropertiesAsync() {
            if let Ok(p) = op.join() {
                title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
            }
        }
        let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|st| st == Status::Playing).unwrap_or(false);
        let (mut position, mut duration) = (0.0, 0.0);
        if let Ok(t) = s.GetTimelineProperties() {
            // TimeSpan is in 100 ns ticks
            let secs = |d: windows::Foundation::TimeSpan| d.Duration as f64 / 10_000_000.0;
            position = t.Position().map(secs).unwrap_or(0.0);
            duration = t.EndTime().map(secs).unwrap_or(0.0) - t.StartTime().map(secs).unwrap_or(0.0);
        }
        let now = clock.elapsed().as_secs_f64();
        let entry = seen.entry(app.clone()).or_insert((playing, now));
        if entry.0 != playing {
            *entry = (playing, now);
        }
        rows.push(Row { app, title, artist, playing, position, duration, since: entry.1 });
    }
    rows
}

pub fn spawn(tx: Tx) -> mpsc::Sender<Cmd> {
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    std::thread::spawn(move || {
        super::init_com();
        let Some(mgr) = Manager::RequestAsync().ok().and_then(|op| op.join().ok()) else { return };
        let clock = Instant::now();
        let mut seen = HashMap::new();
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
            if tx.send(Event::Media(read(&mgr, &clock, &mut seen))).is_err() {
                return;
            }
        }
    });
    cmd_tx
}
