//! The island's window and view: turns `island-core`'s decisions into pixels.

use std::time::{Duration, Instant};

use gpui_kit::*;
use island_core::clipboard::{History, preview};
use island_core::media::{self, AppFilter, AutoPause};
use std::sync::mpsc::{Receiver, Sender, channel};
use island_core::cover::{Cover, Rect};
use island_core::geometry::{self, Layout, RectF};
use island_core::motion::{Anim, Spring};
use island_core::notifications::{Feed, ago};
use island_core::settings::Settings;
use island_core::state::{Island, Mode, Tab, Timing};
use windows::Win32::Foundation::HWND;

use crate::win::{self, Event, media::{Cmd, Row}, unix_now};

const BG: u32 = 0x0c0c10;
const TEXT: u32 = 0xf2f2f5;
const DIM: u32 = 0x9a9aa6;
const CHIP: u32 = 0x1f1f27;
const ACCENT: u32 = 0x7aa2ff;

pub fn settings_path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("rustyisland").join("settings.toml"))
}

fn load_settings() -> Settings {
    let Some(path) = settings_path() else { return Settings::default() };
    match std::fs::read_to_string(&path) {
        Ok(text) => Settings::parse(&text).unwrap_or_default().sanitized(),
        Err(_) => {
            // first run: write the defaults so there is a file to edit
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let s = Settings::default();
            let _ = std::fs::write(&path, s.to_toml());
            s
        }
    }
}

fn timing(s: &Settings) -> Timing {
    Timing {
        open_on_hover: s.open_on_hover,
        hover_delay: s.hover_delay_ms as f64 / 1000.0,
        close_delay: s.close_delay_ms as f64 / 1000.0,
        peek_secs: s.notification_seconds as f64,
        hide_on_fullscreen: s.hide_on_fullscreen,
        hide_on_maximized: s.hide_on_maximized,
    }
}

pub fn run() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        let settings = load_settings();
        let Some(display) = cx.primary_display() else { return };
        let monitor = display.bounds();
        let m = RectF::new(f32::from(monitor.origin.x), f32::from(monitor.origin.y), f32::from(monitor.size.width), f32::from(monitor.size.height));
        let layout = geometry::layout(settings.style, settings.size_percent, settings.pill_gap, m);
        let w = layout.window;
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(px(w.x), px(w.y)), size: size(px(w.w), px(w.h)) })),
            titlebar: None,
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| IslandView::new(settings, layout, m, window, cx)))
            .expect("the island's window could not be opened");
    });
}

struct IslandView {
    settings: Settings,
    island: Island,
    layout: Layout,
    monitor: RectF,
    hwnd: Option<HWND>,
    start: Instant,
    open: Anim,
    peek: Anim,
    last_cover_check: f64,
    click_through: bool,
    feed: Feed,
    history: History,
    rx: Receiver<Event>,
    media_cmd: Option<Sender<Cmd>>,
    rows: Vec<Row>,
    autopause: AutoPause,
    filter: AppFilter,
    toast_access: Option<bool>,
}

fn history_path() -> Option<std::path::PathBuf> {
    Some(settings_path()?.with_file_name("clipboard.json"))
}

