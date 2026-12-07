//! The FLYBY engine: the ported simulation ([`FlyBy`]) wrapped in a game
//! shell — console variables and commands, key bindings, a simulation
//! clock with pause and time scale, render-resolution scaling and
//! post-processing, a VGUI-style main menu / options dialog / developer
//! console, and FPS / performance / telemetry overlays.
//!
//! Hosts (the browser page and the native window) feed [`Input`] and call
//! [`Engine::frame`]; everything else is shared.  The 3D frame itself is
//! still exactly the original renderer's: the overlays are drawn onto the
//! presented copy, and with default settings the presented copy is the
//! original framebuffer.

pub mod cvar;
pub mod metrics;
pub mod post;
mod shell;

use crate::aurora::smoke::{ARS_RIBBONSMOKE, ARS_SOLIDSMOKE, ARS_TRAILSMOKE, ARS_WIRESMOKE};
use crate::flyby::{window_size_for_screen, Clock, DrawFlags, FlyBy};
use crate::impulse::raster::Backend;
use crate::ui::{Canvas, Fonts, Pointer, Rgba, Ui, UiState};
use cvar::{Binds, Cvar, Kind};
use metrics::{Metrics, Sample};
use post::{Post, PostParams};
use shell::Shell;

/// One frame of host input.  Positions are in device pixels of the frame.
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub pointer: (f32, f32),
    pub down: bool,
    /// The button went down / up since the previous frame.
    pub pressed: bool,
    pub released: bool,
    pub wheel: f32,
    /// Key presses (Windows virtual-key codes), including auto-repeat.
    pub keys: Vec<u32>,
    /// Typed characters.
    pub text: String,
}

/// The simulation's `clock()`: host wall time scaled by `host_timescale`
/// and frozen while paused.  At scale 1 and never paused it is the wall
/// clock exactly.
#[derive(Clone, Copy, Debug, Default)]
struct SimClock {
    base_wall: f64,
    base_sim: f64,
    speed: f64,
    paused: bool,
}

impl SimClock {
    fn at(&self, wall: f64) -> f64 {
        if self.paused {
            self.base_sim
        } else {
            self.base_sim + (wall - self.base_wall) * self.speed
        }
    }

    fn rebase(&mut self, wall: f64) {
        self.base_sim = self.at(wall);
        self.base_wall = wall;
    }
}

struct ClockAdapter<'a> {
    sim: &'a SimClock,
    now: &'a mut dyn FnMut() -> f64,
}

impl Clock for ClockAdapter<'_> {
    fn clock_ms(&mut self) -> i64 {
        self.sim.at((self.now)()).floor() as i64
    }
}

/// Console line colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Echo,
    Warn,
    Dim,
    Value,
}

pub struct Engine {
    pub fb: FlyBy,
    pub seed: u32,
    pub cvars: Vec<Cvar>,
    pub binds: Binds,
    sim: SimClock,
    now: Box<dyn FnMut() -> f64>,
    screen: (usize, usize),
    out: Vec<u32>,
    post: Post,
    pub metrics: Metrics,
    fonts: Fonts,
    ui: UiState,
    shell: Shell,
    quit: bool,
    config_dirty: bool,
    /// Whether the host can quit (native) — hides "Quit" on the web.
    pub can_quit: bool,
    ui_ms: f32,
    last_ui_frame: f64,
    log: Vec<(String, Tone)>,
    /// A notification from a key binding: (text, wall time shown).
    toast: Option<(String, f64)>,
    in_bind: bool,
    tiff_requests: u32,
}

impl Engine {
    /// A new engine for a `width`x`height` screen.  `now` returns wall time
    /// in milliseconds (the host's `clock()`), starting near 0.
    pub fn new(width: usize, height: usize, seed: u32, now: Box<dyn FnMut() -> f64>) -> Self {
        let (wx, wy) = window_size_for_screen(width.max(1) as i32, height.max(1) as i32);
        let fb = FlyBy::new(wx, wy, seed);
        let mut e = Engine {
            fb,
            seed,
            cvars: cvar::registry(),
            binds: Binds::defaults(),
            sim: SimClock {
                speed: 1.0,
                ..SimClock::default()
            },
            now,
            screen: (width.max(1), height.max(1)),
            out: Vec::new(),
            post: Post::default(),
            metrics: Metrics::default(),
            fonts: Fonts::new(),
            ui: UiState::default(),
            shell: Shell::new(),
            quit: false,
            config_dirty: false,
            can_quit: true,
            ui_ms: 0.0,
            last_ui_frame: 0.0,
            log: Vec::new(),
            toast: None,
            in_bind: false,
            tiff_requests: 0,
        };
        e.print("FLYBY2 engine — Blue Impulse renderer, Rust port", Tone::Value);
        e.print("Type 'help' for commands, 'cvarlist' for settings.", Tone::Dim);
        e
    }

