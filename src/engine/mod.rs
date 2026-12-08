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
pub mod game;
pub mod metrics;
pub mod post;
mod shell;

use crate::aurora::smoke::{ARS_RIBBONSMOKE, ARS_SOLIDSMOKE, ARS_TRAILSMOKE, ARS_WIRESMOKE};
use crate::flyby::{window_size_for_screen, Clock, DrawFlags, FlyBy};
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
    /// Keys released (ends `+` commands such as `+pitchup`).
    pub keys_up: Vec<u32>,
    /// The window lost focus: release every held key.
    pub focus_lost: bool,
    /// The first connected gamepad.
    pub pad: Option<game::Pad>,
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

    fn clock_ms_f64(&mut self) -> f64 {
        self.sim.at((self.now)())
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
    /// Device pixels per logical (CSS/point) pixel of the host display.
    pixel_ratio: f32,
    out: Vec<u32>,
    post: Post,
    pub metrics: Metrics,
    fonts: Fonts,
    ui: UiState,
    shell: Shell,
    quit: bool,
    config_dirty: bool,
    /// `r_reload_shaders` asked the host to rebuild the GPU pipelines.
    reload_shaders: bool,
    /// Whether the host can quit (native) — hides "Quit" on the web.
    pub can_quit: bool,
    ui_ms: f32,
    last_ui_frame: f64,
    log: Vec<(String, Tone)>,
    /// A notification from a key binding: (text, wall time shown).
    toast: Option<(String, f64)>,
    in_bind: bool,
    tiff_requests: u32,
    /// Set by the host when a GPU back end is available.
    pub gpu_available: bool,
    /// Description of the GPU back end (for the performance overlay).
    pub gpu_info: String,
    scene: Option<crate::gpu::scene::Scene>,
    /// Lens focus distance (follows the aircraft with autofocus lag).
    focus: f64,
    focus_time: f64,
    field_mesh: Option<std::rc::Rc<crate::gpu::scene::FieldMesh>>,
    field_gen: u64,
    /// Downsampled frame when supersampling.
    ss_buf: Vec<u32>,
    /// The simulator: world, cameras, flight controls, photo mode.
    pub game: game::Game,
    /// The sound mix for this frame (played by the host).
    pub audio: crate::audio::Mix,
    audio_track: crate::audio::Tracker,
    /// GPU mode: the size of the UI overlay in `out` and the box the UI
    /// drew last frame (only that part needs clearing), or None when `out`
    /// is not a valid overlay.
    overlay_prev: Option<((usize, usize), crate::ui::paint::DirtyBox)>,
    /// The part of the overlay that changed this frame (x0, y0, x1, y1),
    /// or None for all of it.
    overlay_dirty: Option<[u32; 4]>,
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
            pixel_ratio: 1.0,
            out: Vec::new(),
            post: Post::default(),
            metrics: Metrics::default(),
            fonts: Fonts::new(),
            ui: UiState::default(),
            shell: Shell::new(),
            quit: false,
            config_dirty: false,
            reload_shaders: false,
            can_quit: true,
            ui_ms: 0.0,
            last_ui_frame: 0.0,
            log: Vec::new(),
            toast: None,
            in_bind: false,
            tiff_requests: 0,
            gpu_available: false,
            gpu_info: String::new(),
            scene: None,
            focus: 0.0,
            focus_time: 0.0,
            field_mesh: None,
            field_gen: 0,
            ss_buf: Vec::new(),
            game: game::Game::default(),
            audio: crate::audio::Mix::default(),
            audio_track: crate::audio::Tracker::default(),
            overlay_prev: None,
            overlay_dirty: None,
        };
        e.print("FLYBY2 engine — Blue Impulse renderer, Rust port", Tone::Value);
        e.print("Type 'help' for commands, 'cvarlist' for settings.", Tone::Dim);
        e
    }

    /* ---------- host API ---------- */

    pub fn resize(&mut self, width: usize, height: usize) {
        self.screen = (width.max(1), height.max(1));
    }

    /// The display's device-pixel ratio (`devicePixelRatio`, winit's
    /// `scale_factor`); the UI is sized in logical pixels from it.
    pub fn set_pixel_ratio(&mut self, r: f32) {
        self.pixel_ratio = if r.is_finite() { r.clamp(0.5, 8.0) } else { 1.0 };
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
        self.shell.menu_open
            || self.shell.options.is_some()
            || self.shell.console_open
            || self.game.photo.is_some()
            || matches!(self.get("cam_mode") as usize, 3 | 4)
    }

    /// `fps_max` (0 = unlimited / display rate).
    pub fn fps_max(&self) -> u32 {
        self.get("fps_max") as u32
    }

    /// The config file contents if settings changed since the last call.
    /// Whether `r_reload_shaders` ran since the last call (the host owns
    /// the GPU device and rebuilds the pipelines from `src/gpu/shaders`).
    pub fn take_reload_shaders(&mut self) -> bool {
        std::mem::take(&mut self.reload_shaders)
    }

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
        // `auto` was a resolution-scale value in earlier configs.
        let value = if name.eq_ignore_ascii_case("mat_resolution_scale") && value.trim() == "auto" {
            "100"
        } else if name.eq_ignore_ascii_case("ui_scale") && value.trim().parse::<f64>() == Ok(0.0) {
            // 0 meant "automatic" in earlier configs; it is now 100%.
            "1"
        } else {
            value
        };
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
                let msg = match &mut self.game.world {
                    Some(w) if w.mode == crate::sim::world::Mode::FreeFlight => {
                        w.respawn();
                        "Respawned"
                    }
                    Some(w) => {
                        w.next_maneuver();
                        "Next manoeuvre"
                    }
                    None => {
                        self.fb.skip_show();
                        "Next show"
                    }
                };
                if self.in_bind {
                    self.toast = Some((msg.to_string(), (self.now)()));
                }
            }
            "photomode" => self.toggle_photo(),
            "smoke" => {
                if let Some(w) = &mut self.game.world {
                    w.player_smoke = !w.player_smoke;
                    let on = w.player_smoke;
                    if self.in_bind {
                        self.toast = Some((format!("Smoke {}", if on { "on" } else { "off" }), (self.now)()));
                    }
                }
            }
            "respawn" => {
                if let Some(w) = &mut self.game.world {
                    w.respawn();
                }
            }
            "runway" => match &mut self.game.world {
                Some(w) if w.mode == crate::sim::world::Mode::FreeFlight => {
                    w.spawn_on_runway();
                    self.game.throttle = 0.0;
                    self.print(
                        "On the runway: full throttle (Shift), pull back (Down) at 80 m/s.",
                        Tone::Value,
                    );
                }
                _ => self.print("runway: free flight only (sim_mode flight)", Tone::Warn),
            },
            "sim_maneuvers" => {
                let names: Vec<String> = match &self.game.world {
                    Some(w) => w.maneuvers.iter().map(|m| m.name.clone()).collect(),
                    None => crate::sim::pilot::parse(crate::sim::pilot::BUILTIN)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|m| m.name)
                        .collect(),
                };
                for n in names {
                    self.print(&format!("  {n}"), Tone::Normal);
                }
            }
            "sim_maneuver" => {
                let name = a[1..].join(" ");
                let ok = match &mut self.game.world {
                    Some(w) if w.mode == crate::sim::world::Mode::AirShow => w.fly_maneuver(&name),
                    _ => false,
                };
                if !ok {
                    self.print(
                        &format!("sim_maneuver: no manoeuvre \"{name}\" (air show only; see sim_maneuvers)"),
                        Tone::Warn,
                    );
                }
            }
            "sim_loadmaneuvers" => self.load_maneuvers(arg(1)),
            "r_reload_shaders" => {
                if cfg!(target_arch = "wasm32") {
                    self.print("r_reload_shaders: desktop builds only", Tone::Warn);
                } else {
                    self.reload_shaders = true;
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
                let t = self.telemetry();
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
            "enhanced" => {
                let on = match a.get(1) {
                    Some(v) => v != "0",
                    None => !self.on("mat_truecolor"),
                };
                let v = if on { "1" } else { "0" };
                self.exec(&format!(
                    "mat_supersample {}; mat_truecolor {v}; host_hires_clock {v}",
                    if on { "2x" } else { "off" }
                ));
                if self.in_bind {
                    let msg = format!("Enhanced mode: {}", if on { "On" } else { "Off" });
                    self.toast = Some((msg, (self.now)()));
                }
            }
            // Retired setting (the engine always uses the screensaver's
            // back end); ignore it in old config files.
            "mat_renderer" => {}
            "quit" | "exit" => {
                if self.can_quit {
                    self.quit = true;
                } else {
                    self.print("quit: not available in the browser", Tone::Warn);
                }
            }
            _ if self.action_command(&cmd) => {}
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

    /// `sim_loadmaneuvers FILE`: more air-show manoeuvres (desktop).
    fn load_maneuvers(&mut self, path: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string());
        #[cfg(target_arch = "wasm32")]
        let text: Result<String, String> = Err("no file access in the browser".into());
        let result = text.and_then(|t| match &mut self.game.world {
            Some(w) => w.load_maneuvers(&t),
            None => crate::sim::pilot::parse(&t).map(|m| m.len()),
        });
        match result {
            Ok(n) => self.print(&format!("Loaded {n} manoeuvres from {path}"), Tone::Value),
            Err(e) => self.print(&format!("sim_loadmaneuvers: {path}: {e}"), Tone::Warn),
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
        self.field_mesh = None;
        // The new FlyBy measures time from clock 0 on its first frame;
        // restart the simulation clock so the first show starts cleanly.
        let wall = (self.now)();
        self.sim.base_wall = wall;
        self.sim.base_sim = 0.0;
    }

    /* ---------- per-frame ---------- */

    /// The 3D render size for the current screen and `mat_resolution_scale`.
    fn render_size(&self) -> (usize, usize) {
        self.render_size_for(self.get("mat_resolution_scale") as usize)
    }

    /// Supersampling factor actually used for a `rw`x`rh` render: the
    /// requested `mat_supersample`, reduced so the supersampled surface stays
    /// within 24 Mpixel (2x on a 2880x1800 Retina window fits).
    fn supersample_for(&self, rw: usize, rh: usize) -> usize {
        const MAX_PIXELS: usize = 24_000_000;
        let mut k = self.get("mat_supersample") as usize + 1;
        while k > 1 && rw * rh * k * k > MAX_PIXELS {
            k -= 1;
        }
        k
    }

    /// The 3D surface size (before `window_size_for_screen`): render size
    /// times the supersampling factor.
    fn surface_size(&self) -> (usize, usize, usize) {
        let (rw, rh) = self.render_size();
        let k = self.supersample_for(rw, rh);
        (rw * k, rh * k, k)
    }

    /// The 3D render size (device pixels) for resolution-scale option `idx`.
    fn render_size_for(&self, idx: usize) -> (usize, usize) {
        let pct = cvar::RESOLUTION_SCALES
            .get(idx)
            .and_then(|p| p.parse::<f64>().ok())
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
        self.fb.gfx.r.truecolor = self.on("mat_truecolor");
        self.fb.hires_clock = self.on("host_hires_clock");
        let (sw, sh, _) = self.surface_size();
        let (wx, wy) = window_size_for_screen(sw as i32, sh as i32);
        if self.fb.gfx.r.win_x != wx || self.fb.gfx.r.win_y != wy {
            self.fb.resize(wx, wy);
        }
    }

    /// Device pixels per UI unit: one UI unit is one logical pixel of the
    /// display, shrunk if the window is too small for the dialogs, times
    /// the user's `ui_scale` (1 = 100%).
    fn ui_scale(&self) -> f32 {
        let (w, h) = (self.screen.0 as f32, self.screen.1 as f32);
        let fit = (w / 760.0).min(h / 560.0);
        let base = self.pixel_ratio.min(fit).max(0.5 * self.pixel_ratio);
        let user = self.get("ui_scale") as f32;
        let user = if user > 0.0 { user } else { 1.0 };
        (base * user).max(0.25)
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
                if self.game.photo.is_some() && !self.shell.menu_open && self.shell.options.is_none() {
                    self.toggle_photo();
                } else if self.ui.popup.is_some() {
                    self.ui.popup = None;
                } else if self.shell.options.is_some() {
                    self.shell.options = None;
                } else {
                    self.shell.menu_open = !self.shell.menu_open;
                    if !self.shell.menu_open {
                        self.shell.show_hints((self.now)());
                    } else {
                        self.release_held();
                    }
                }
                continue;
            }
            if self.shell.menu_key(vk) || self.shell.menu_open || self.shell.options.is_some() {
                continue;
            }
            if let Some(cmd) = self.binds.get(vk).map(str::to_string) {
                self.press_bound(vk, &cmd);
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

        self.handle_key_ups(input);
        self.handle_keys(input);
        self.handle_pad(input);
        self.apply();
        self.sync_world();
        let gpu = self.gpu_mode();
        self.fb.draw_raster = !gpu;

        // simulation + 3D render: the simulator's world, or the original
        // show (Classic mode)
        let wall_dt = (frame_ms as f64 / 1000.0).clamp(0.0, 0.25);
        if !self.game_frame(input, wall_dt, gpu) {
            let Engine { fb, sim, now, .. } = self;
            let mut clock = ClockAdapter { sim, now: &mut **now };
            fb.frame(&mut clock);
        }
        for m in self.fb.take_messages() {
            self.print(&m, Tone::Warn);
        }
        self.update_audio(wall_dt);
        let t1 = (self.now)();

        // presentation
        let (sw, sh) = self.screen;
        let (rw, rh) = self.render_size();
        let (_, _, k) = self.surface_size();
        if gpu {
            // The GPU draws the 3D scene; `out` becomes the transparent UI
            // overlay composited on top of it.  Clear what the UI drew last
            // frame (the rest is still transparent).
            match self.overlay_prev {
                Some((size, (x0, y0, x1, y1))) if size == (sw, sh) && self.out.len() == sw * sh => {
                    if x0 < x1 {
                        for y in y0 as usize..y1 as usize {
                            self.out[y * sw + x0 as usize..y * sw + x1 as usize].fill(0);
                        }
                    }
                }
                _ => {
                    self.out.clear();
                    self.out.resize(sw * sh, 0);
                    self.overlay_prev = None;
                }
            }
            let Engine {
                fb,
                game,
                field_mesh,
                field_gen,
                ..
            } = self;
            let parts = match (&game.world, &game.view) {
                (Some(w), Some(v)) => Some(game::world_parts(w, fb, v)),
                (Some(_), None) => None,
                (None, _) => fb.scene_parts(),
            };
            let mut focus_range = None;
            self.scene = parts.map(|parts| {
                let field = match (&*field_mesh, parts.field) {
                    (Some(m), Some(_)) => Some(m.clone()),
                    (None, Some(f)) => {
                        *field_gen += 1;
                        let m = std::rc::Rc::new(crate::gpu::scene::build_field(f, *field_gen));
                        *field_mesh = Some(m.clone());
                        Some(m)
                    }
                    _ => None,
                };
                let d = crate::impulse::types::sub(&parts.focus, &parts.eye.p);
                let mut r = libm::sqrt(d.x * d.x + d.y * d.y + d.z * d.z);
                if game.view.is_some_and(|v| v.hide_target) {
                    r = 2000.0; // cockpit: focus on the world outside
                }
                focus_range = Some((r, parts.time));
                crate::gpu::scene::build(&parts, field, sw as f64, sh as f64, 0.9)
            });
            // autofocus on the aircraft, with a little lag like a real lens
            if let Some((range, time)) = focus_range {
                let manual = self.get("mat_dof_focus");
                let target = if manual > 0.0 { manual } else { range.max(3.0) };
                let parts_time = time;
                // wall time, or simulation time when it runs faster
                let sim_dt = (parts_time - self.focus_time).max(0.0);
                // (at least a 60 Hz frame, so focus settles even when the
                // clock stalls: pause, skipped shows, throttled pages)
                let dt = (frame_ms as f64 / 1000.0).max(sim_dt).clamp(1.0 / 60.0, 1.0);
                let k = 1.0 - libm::exp(-dt * self.get("mat_dof_speed"));
                // a new show is a new shot: refocus at once
                let new_shot = parts_time < self.focus_time || manual > 0.0;
                self.focus_time = parts_time;
                self.focus = if self.focus <= 0.0 || new_shot {
                    target
                } else {
                    self.focus + (target - self.focus) * k
                };
            }
        } else {
            self.scene = None;
            self.overlay_prev = None;
        }
        if !gpu {
            let r = &self.fb.gfx.r;
            let bilinear = self.get("mat_filter") as usize == 1;
            if k > 1 {
                // Supersampled: box-filter k x k blocks down to the render
                // size, then scale that to the window as usual.
                let mut small = std::mem::take(&mut self.ss_buf);
                post::downsample(&r.fb, r.win_x as usize, k, rw, rh, &mut small);
                self.post.scale(&small, rw, rw, rh, &mut self.out, sw, sh, bilinear);
                self.ss_buf = small;
            } else {
                let vw = rw.min(r.win_x as usize);
                let vh = rh.min(r.win_y as usize);
                self.post
                    .scale(&r.fb, r.win_x as usize, vw, vh, &mut self.out, sw, sh, bilinear);
            }
        }
        let params = self.post_params();
        if !gpu {
            self.post.apply(&mut self.out, sw, sh, &params);
        }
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
                let drawn = ui.c.dirty;
                self.overlay_dirty = None;
                if gpu {
                    if let Some((_, prev)) = self.overlay_prev {
                        let (x0, y0, x1, y1) = crate::ui::paint::union_box(prev, drawn);
                        self.overlay_dirty = Some(if x0 < x1 {
                            [x0 as u32, y0 as u32, x1 as u32, y1 as u32]
                        } else {
                            [0; 4]
                        });
                    }
                    self.overlay_prev = Some(((sw, sh), drawn));
                }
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

    /// Pixels of the last frame: the finished frame (software renderer),
    /// or the premultiplied UI overlay when [`Engine::gpu_scene`] is set.
    pub fn pixels(&self) -> &[u32] {
        &self.out
    }

    /// GPU mode: the box (x0, y0, x1, y1) of the overlay that changed since
    /// the previous frame (empty when x0 >= x1), or None if all of it may
    /// have.  Pixels outside it are unchanged from the previous frame.
    pub fn overlay_dirty(&self) -> Option<[u32; 4]> {
        self.overlay_dirty
    }

    /// The lens focus distance (GPU depth of field).
    pub fn focus_distance(&self) -> f64 {
        self.focus
    }

    /// True when the GPU back end draws the 3D scene this frame.
    pub fn gpu_mode(&self) -> bool {
        self.gpu_available && self.get("r_renderer") as usize == 0
    }

    /// The scene for the GPU back end (GPU mode, once a show is running).
    pub fn gpu_scene(&self) -> Option<&crate::gpu::scene::Scene> {
        self.scene.as_ref()
    }

    fn post_params(&self) -> PostParams {
        PostParams {
            brightness: self.get("mat_brightness"),
            contrast: self.get("mat_contrast"),
            color_mode: self.get("mat_colormode") as usize,
            vignette: self.on("mat_vignette"),
            scanlines: self.on("mat_scanlines"),
        }
    }

    /// Post-processing for the GPU compositor.
    pub fn gpu_post(&self) -> crate::gpu::PostUniform {
        let p = self.post_params();
        crate::gpu::PostUniform {
            brightness: p.brightness as f32,
            contrast: p.contrast as f32,
            color_mode: p.color_mode as u32,
            vignette: p.vignette,
            scanlines: p.scanlines,
            bloom: if self.on("mat_bloom") { 0.6 } else { 0.0 },
            // (no depth of field from the cockpit: eyes refocus)
            dof_focus: if self.on("mat_dof") && self.focus > 0.0 && !self.game.view.is_some_and(|v| v.hide_target) {
                self.focus as f32
            } else {
                0.0
            },
            dof_radius: 9.0 * self.get("mat_dof_aperture") as f32,
            chroma: if self.on("mat_chromatic") { 1.0 } else { 0.0 },
            dof_debug: self.on("mat_dof_debug"),
            tonemap: self.on("mat_tonemap"),
            exposure: self.get("mat_exposure") as f32,
            motion_blur: self.get("mat_motionblur") as f32,
            motion_keep: if self.focus > 0.0 && !self.game.view.is_some_and(|v| v.hide_target) {
                self.focus as f32
            } else {
                0.0
            },
            clouds: if self.on("r_drawsky") {
                self.get("r_clouds") as f32
            } else {
                0.0
            },
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    fn engine(w: usize, h: usize) -> (Engine, Rc<Cell<f64>>) {
        let t = Rc::new(Cell::new(0.0));
        let tc = t.clone();
        (Engine::new(w, h, 1, Box::new(move || tc.get())), t)
    }

    fn step(e: &mut Engine, t: &Cell<f64>, input: &Input) {
        t.set(t.get() + 16.0);
        e.frame(input);
    }

    fn keys(k: &[u32]) -> Input {
        Input {
            keys: k.to_vec(),
            ..Input::default()
        }
    }

    #[test]
    fn default_presentation_is_the_original_frame() {
        let (mut e, t) = engine(320, 240);
        for _ in 0..60 {
            step(&mut e, &t, &Input::default());
        }
        let r = &e.fb.gfx.r;
        let mut orig = Vec::new();
        crate::present::to_0rgb(&r.fb, r.win_x as usize, 320, 240, &mut orig);
        assert_eq!(e.pixels(), &orig[..]);
    }

    #[test]
    fn binds_and_menu_routing() {
        let (mut e, t) = engine(320, 240);
        step(&mut e, &t, &keys(&[b'F' as u32]));
        assert_eq!(e.get("cl_showfps"), 1.0);
        // While the menu is open, bindings do not fire.
        e.set_menu(true);
        step(&mut e, &t, &keys(&[b'F' as u32]));
        assert_eq!(e.get("cl_showfps"), 1.0);
        step(&mut e, &t, &keys(&[cvar::VK_ESCAPE]));
        assert!(!e.wants_cursor());
        step(&mut e, &t, &keys(&[b'3' as u32]));
        assert_eq!(e.get("smoke_style"), 2.0);
        assert_eq!(e.fb.smoke_type(), ARS_WIRESMOKE);
    }

    #[test]
    fn menu_keyboard_navigation() {
        let (mut e, t) = engine(640, 480);
        e.set_menu(true);
        step(&mut e, &t, &Input::default());
        // The first Down selects Resume; four more (past Air Show, Free
        // Flight and New Flight) reach Options.
        step(&mut e, &t, &keys(&[0x28, 0x28, 0x28, 0x28, 0x28, 0x0D]));
        assert!(e.shell.options.is_some());
        step(&mut e, &t, &keys(&[cvar::VK_ESCAPE]));
        assert!(e.shell.options.is_none() && e.shell.menu_open);
        step(&mut e, &t, &keys(&[0x26, 0x26, 0x0D]));
        assert!(!e.shell.menu_open);
    }

    #[test]
    fn game_modes_and_held_flight_controls() {
        let (mut e, t) = engine(320, 240);
        e.gpu_available = true;
        e.exec("sim_mode airshow");
        for _ in 0..120 {
            step(&mut e, &t, &Input::default());
        }
        assert!(e.game.world.is_some() && e.gpu_scene().is_some());
        assert_eq!(e.get("cam_mode") as usize, 5, "the air show starts on the director");
        assert_eq!(e.game.world.as_ref().unwrap().planes.len(), 4);

        e.exec("sim_mode flight");
        step(&mut e, &t, &Input::default());
        let pitch0 = e.game.flight.pitch;
        // hold the Down arrow (+pitchup) for a second, then let go
        step(&mut e, &t, &keys(&[0x28]));
        for _ in 0..60 {
            step(&mut e, &t, &keys(&[0x28])); // auto-repeat is ignored
        }
        assert!(e.game.actions.pitch_up);
        assert!(
            e.game.flight.pitch > pitch0 + 10.0,
            "pitched up: {}",
            e.game.flight.pitch
        );
        let up = Input {
            keys_up: vec![0x28],
            ..Input::default()
        };
        step(&mut e, &t, &up);
        assert!(!e.game.actions.pitch_up && e.game.held.is_empty());

        e.exec("sim_mode classic");
        step(&mut e, &t, &Input::default());
        assert!(e.game.world.is_none());
    }

    #[test]
    fn photo_mode_pauses_and_restores() {
        let (mut e, t) = engine(320, 240);
        e.exec("sim_mode airshow");
        step(&mut e, &t, &Input::default());
        e.exec("photomode");
        assert!(e.paused() && e.photo_mode());
        assert_eq!(e.get("cam_mode") as usize, 3);
        step(&mut e, &t, &keys(&[cvar::VK_ESCAPE]));
        assert!(!e.paused() && !e.photo_mode());
        assert_eq!(e.get("cam_mode") as usize, 5);
    }

    #[test]
    fn sound_follows_the_aircraft_and_mutes() {
        let (mut e, t) = engine(160, 120);
        e.exec("sim_mode flight; cam_mode chase");
        for _ in 0..20 {
            step(&mut e, &t, &Input::default());
        }
        let v = e.audio.voices[0];
        assert!(
            e.audio.master > 0.0 && v.gain > 0.05 && v.pitch > 0.9 && v.pitch < 1.1,
            "{:?}",
            e.audio
        );
        assert!(e.audio.wind.gain > 0.0, "chase camera moves with the jet");
        e.exec("snd_enable 0");
        step(&mut e, &t, &Input::default());
        assert_eq!(e.audio.master, 0.0);
        // the classic show is heard too
        e.exec("snd_enable 1; sim_mode classic");
        for _ in 0..40 {
            step(&mut e, &t, &Input::default());
        }
        assert!(e.audio.master > 0.0);
    }

    #[test]
    fn console_typing_runs_commands() {
        let (mut e, t) = engine(320, 240);
        step(&mut e, &t, &keys(&[cvar::VK_BACKQUOTE]));
        assert!(e.wants_cursor());
        let mut inp = keys(&[b'S' as u32]);
        inp.text = "host_timescale 2.5".into();
        step(&mut e, &t, &inp);
        // Typing "s" in the console must not trigger the S binding or others.
        step(&mut e, &t, &keys(&[0x0D]));
        assert_eq!(e.get("host_timescale"), 2.5);
        assert!(e.log().iter().any(|(l, _)| l == "] host_timescale 2.5"));
    }

    #[test]
    fn pause_freezes_simulation_time() {
        let (mut e, t) = engine(160, 120);
        for _ in 0..30 {
            step(&mut e, &t, &Input::default());
        }
        e.exec("pause");
        let before = e.fb.telemetry().show_time;
        for _ in 0..30 {
            step(&mut e, &t, &Input::default());
        }
        assert_eq!(e.fb.telemetry().show_time, before);
        e.exec("pause");
        for _ in 0..30 {
            step(&mut e, &t, &Input::default());
        }
        assert!(e.fb.telemetry().show_time > before);
    }

    #[test]
    fn config_round_trip() {
        let (mut a, _) = engine(64, 48);
        a.exec("mat_colormode sepia; mat_brightness 1.35; cl_showperf 2; bind Q \"nextshow\"; unbind T");
        let text = a.config_text();
        let (mut b, _) = engine(64, 48);
        b.exec(&text);
        for (x, y) in a.cvars.iter().zip(&b.cvars) {
            assert_eq!(x.value, y.value, "{}", x.name);
        }
        let mut ma = a.binds.map.clone();
        let mut mb = b.binds.map.clone();
        ma.sort();
        mb.sort();
        assert_eq!(ma, mb);
        assert_eq!(b.binds.get(b'Q' as u32), Some("nextshow"));
        assert_eq!(b.binds.get(b'T' as u32), None);
    }

    #[test]
    fn truecolor_keeps_low_bits() {
        let (mut e, t) = engine(320, 240);
        for _ in 0..30 {
            step(&mut e, &t, &Input::default());
        }
        let low = |e: &Engine| e.fb.gfx.r.fb.iter().any(|p| p & 0x070707 != 0);
        assert!(!low(&e), "the original stores 5:5:5 colours");
        e.exec("enhanced 1");
        for _ in 0..30 {
            step(&mut e, &t, &Input::default());
        }
        assert!(low(&e));
        assert!(e.fb.hires_clock);
        assert_eq!(e.fb.gfx.r.win_x, 641);
    }

    #[test]
    fn downsample_2x_matches_generic_box_filter() {
        let src: Vec<u32> = (0..64u32 * 32).map(|i| i.wrapping_mul(2654435761)).collect();
        let mut fast = Vec::new();
        post::downsample(&src, 64, 2, 32, 16, &mut fast);
        for y in 0..16 {
            for x in 0..32 {
                let px = [
                    src[2 * y * 64 + 2 * x],
                    src[2 * y * 64 + 2 * x + 1],
                    src[(2 * y + 1) * 64 + 2 * x],
                    src[(2 * y + 1) * 64 + 2 * x + 1],
                ];
                let ch = |s: u32| (px.iter().map(|p| (p >> s) & 255).sum::<u32>() + 2) / 4;
                assert_eq!(fast[y * 32 + x], (ch(16) << 16) | (ch(8) << 8) | ch(0));
            }
        }
    }

    #[test]
    fn autofocus_tracks_the_aircraft() {
        let (mut e, t) = engine(320, 240);
        e.gpu_available = true; // the engine only builds the scene
        let range = |e: &Engine| {
            let p = e.fb.scene_parts().unwrap();
            let d = crate::impulse::types::sub(&p.focus, &p.eye.p);
            libm::sqrt(d.x * d.x + d.y * d.y + d.z * d.z)
        };
        for _ in 0..120 {
            step(&mut e, &t, &Input::default());
        }
        assert!(e.gpu_scene().is_some());
        let err = (e.focus_distance() - range(&e)).abs() / range(&e);
        assert!(err < 0.05, "focus {} range {}", e.focus_distance(), range(&e));
        assert!(e.gpu_post().dof_focus > 0.0);
        // a new show refocuses at once
        e.exec("nextshow");
        step(&mut e, &t, &Input::default());
        step(&mut e, &t, &Input::default());
        let err = (e.focus_distance() - range(&e)).abs() / range(&e);
        assert!(
            err < 0.05,
            "after nextshow: focus {} range {}",
            e.focus_distance(),
            range(&e)
        );
    }

    #[test]
    fn render_scale_resizes_surface() {
        let (mut e, t) = engine(400, 300);
        e.exec("mat_resolution_scale 50");
        step(&mut e, &t, &Input::default());
        assert_eq!((e.fb.gfx.r.win_x, e.fb.gfx.r.win_y), (201, 151));
        assert_eq!(e.pixels().len(), 400 * 300);
        e.exec("mat_resolution_scale 100; mat_supersample 2x");
        step(&mut e, &t, &Input::default());
        assert_eq!((e.fb.gfx.r.win_x, e.fb.gfx.r.win_y), (801, 601));
        assert_eq!(e.pixels().len(), 400 * 300);
    }

    #[test]
    fn ui_scale_follows_pixel_ratio_and_slider() {
        let (mut e, _t) = engine(1600, 1000);
        assert_eq!(e.ui_scale(), 1.0);
        e.set_pixel_ratio(2.0);
        assert!((e.ui_scale() - 1000.0 / 560.0).abs() < 1e-4); // too small for 2x: fit
        e.resize(3200, 2000);
        assert_eq!(e.ui_scale(), 2.0);
        e.exec("ui_scale 1.5");
        assert_eq!(e.ui_scale(), 3.0);
        e.exec("ui_scale 0"); // the old "automatic" value
        assert_eq!(e.get("ui_scale"), 1.0);
    }
}
