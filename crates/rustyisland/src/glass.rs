//! HyperGlass behind the island's SHAPE (not the whole window): rustyfiles' engine takes a rectangle inside the window and draws
//! its glass only there, with a soft shadow around it, and changing that rectangle for every frame of an animation is the cheap path
//! (`rf_glass::GlassOptions::shape`, one constant and one draw, no new picture of the screen behind).
//!
//! The engine reports from its own thread. The caller looks at [`ShapeGlass::poll`] every 50 ms while it starts and every 500 ms
//! after, so a glass lost later (a removed graphics device) is noticed.

use rf_glass::{GlassOptions, GlassState, Shadow};

#[derive(Debug, PartialEq, Eq)]
pub enum Poll {
    Stop,
    Starting,
    Running,
    Failed,
}

#[derive(Default)]
pub struct ShapeGlass {
    hwnd: isize,
    running: bool,
    failure: Option<String>,
    last: Option<GlassOptions>,
}

/// The options for a shape: `rect` is x, y, w, h in DEVICE px from the client area's corner, `radius` in device px.
pub fn options(dark: bool, rect: [f32; 4], radius: f32, shadow: bool, scale: f32) -> GlassOptions {
    GlassOptions {
        dark,
        radius_px: Some(radius),
        cut_corners: true,
        shape: Some(rect),
        // CSS px, so it follows the monitor's scale like everything else the engine draws
        shadow: shadow.then(|| Shadow { opacity: 0.30, dy: 4.0, blur: 22.0 }).filter(|_| scale > 0.0),
    }
}

impl ShapeGlass {
    pub fn is_on(&self) -> bool {
        self.hwnd != 0
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    pub fn clear_failure(&mut self) {
        self.failure = None;
    }

    /// Attaches the glass. False when it cannot even start (the reason is in `failure()`); the island then draws itself solid.
    pub fn start(&mut self, hwnd: isize, opts: GlassOptions) -> bool {
        self.stop();
        if hwnd == 0 {
            self.failure = Some("the window has no handle".into());
            return false;
        }
        if !rf_glass::attach_with(hwnd, opts) {
            self.failure = Some(match rf_glass::state(hwnd) {
                GlassState::Failed(why) => why,
                _ => "the glass engine did not start".into(),
            });
            rf_glass::detach(hwnd);
            return false;
        }
        self.hwnd = hwnd;
        self.last = Some(opts);
        true
    }

    /// The shape moved (or the tint changed). Calling it with what is set already costs nothing.
    pub fn update(&mut self, opts: GlassOptions) {
        if self.hwnd == 0 || self.last == Some(opts) {
            return;
        }
        self.last = Some(opts);
        rf_glass::set_options(self.hwnd, opts);
    }

    pub fn poll(&mut self) -> Poll {
        if self.hwnd == 0 {
            return Poll::Stop;
        }
        match rf_glass::state(self.hwnd) {
            GlassState::Failed(why) => {
                crate::win::log::log(&format!("HyperGlass gave up on the island, it is drawn solid: {why}"));
                self.stop();
                self.failure = Some(why);
                Poll::Failed
            }
            GlassState::Off => Poll::Stop,
            GlassState::Starting => Poll::Starting,
            GlassState::Running => {
                self.running = true;
                Poll::Running
            }
        }
    }

    pub fn stop(&mut self) {
        if self.hwnd != 0 {
            rf_glass::detach(self.hwnd);
        }
        self.hwnd = 0;
        self.running = false;
        self.last = None;
    }
}

impl Drop for ShapeGlass {
    fn drop(&mut self) {
        self.stop();
    }
}