    /* ---------- host API ---------- */

    pub fn resize(&mut self, width: usize, height: usize) {
        self.screen = (width.max(1), height.max(1));
    }

    pub fn size(&self) -> (usize, usize) {
        self.screen
    }

    pub fn quit_requested(&self) -> bool {
        self.quit || self.fb.exited()
    }

    /// Show or hide the main menu (hosts may start without it).
    pub fn set_menu(&mut self, open: bool) {
        self.shell.menu_open = open;
    }

    /// True while a menu or console wants the mouse cursor visible.
    pub fn wants_cursor(&self) -> bool {
        self.shell.menu_open || self.shell.options.is_some() || self.shell.console_open
    }

    /// `fps_max` (0 = unlimited / display rate).
    pub fn fps_max(&self) -> u32 {
        self.get("fps_max") as u32
    }

    /// The config file contents if settings changed since the last call.
    pub fn take_config(&mut self) -> Option<String> {
        if !self.config_dirty {
            return None;
        }
        self.config_dirty = false;
        Some(self.config_text())
    }

    /// TIFF renders produced by `render_tiff` / the T key.
    pub fn take_rendered(&mut self) -> Vec<(String, Vec<u8>)> {
        let r = self.fb.take_rendered();
        for (name, data) in &r {
            let msg = format!("Rendered {name} ({} KB)", data.len() / 1024);
            self.print(&msg, Tone::Value);
            self.toast = Some((msg, (self.now)()));
        }
        r
    }

    /// Legacy `--timescale`/`?timescale` (the standalone app's argument).
    pub fn set_legacy_timescale(&mut self, x: f64) {
        self.fb.set_time_scale(x);
    }

    /* ---------- cvars ---------- */

    fn cvar_index(&self, name: &str) -> Option<usize> {
        self.cvars.iter().position(|c| c.name.eq_ignore_ascii_case(name))
    }

    pub fn get(&self, name: &str) -> f64 {
        self.cvar_index(name).map(|i| self.cvars[i].value).unwrap_or(0.0)
    }

    fn on(&self, name: &str) -> bool {
        self.get(name) != 0.0
    }

    /// Set a cvar from text; returns false if the name or value is invalid.
    pub fn set(&mut self, name: &str, value: &str) -> bool {
        let Some(i) = self.cvar_index(name) else { return false };
        let Some(v) = self.cvars[i].parse(value) else {
            return false;
        };
        self.set_index(i, v);
        true
    }

    fn set_index(&mut self, i: usize, v: f64) {
        if self.cvars[i].value != v {
            self.cvars[i].value = v;
            self.config_dirty = true;
            if self.in_bind {
                let c = &self.cvars[i];
                let label = shell::cvar_label(c.name);
                let msg = format!("{label}: {}", shell::cvar_pretty(c));
                self.toast = Some((msg, (self.now)()));
            }
        }
    }

    pub fn config_text(&self) -> String {
        let mut s = String::from("// FLYBY2 engine configuration (console commands)\n");
        for c in &self.cvars {
            s.push_str(&format!("{} \"{}\"\n", c.name, c.display()));
        }
        s.push_str("unbindall\n");
        let mut binds = self.binds.map.clone();
        binds.sort_by_key(|(k, _)| *k);
        for (k, cmd) in binds {
            s.push_str(&format!("bind \"{}\" \"{}\"\n", cvar::key_name(k), cmd));
        }
        s
    }

    /* ---------- console ---------- */

    pub fn print(&mut self, s: &str, tone: Tone) {
        for line in s.split('\n') {
            self.log.push((line.to_string(), tone));
        }
        if self.log.len() > 2000 {
            let n = self.log.len() - 2000;
            self.log.drain(..n);
        }
    }

    /// Run console commands (`;`/newline separated).
    pub fn exec(&mut self, text: &str) {
        for cmd in cvar::split_commands(text) {
            let args = cvar::tokenize(&cmd);
            if !args.is_empty() {
                self.run(&args);
            }
        }
    }