impl IslandView {
    fn new(settings: Settings, layout: Layout, monitor: RectF, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hwnd = win::window::hwnd(window);
        if let Some(h) = hwnd {
            win::window::make_overlay(h);
            win::window::set_click_through(h, true);
        }
        let mut island = Island::new(timing(&settings));
        island.set_available(&settings.tabs());
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                if this.update_in(cx, |this, window, cx| this.tick(window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let (tx, rx) = channel();
        if settings.clipboard {
            win::clipboard::spawn(tx.clone());
        }
        if settings.notifications {
            win::toasts::spawn(tx.clone());
        }
        let media_cmd = settings.music.then(|| win::media::spawn(tx.clone()));
        // kept on disk only when the user turned that on: copied text can be a password
        let history = if settings.clipboard_persist {
            history_path()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|t| History::from_json(&t, settings.clipboard_max as usize))
                .unwrap_or_default()
        } else {
            History::new()
        };
        IslandView {
            rx,
            media_cmd,
            rows: Vec::new(),
            autopause: AutoPause::new(),
            filter: settings.music_app_filter(),
            toast_access: None,
            island,
            layout,
            monitor,
            hwnd,
            start: Instant::now(),
            open: Anim::new(0.0, Spring::CLOSE),
            peek: Anim::new(0.0, Spring::SNAP),
            last_cover_check: -1.0,
            click_through: true,
            feed: Feed::new(50),
            history,
            settings,
        }
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now();
        let scale = window.scale_factor();

        self.drain(now);

        // full screen / maximized: asked a few times a second, not every frame
        if now - self.last_cover_check > 0.4 {
            self.last_cover_check = now;
            let mon = Rect::new(
                (self.monitor.x * scale) as i32,
                (self.monitor.y * scale) as i32,
                (self.monitor.right() * scale) as i32,
                (self.monitor.bottom() * scale) as i32,
            );
            let cover = win::cover::current(Some(mon));
            self.island.fullscreen(cover == Cover::FullScreen);
            self.island.maximized(cover == Cover::Maximized);
        }

        // where the pointer is, in logical screen px
        let (px_, py_) = win::window::cursor().map(|(x, y)| (x as f32 / scale, y as f32 / scale)).unwrap_or((-1.0, -1.0));
        let shape = self.shape_on_screen(now);
        let inside = match self.island.mode() {
            Mode::Open => shape.contains(px_, py_),
            _ => geometry::wake_zone(&self.layout).contains(px_, py_) || shape.contains(px_, py_),
        };
        self.island.pointer(now, inside);
        self.island.tick(now);

        let t = self.island.target();
        let (open_to, peek_to) = (if t.open { 1.0 } else { 0.0 }, if t.peek { 1.0 } else { 0.0 });
        if self.open.target() != open_to {
            self.open.retarget(now, open_to, if t.open { Spring::OPEN } else { Spring::CLOSE });
        }
        if self.peek.target() != peek_to {
            self.peek.retarget(now, peek_to, Spring::SNAP);
        }

        // clicks reach the island only while the pointer is on its shape
        let want_through = !t.visible || !shape.contains(px_, py_);
        if want_through != self.click_through {
            self.click_through = want_through;
            if let Some(h) = self.hwnd {
                win::window::set_click_through(h, want_through);
            }
        }
        cx.notify();
    }

    fn drain(&mut self, now: f64) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Event::Clip(text) => {
                    if self.history.push(&text, unix_now(), self.settings.clipboard_max as usize) {
                        self.save_history();
                    }
                }
                Event::Toast(n) => {
                    if self.feed.push(n) {
                        self.island.notification(now);
                    }
                }
                Event::ToastAccess(ok) => self.toast_access = Some(ok),
                Event::Media(rows) => {
                    self.rows = rows;
                    let sessions = self.sessions();
                    let stop = self.autopause.update(&sessions, self.settings.music_pause_others);
                    if !stop.is_empty() {
                        self.send(Cmd::Pause(stop));
                    }
                }
            }
        }
    }

    fn sessions(&self) -> Vec<media::Session> {
        self.rows
            .iter()
            .map(|r| media::Session { app: r.app.clone(), title: r.title.clone(), artist: r.artist.clone(), playing: r.playing, since: r.since })
            .collect()
    }

    fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.media_cmd {
            let _ = tx.send(cmd);
        }
    }

    fn save_history(&self) {
        if self.settings.clipboard_persist {
            if let Some(p) = history_path() {
                let _ = std::fs::write(p, self.history.to_json());
            }
        }
    }

    /// The island's shape in screen coordinates (logical px).
    fn shape_on_screen(&self, now: f64) -> RectF {
        let r = self.shape_in_window(now);
        RectF::new(self.layout.window.x + r.x, self.layout.window.y + r.y, r.w, r.h)
    }

    fn shape_in_window(&self, now: f64) -> RectF {
        geometry::shape(&self.layout, self.open.value(now) as f32, self.peek.value(now) as f32)
    }

    fn tab_button(&self, tab: Tab, label: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.island.tab() == tab;
        div()
            .id(label)
            .px(px(12.0 * self.layout.scale))
            .py(px(4.0 * self.layout.scale))
            .rounded_full()
            .bg(rgb(if on { CHIP } else { BG }))
            .text_color(rgb(if on { TEXT } else { DIM }))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.island.select_tab(tab);
                cx.notify();
            }))
    }

    fn music_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let k = self.layout.scale;
        let sessions = self.sessions();
        let Some(pick) = media::pick(&sessions, &self.filter) else {
            return div().text_color(rgb(DIM)).child("Nothing is playing");
        };
        let row = self.rows.iter().find(|r| r.app == pick.app).cloned();
        let Some(row) = row else { return div().text_color(rgb(DIM)).child("Nothing is playing") };
        let frac = media::progress(row.position, row.duration);
        let button = |label: &'static str, cmd: fn(String) -> Cmd, app: String, cx: &mut Context<Self>| {
            div().id(label).px(px(10.0 * k)).py(px(3.0 * k)).rounded_full().bg(rgb(CHIP)).text_color(rgb(TEXT)).child(label).on_click(
                cx.listener(move |this, _, _, _| {
                    this.send(cmd(app.clone()));
                }),
            )
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.0 * k))
            .child(div().text_color(rgb(TEXT)).text_size(px(16.0 * k)).child(if row.title.is_empty() { row.app.clone() } else { row.title.clone() }))
            .child(div().text_color(rgb(DIM)).child(row.artist.clone()))
            .child(
                div()
                    .h(px(4.0 * k))
                    .w_full()
                    .rounded_full()
                    .bg(rgb(CHIP))
                    .child(div().h_full().w(relative(frac)).rounded_full().bg(rgb(ACCENT))),
            )
            .child(div().text_color(rgb(DIM)).child(format!("{} / {}", media::clock(row.position), media::clock(row.duration))))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0 * k))
                    .child(button("Prev", Cmd::Previous, row.app.clone(), cx))
                    .child(button(if row.playing { "Pause" } else { "Play" }, Cmd::Toggle, row.app.clone(), cx))
                    .child(button("Next", Cmd::Next, row.app.clone(), cx)),
            )
    }

    fn open_content(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let k = self.layout.scale;
        let tabs = self.settings.tabs();
        let mut bar = div().flex().flex_row().gap(px(6.0 * k));
        for tab in &tabs {
            let label = match tab {
                Tab::Music => "Music",
                Tab::Notifications => "Notifications",
                Tab::Clipboard => "Clipboard",
            };
            bar = bar.child(self.tab_button(*tab, label, cx));
        }
        let body = match self.island.tab() {
            Tab::Music => self.music_body(cx).into_any_element(),
            Tab::Notifications => {
                let now = unix_now();
                let mut col = div().flex().flex_col().gap(px(6.0 * k));
                for n in self.feed.items().take(4) {
                    let id = n.id;
                    col = col.child(
                        div()
                            .id(("notif", id as usize))
                            .flex()
                            .flex_col()
                            .child(div().text_color(rgb(TEXT)).child(format!("{}  ·  {}", n.title, n.app)))
                            .child(div().text_color(rgb(DIM)).child(format!("{}  ·  {}", preview(&n.body, 60), ago(now, n.at))))
                            // a click dismisses it from the island (not from Windows)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.feed.remove(id);
                                cx.notify();
                            })),
                    );
                }
                if self.feed.is_empty() {
                    let msg = if self.toast_access == Some(false) {
                        "Windows has not allowed notification access: Settings > Privacy & security > Notifications"
                    } else {
                        "No notifications"
                    };
                    col = col.child(div().text_color(rgb(DIM)).child(msg));
                }
                col.into_any_element()
            }
            Tab::Clipboard => {
                let mut col = div().flex().flex_col().gap(px(3.0 * k));
                for e in self.history.view("").into_iter().take(5) {
                    let (id, text, pinned) = (e.id, e.text.clone(), e.pinned);
                    col = col.child(
                        div()
                            .id(("clip", id as usize))
                            .flex()
                            .flex_row()
                            .justify_between()
                            .text_color(rgb(TEXT))
                            .child(preview(&e.text, 62))
                            .child(
                                div()
                                    .id(("pin", id as usize))
                                    .text_color(rgb(if pinned { ACCENT } else { DIM }))
                                    .child(if pinned { "pinned" } else { "pin" })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.history.toggle_pin(id);
                                        this.save_history();
                                        cx.stop_propagation();
                                        cx.notify();
                                    })),
                            )
                            .on_click(cx.listener(move |_, _, _, _| {
                                win::clipboard::set_text(&text);
                            })),
                    );
                }
                if self.history.is_empty() {
                    col = col.child(div().text_color(rgb(DIM)).child("Nothing copied yet"));
                }
                col.into_any_element()
            }
        };
        div().size_full().p(px(18.0 * k)).flex().flex_col().gap(px(12.0 * k)).child(bar).child(body)
    }
}