    fn run(&mut self, a: &[String]) {
        let arg = |i: usize| a.get(i).map(|s| s.as_str()).unwrap_or("");
        let cmd = a[0].to_ascii_lowercase();
        match cmd.as_str() {
            "help" => {
                self.print("Commands:", Tone::Value);
                for (name, help) in shell::COMMANDS {
                    self.print(&format!("  {name}\t{help}"), Tone::Normal);
                }
                self.print(
                    "Settings: type 'cvarlist'; a cvar name alone shows its value.",
                    Tone::Dim,
                );
            }
            "cvarlist" => {
                let lines: Vec<String> = self
                    .cvars
                    .iter()
                    .filter(|c| a.len() < 2 || c.name.contains(arg(1)))
                    .map(|c| format!("  {}\t{}\t{}", c.name, c.display(), c.help))
                    .collect();
                for l in lines {
                    self.print(&l, Tone::Normal);
                }
            }
            "echo" => {
                let s = a[1..].join(" ");
                self.print(&s, Tone::Normal);
            }
            "clear" => self.log.clear(),
            "toggle" => {
                let Some(i) = self.cvar_index(arg(1)) else {
                    self.print(&format!("toggle: unknown cvar '{}'", arg(1)), Tone::Warn);
                    return;
                };
                if a.len() >= 4 {
                    // toggle name a b: cycle between the given values
                    let c = &self.cvars[i];
                    let (va, vb) = (c.parse(arg(2)), c.parse(arg(3)));
                    if let (Some(va), Some(vb)) = (va, vb) {
                        let v = if c.value == va { vb } else { va };
                        self.set_index(i, v);
                    }
                } else {
                    let v = if self.cvars[i].value != 0.0 { 0.0 } else { 1.0 };
                    let v = self.cvars[i].parse(&v.to_string()).unwrap_or(v);
                    self.set_index(i, v);
                }
            }
            "incrementvar" => {
                let Some(i) = self.cvar_index(arg(1)) else {
                    self.print(&format!("incrementvar: unknown cvar '{}'", arg(1)), Tone::Warn);
                    return;
                };
                let (lo, hi, step) = (
                    arg(2).parse::<f64>().unwrap_or(0.0),
                    arg(3).parse::<f64>().unwrap_or(1.0),
                    arg(4).parse::<f64>().unwrap_or(1.0),
                );
                let mut v = self.cvars[i].value + step;
                // Source wraps around at the ends.
                if v > hi + 1e-9 {
                    v = lo;
                } else if v < lo - 1e-9 {
                    v = hi;
                }
                let v = self.cvars[i].parse(&v.to_string()).unwrap_or(self.cvars[i].value);
                self.set_index(i, v);
            }
            "stepvar" => {
                let Some(i) = self.cvar_index(arg(1)) else {
                    self.print(&format!("stepvar: unknown cvar '{}'", arg(1)), Tone::Warn);
                    return;
                };
                let d = arg(2).parse::<f64>().unwrap_or(0.0);
                let v = self.cvars[i].value + d;
                let v = self.cvars[i].parse(&v.to_string()).unwrap_or(self.cvars[i].value);
                self.set_index(i, v);
            }
            "reset" | "cvar_reset" => {
                if let Some(i) = self.cvar_index(arg(1)) {
                    let d = self.cvars[i].default;
                    self.set_index(i, d);
                }
            }
            "resetall" => {
                for i in 0..self.cvars.len() {
                    let d = self.cvars[i].default;
                    self.set_index(i, d);
                }
            }
            "bind" => {
                let Some(vk) = cvar::key_from_name(arg(1)) else {
                    self.print(&format!("bind: unknown key '{}'", arg(1)), Tone::Warn);
                    return;
                };
                if a.len() < 3 {
                    let msg = match self.binds.get(vk) {
                        Some(c) => format!("\"{}\" = \"{}\"", cvar::key_name(vk), c),
                        None => format!("\"{}\" is not bound", cvar::key_name(vk)),
                    };
                    self.print(&msg, Tone::Value);
                } else {
                    let c = a[2..].join(" ");
                    self.binds.set(vk, &c);
                    self.config_dirty = true;
                }
            }
            "unbind" => {
                if let Some(vk) = cvar::key_from_name(arg(1)) {
                    self.binds.unbind(vk);
                    self.config_dirty = true;
                }
            }
            "unbindall" => {
                self.binds.map.clear();
                self.config_dirty = true;
            }
            "binddefaults" => {
                self.binds = Binds::defaults();
                self.config_dirty = true;
            }
            "key_listboundkeys" => {
                let mut v = self.binds.map.clone();
                v.sort_by_key(|(k, _)| *k);
                for (k, c) in v {
                    self.print(&format!("  {}\t\"{}\"", cvar::key_name(k), c), Tone::Normal);
                }
            }
            "toggleconsole" => {
                if self.on("con_enable") {
                    self.shell.console_open = !self.shell.console_open;
                }
            }
            "gamemenu" => self.shell.menu_open = !self.shell.menu_open,
            "resume" => {
                self.shell.menu_open = false;
                self.shell.options = None;
            }
            "options" => {
                self.shell.menu_open = true;
                let mut dialog = shell::OptionsDialog::new(self);
                if let Ok(t) = arg(1).parse::<usize>() {
                    dialog.tab = t.min(4);
                }
                self.shell.options = Some(dialog);
            }
            "pause" => {
                let p = !self.sim.paused;
                self.set_paused(p);
            }
            "unpause" => self.set_paused(false),
            "nextshow" => {
                self.fb.skip_show();
                if self.in_bind {
                    self.toast = Some(("Next show".to_string(), (self.now)()));
                }
            }
            "newflight" => {
                let seed = match a.get(1).and_then(|s| s.parse::<u32>().ok()) {
                    Some(s) => s,
                    None => {
                        ((self.now)() as u64)
                            .wrapping_mul(2654435761)
                            .wrapping_add(self.seed as u64) as u32
                            & 0x7fff_ffff
                    }
                };
                self.new_flight(seed);
                self.print(&format!("New flight, seed {seed}"), Tone::Value);
                if self.in_bind {
                    self.toast = Some((format!("New flight (seed {seed})"), (self.now)()));
                }
            }
            "render_tiff" | "screenshot" => {
                self.tiff_requests += 1;
                self.fb.key_down(0x54);
            }
            "status" => {
                let t = self.fb.telemetry();
                let r = &self.fb.gfx.r;
                let lines = [
                    format!("seed      {}", self.seed),
                    format!("aircraft  {} (#{})", t.aircraft, self.fb.current_aircraft()),
                    format!("show      {} t={:.1}s", t.maneuver, t.show_time),
                    format!("position  {:.0} {:.0} {:.0}", t.position.x, t.position.y, t.position.z),
                    format!(
                        "surface   {}x{}  screen {}x{}",
                        r.win_x, r.win_y, self.screen.0, self.screen.1
                    ),
                    format!("frames    {}  scratch failures {}", self.fb.frames, r.tmp.failures),
                    format!("paused    {}", self.sim.paused),
                ];
                for l in lines {
                    self.print(&l, Tone::Normal);
                }
            }
            "host_writeconfig" => {
                self.config_dirty = true;
                self.print("Config will be saved.", Tone::Dim);
            }
            "quit" | "exit" => {
                if self.can_quit {
                    self.quit = true;
                } else {
                    self.print("quit: not available in the browser", Tone::Warn);
                }
            }
            _ => {
                if let Some(i) = self.cvar_index(&cmd) {
                    if a.len() < 2 {
                        let c = &self.cvars[i];
                        let def = Cvar {
                            value: c.default,
                            ..c.clone()
                        };
                        let range = match c.kind {
                            Kind::Enum(n) => format!(" [{}]", n.join("|")),
                            Kind::Bool => " [0|1]".to_string(),
                            _ => {
                                let (lo, hi) = c.min_max();
                                format!(" [{lo} .. {hi}]")
                            }
                        };
                        let msg = format!(
                            "\"{}\" = \"{}\" ( def. \"{}\" ){}\n - {}",
                            c.name,
                            c.display(),
                            def.display(),
                            range,
                            c.help
                        );
                        self.print(&msg, Tone::Value);
                    } else {
                        let v = a[1..].join(" ");
                        if !self.set(&cmd, &v) {
                            self.print(&format!("{cmd}: bad value '{v}'"), Tone::Warn);
                        }
                    }
                } else {
                    self.print(&format!("Unknown command \"{}\"", a[0]), Tone::Warn);
                }
            }
        }
    }

    fn set_paused(&mut self, p: bool) {
        let wall = (self.now)();
        self.sim.rebase(wall);
        self.sim.paused = p;
    }

    pub fn paused(&self) -> bool {
        self.sim.paused
    }

    fn new_flight(&mut self, seed: u32) {
        let (wx, wy) = (self.fb.gfx.r.win_x, self.fb.gfx.r.win_y);
        let answer = self.fb.save_dialog_answer.clone();
        let mut fb = FlyBy::new(wx, wy, seed);
        fb.save_dialog_answer = answer;
        fb.set_time_scale(1.0);
        self.fb = fb;
        self.seed = seed;
        // The new FlyBy measures time from clock 0 on its first frame;
        // restart the simulation clock so the first show starts cleanly.
        let wall = (self.now)();
        self.sim.base_wall = wall;
        self.sim.base_sim = 0.0;
    }

    /* ---------- per-frame ---------- */

    /// The 3D render size for the current screen and `mat_resolution_scale`.
    fn render_size(&self) -> (usize, usize) {
        let pct = cvar::RESOLUTION_SCALES[self.get("mat_resolution_scale") as usize]
            .parse::<f64>()
            .unwrap_or(100.0);
        let (w, h) = self.screen;
        if pct >= 100.0 {
            return (w, h);
        }
        (
            ((w as f64 * pct / 100.0).ceil() as usize).max(1),
            ((h as f64 * pct / 100.0).ceil() as usize).max(1),
        )
    }