impl Render for IslandView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().size_full().relative();
        if !self.island.visible() {
            return root;
        }
        let now = self.now();
        let k = self.layout.scale;
        let p = self.open.value(now) as f32;
        let r = self.shape_in_window(now);
        let (top, bottom) = geometry::radii(&self.layout, p, r);
        let mut shape = div()
            .id("island")
            .absolute()
            .left(px(r.x))
            .top(px(r.y))
            .w(px(r.w))
            .h(px(r.h))
            .bg(rgb(BG))
            .rounded_tl(px(top))
            .rounded_tr(px(top))
            .rounded_bl(px(bottom))
            .rounded_br(px(bottom))
            .overflow_hidden()
            .text_size(px(13.0 * k))
            .on_click(cx.listener(|this, _, _, cx| {
                let now = this.now();
                this.island.click(now);
                cx.notify();
            }));
        if p > 0.55 {
            shape = shape.child(self.open_content(cx));
        } else if self.island.mode() == Mode::Peek {
            if let Some(n) = self.feed.latest() {
                shape = shape.child(div().size_full().px(px(14.0 * k)).flex().items_center().text_color(rgb(TEXT)).child(n.title.clone()));
            }
        } else {
            shape = shape.child(div().size_full().flex().items_center().justify_center().text_color(rgb(ACCENT)).child("●"));
        }
        root.child(shape)
    }
}