    /// Push cvar values into the simulation.
    fn apply(&mut self) {
        let backend = match self.get("mat_renderer") as usize {
            1 => Backend::Dib,
            2 => Backend::OpenGl,
            _ => Backend::ScreenSaver,
        };
        self.fb.gfx.r.backend = backend;
        let smoke = match self.get("smoke_style") as usize {
            1 => ARS_SOLIDSMOKE,
            2 => ARS_WIRESMOKE,
            3 => ARS_TRAILSMOKE,
            _ => ARS_RIBBONSMOKE,
        };
        if self.fb.smoke_type() != smoke {
            self.fb.set_smoke_type(smoke);
        }
        self.fb.draw = DrawFlags {
            sky: self.on("r_drawsky"),
            field: self.on("r_drawfield"),
            grid: self.on("r_drawgrid"),
            aircraft: self.on("r_drawaircraft"),
            smoke: self.on("r_drawsmoke"),
            vapor: self.on("r_drawvapor"),
        };
        let speed = self.get("host_timescale");
        if self.sim.speed != speed {
            let wall = (self.now)();
            self.sim.rebase(wall);
            self.sim.speed = speed;
        }
        let (rw, rh) = self.render_size();
        let (wx, wy) = window_size_for_screen(rw as i32, rh as i32);
        if self.fb.gfx.r.win_x != wx || self.fb.gfx.r.win_y != wy {
            self.fb.resize(wx, wy);
        }
    }

    fn ui_scale(&self) -> f32 {
        let s = self.get("ui_scale") as f32;
        if s > 0.0 {
            return s;
        }
        let (w, h) = (self.screen.0 as f32, self.screen.1 as f32);
        (w / 760.0).min(h / 560.0).clamp(0.6, 4.0)
    }

    fn handle_keys(&mut self, input: &Input) {
        for &vk in &input.keys {
            if self.shell.capture_key(vk) {
                continue;
            }
            if vk == cvar::VK_BACKQUOTE && self.on("con_enable") {
                self.shell.console_open = !self.shell.console_open;
                continue;
            }
            if self.shell.console_open {
                if let Some(line) = self.shell.console.key(vk) {
                    self.print(&format!("] {line}"), Tone::Echo);
                    self.exec(&line);
                } else if vk == cvar::VK_ESCAPE {
                    self.shell.console_open = false;
                }
                continue;
            }
            if vk == cvar::VK_ESCAPE {
                if self.ui.popup.is_some() {
                    self.ui.popup = None;
                } else if self.shell.options.is_some() {
                    self.shell.options = None;
                } else {
                    self.shell.menu_open = !self.shell.menu_open;
                    if !self.shell.menu_open {
                        self.shell.show_hints((self.now)());
                    }
                }
                continue;
            }
            if self.shell.menu_open || self.shell.options.is_some() {
                continue;
            }
            if let Some(cmd) = self.binds.get(vk).map(str::to_string) {
                self.in_bind = true;
                self.exec(&cmd);
                self.in_bind = false;
            }
        }
        if self.shell.console_open {
            for ch in input.text.chars() {
                if ch != '`' && ch != '~' && !ch.is_control() {
                    self.shell.console.insert(ch);
                }
            }
        }
    }

    /// Run one frame: input, simulation + 3D render, presentation, UI.
    /// Returns the frame (`0x00RRGGBB`, `size()` pixels).
    pub fn frame(&mut self, input: &Input) -> &[u32] {
        let t0 = (self.now)();
        let frame_ms = self.metrics.begin(t0);

        self.handle_keys(input);
        self.apply();

        // simulation + 3D render
        {
            let Engine { fb, sim, now, .. } = self;
            let mut clock = ClockAdapter { sim, now: &mut **now };
            fb.frame(&mut clock);
        }
        for m in self.fb.take_messages() {
            self.print(&m, Tone::Warn);
        }
        let t1 = (self.now)();

        // presentation
        let (sw, sh) = self.screen;
        let (rw, rh) = self.render_size();
        {
            let r = &self.fb.gfx.r;
            let vw = rw.min(r.win_x as usize);
            let vh = rh.min(r.win_y as usize);
            let bilinear = self.get("mat_filter") as usize == 1;
            self.post
                .scale(&r.fb, r.win_x as usize, vw, vh, &mut self.out, sw, sh, bilinear);
        }
        let params = PostParams {
            brightness: self.get("mat_brightness"),
            contrast: self.get("mat_contrast"),
            color_mode: self.get("mat_colormode") as usize,
            vignette: self.on("mat_vignette"),
            scanlines: self.on("mat_scanlines"),
        };
        self.post.apply(&mut self.out, sw, sh, &params);
        let t2 = (self.now)();

        self.metrics.push(
            Sample {
                frame_ms,
                sim_ms: (t1 - t0) as f32,
                post_ms: (t2 - t1) as f32,
                ui_ms: self.ui_ms,
            },
            t2,
        );

        // UI
        let scale = self.ui_scale();
        let ptr = Pointer {
            pos: (input.pointer.0 / scale, input.pointer.1 / scale),
            down: input.down,
            pressed: input.pressed,
            released: input.released,
            wheel: input.wheel,
        };
        let dt = if self.last_ui_frame > 0.0 {
            ((t2 - self.last_ui_frame) / 1000.0) as f32
        } else {
            0.016
        };
        self.last_ui_frame = t2;
        self.ui.begin(ptr, dt);
        let mut cmds = Vec::new();
        {
            let mut out = std::mem::take(&mut self.out);
            let mut fonts = std::mem::take(&mut self.fonts);
            let mut ui_state = std::mem::take(&mut self.ui);
            let mut sh_state = std::mem::take(&mut self.shell);
            {
                let canvas = Canvas::new(&mut out, sw as i32, sh as i32, scale, &mut fonts);
                let mut ui = Ui::new(canvas, &mut ui_state);
                sh_state.draw(&mut ui, self, t2, &mut cmds);
                ui.draw_popup();
            }
            ui_state.end();
            self.out = out;
            self.fonts = fonts;
            self.ui = ui_state;
            self.shell = sh_state;
        }
        if let Some(line) = self.shell.pending_submit.take() {
            self.print(&format!("] {line}"), Tone::Echo);
            self.exec(&line);
        }
        for c in cmds {
            self.exec(&c);
        }
        self.ui_ms = ((self.now)() - t2) as f32;
        &self.out
    }

    /// Pixels of the last frame.
    pub fn pixels(&self) -> &[u32] {
        &self.out
    }

    pub fn log(&self) -> &[(String, Tone)] {
        &self.log
    }

    fn toast(&self) -> Option<&(String, f64)> {
        self.toast.as_ref()
    }

    fn sim_speed(&self) -> f64 {
        self.sim.speed
    }

    fn render_dims(&self) -> (usize, usize) {
        self.render_size()
    }

    fn tone_color(t: Tone) -> Rgba {
        use crate::ui::theme::*;
        match t {
            Tone::Normal => CONSOLE_TEXT,
            Tone::Echo => CONSOLE_ECHO,
            Tone::Warn => CONSOLE_WARN,
            Tone::Dim => CONSOLE_DIM,
            Tone::Value => CONSOLE_CVAR,
        }
    }
}
