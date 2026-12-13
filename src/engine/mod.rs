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

mod commands;
pub mod cvar;
mod environment;
pub mod game;
mod gear;
mod hangar;
pub(crate) mod jets;
pub mod metrics;
pub mod model;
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
    menu_paused: bool,
}

impl SimClock {
    fn at(&self, wall: f64) -> f64 {
        if self.paused || self.menu_paused {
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

/// Graphics presets for the quick settings and `gfx_preset`: the settings
/// each one writes.  "original" is the shipped look (software renderer,
/// 16-bit colour, millisecond clock, no post effects); "improved" is the
/// GPU renderer with its effects at their defaults, plus 2x supersampling
/// and 32-bit colour for the software renderer (used where no GPU is
/// available).  The default settings match "improved" where a GPU is.
pub const GFX_PRESETS: &[(&str, &[(&str, &str)])] = &[
    (
        "original",
        &[
            ("r_renderer", "software"),
            ("mat_resolution_scale", "100"),
            ("mat_supersample", "off"),
            ("mat_truecolor", "0"),
            ("host_hires_clock", "0"),
            ("mat_colormode", "normal"),
            ("mat_vignette", "0"),
            ("mat_scanlines", "0"),
            ("mat_brightness", "1"),
            ("mat_contrast", "1"),
        ],
    ),
    (
        "improved",
        &[
            ("r_renderer", "gpu"),
            ("mat_resolution_scale", "100"),
            ("mat_supersample", "2x"),
            ("mat_truecolor", "1"),
            ("mat_colormode", "normal"),
            ("mat_vignette", "0"),
            ("mat_scanlines", "0"),
            ("mat_brightness", "1"),
            ("mat_contrast", "1"),
            ("mat_tonemap", "1"),
            ("mat_bloom", "1"),
            ("mat_dof", "1"),
            ("mat_motionblur", "0.5"),
            ("r_shadows", "1"),
            ("r_clouds", "0.45"),
        ],
    ),
];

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
    fonts: Option<Fonts>,
    menu_cached: bool,
    /// The last UI overlay was a menu that may be kept while nothing changes.
    ui_still: bool,
    menu_background: Vec<u32>,
    environment: environment::Environment,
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
    /// Config loading: `unbindall` ran / the `bindversion` it declared.
    binds_cleared: bool,
    bind_version: u32,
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
    /// The briefing's showroom: the hangar mesh, a built-in jet shown in
    /// it (Swift, Meridian) and when the showroom opened (wall ms).
    hangar_mesh: Option<std::rc::Rc<crate::gpu::scene::FieldMesh>>,
    showroom_jet: Option<(&'static str, jets::Jet)>,
    showroom_since: Option<f64>,
    /// Gear-down copies of the models on the ground.
    gear: gear::GearCache,
    /// Seconds the showroom has been open (this frame).
    showroom_t: f64,
    /// Imported models replacing built-in aircraft (`mdl_load`), kept
    /// across new flights.
    model_overrides: Vec<(usize, std::rc::Rc<crate::impulse::srf::Srf>)>,
    /// Detailed models (`r_detailmodels`): glTF bytes not yet imported,
    /// the imported ones, whether they are in place, and whether the
    /// native build has looked for them on disk.
    detail_src: Vec<(usize, Vec<u8>)>,
    /// (aircraft, detailed, original: drawn instead when the jet is small)
    detail: Vec<(
        usize,
        std::rc::Rc<crate::impulse::srf::Srf>,
        std::rc::Rc<crate::impulse::srf::Srf>,
    )>,
    detail_on: bool,
    detail_looked: bool,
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
            fonts: Some(Fonts::new()),
            menu_cached: false,
            ui_still: false,
            menu_background: Vec::new(),
            environment: Default::default(),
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
            binds_cleared: false,
            bind_version: 0,
            tiff_requests: 0,
            gpu_available: false,
            gpu_info: String::new(),
            scene: None,
            focus: 0.0,
            focus_time: 0.0,
            field_mesh: None,
            field_gen: 0,
            hangar_mesh: None,
            showroom_jet: None,
            showroom_since: None,
            gear: gear::GearCache::default(),
            showroom_t: 0.0,
            model_overrides: Vec::new(),
            detail_src: Vec::new(),
            detail: Vec::new(),
            detail_on: false,
            detail_looked: false,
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
        self.menu_cached = false;
        self.screen = (width.max(1), height.max(1));
    }

    /// The display's device-pixel ratio (`devicePixelRatio`, winit's
    /// `scale_factor`); the UI is sized in logical pixels from it.
    pub fn set_pixel_ratio(&mut self, r: f32) {
        if r != self.pixel_ratio {
            self.menu_cached = false;
        }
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
            || self.shell.pointer_awake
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

    /// Run a saved config file.  A config written before some default
    /// bindings existed (no `bindversion`, or an older one) replaces every
    /// binding with its own list, which would leave the newer actions (the
    /// flight controls, ...) on no key: give each such action its default
    /// key when that key is free.
    /// True if the bindings were upgraded (the config should be saved).
    pub fn load_config(&mut self, text: &str) -> bool {
        self.binds_cleared = false;
        self.bind_version = 0;
        self.exec(text);
        let upgrade = self.binds_cleared && self.bind_version < cvar::BINDS_VERSION;
        if upgrade {
            self.binds.upgrade();
            self.config_dirty = true;
        }
        self.binds_cleared = false;
        upgrade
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
        let name = if name.eq_ignore_ascii_case("sim_grid") {
            "r_drawgrid"
        } else {
            name
        };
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
        let value = if name.eq_ignore_ascii_case("sim_mode") {
            match value.to_ascii_lowercase().as_str() {
                "classic" | "airshow" => {
                    self.game.team = value.eq_ignore_ascii_case("airshow");
                    self.game.act_seconds = 0.0;
                    self.menu_cached = false;
                    "show"
                }
                "2" => "flight",
                _ => value,
            }
        } else {
            value
        };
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
            self.menu_cached = false;
            if self.cvars[i].name == "sim_mode" {
                self.game.act_seconds = 0.0;
            }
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
        s.push_str(&format!("bindversion {}\n", cvar::BINDS_VERSION));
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
        for (i, m) in &self.model_overrides {
            fb.set_model(*i, m.clone());
        }
        // (a new show starts with the original models; sync_detail puts
        // the detailed ones back)
        self.detail_on = false;
        fb.set_time_scale(1.0);
        self.fb = fb;
        self.seed = seed;
        self.game.display_number = 0;
        self.game.act_seconds = 0.0;
        self.field_mesh = None;
        // The new FlyBy measures time from clock 0 on its first frame;
        // restart the simulation clock so the first show starts cleanly.
        let wall = (self.now)();
        self.sim.base_wall = wall;
        self.sim.base_sim = 0.0;
        self.sync_detail();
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
        // Keep every menu entry reachable even on small displays or with large type.
        if self.shell.menu_open || self.shell.options.is_some() {
            (base * user).min(fit).max(0.1)
        } else {
            (base * user).max(0.25)
        }
    }

    /// The menus stop the simulation clock (free flight only).
    pub(crate) fn menu_holds(&self) -> bool {
        (self.shell.menu_open || self.shell.options.is_some()) && self.sim_mode() != 0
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
                } else if self.shell.menu_open && self.shell.briefing.is_some() {
                    self.shell.briefing = None;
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
        self.sync_detail();
        let menu_up = self.shell.menu_open || self.shell.options.is_some();
        if !menu_up {
            self.shell.started = true;
        }
        // The air show plays on behind the menus; free flight holds still
        // (nobody is flying the jet), and that still frame is cached.
        let menu = self.menu_holds();
        if menu != self.sim.menu_paused {
            self.sim.rebase(t0);
            self.sim.menu_paused = menu;
            self.menu_cached = false;
        }
        let gpu = self.gpu_mode();
        // the free-flight briefing shows the chosen jet in a hangar
        let showroom = gpu && self.shell.menu_open && self.shell.options.is_none() && self.shell.briefing.is_some();
        let reuse = menu && self.menu_cached && gpu == self.scene.is_some() && !showroom;
        if reuse
            && !self.ui.changing
            && !self.shell.console_open
            && self.shell.options.is_none()
            && !self.on("cl_showfps")
            && !self.on("cl_showperf")
            && !input.down
            && !input.pressed
            && !input.released
            && input.wheel == 0.0
            && input.keys.is_empty()
            && input.text.is_empty()
            && self.ui.ptr.pos == (input.pointer.0 / self.ui_scale(), input.pointer.1 / self.ui_scale())
        {
            self.overlay_dirty = Some([0; 4]);
            self.metrics.push(
                Sample {
                    frame_ms,
                    ..Default::default()
                },
                t0,
            );
            return &self.out;
        }
        // The air show plays on behind an unchanged menu: redraw only the
        // scene and keep last frame's UI overlay.
        let still_ui = gpu
            && menu_up
            && !menu
            && self.ui_still
            && !self.ui.changing
            && self.ui.popup.is_none()
            && !self.shell.console_open
            && !self.on("cl_showfps")
            && !self.on("cl_showperf")
            && !input.down
            && !input.pressed
            && !input.released
            && input.wheel == 0.0
            && input.keys.is_empty()
            && input.text.is_empty()
            && self.ui.ptr.pos == (input.pointer.0 / self.ui_scale(), input.pointer.1 / self.ui_scale());
        let dt = self.environment.update(
            self.sim.at(t0),
            self.get("env_time"),
            self.get("env_day_minutes"),
            self.get("env_weather") as usize,
        );
        if self.sim_mode() == 0 {
            self.game.act_seconds += dt;
            if self.game.act_seconds >= 45.0 {
                self.next_display();
            }
        }
        self.apply();
        self.sync_world();
        self.fb.draw_raster = !gpu;

        // simulation + 3D render: the simulator's world, or the original
        // show (Classic mode)
        let wall_dt = (frame_ms as f64 / 1000.0).clamp(0.0, 0.25);
        if !reuse && !self.game_frame(input, wall_dt, gpu) {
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
                _ if still_ui && self.out.len() == sw * sh => {}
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
            if showroom {
                self.prepare_showroom();
            } else {
                self.showroom_since = None;
            }
            if !reuse {
                let terrain = self.terrain_on() && !showroom;
                let glow = self.on("r_drawglow");
                let trees = self.on("r_drawtrees");
                let show = showroom.then(|| self.showroom_view());
                self.prepare_gear(show.as_ref());
                let Engine {
                    fb,
                    game,
                    field_mesh,
                    field_gen,
                    detail,
                    hangar_mesh,
                    showroom_jet,
                    gear,
                    ..
                } = self;
                let parts = match (&game.world, &game.view) {
                    _ if show.is_some() => show.as_ref().map(|s| hangar::parts(s, fb, showroom_jet.as_ref(), gear)),
                    (Some(w), Some(v)) => Some(game::world_parts(w, fb, v, game.jet.as_ref(), gear)),
                    (Some(_), None) => None,
                    (None, _) => fb.scene_parts(),
                };
                let mut focus_range = None;
                self.scene = parts.map(|mut parts| {
                    // a detailed jet a few dozen pixels long is drawn with
                    // the original model (the same outline, a tenth of the
                    // triangles)
                    if !detail.is_empty() {
                        let fov_tan = parts.fov_tan.unwrap_or(std::f64::consts::SQRT_2 / 4.0);
                        let far = sh as f64 * 16.0 / (2.0 * fov_tan * 30.0);
                        for (srf, pose) in parts.aircraft.iter_mut() {
                            if let Some(d) = detail.iter().find(|d| std::ptr::eq(*srf, &*d.1)) {
                                let v = crate::impulse::types::sub(&pose.p, &parts.eye.p);
                                if v.x * v.x + v.y * v.y + v.z * v.z > far * far {
                                    *srf = &d.2;
                                }
                            }
                        }
                    }
                    let field = match (&*field_mesh, parts.field) {
                        (Some(m), Some(_)) if m.simulator => Some(m.clone()),
                        (_, Some(f)) => {
                            *field_gen += 1;
                            let m = std::rc::Rc::new(crate::gpu::scene::build_field(f, *field_gen, true));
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
                    let mut s = crate::gpu::scene::build(&parts, field, sw as f64, sh as f64, 0.9, true);
                    s.weather = self.environment.sample;
                    if let Some(sv) = &show {
                        hangar::dress(&mut s, hangar_mesh, sv.time);
                    }
                    if glow && parts.draw.aircraft {
                        // engine output: the simulator's, else a steady
                        // display power
                        let thrust: Vec<f64> = match (&game.world, &game.view) {
                            (Some(w), Some(v)) => w
                                .planes
                                .iter()
                                .enumerate()
                                .filter(|(i, p)| !(*i == 0 && v.hide_target) && p.wreck.is_none())
                                .map(|(_, p)| p.body.spool)
                                .collect(),
                            _ => Vec::new(),
                        };
                        let planes: Vec<crate::gpu::glow::Glowing> = parts
                            .aircraft
                            .iter()
                            .enumerate()
                            .map(|(i, (srf, pose))| crate::gpu::glow::Glowing {
                                srf,
                                pose: *pose,
                                thrust: if show.is_some() {
                                    0.0
                                } else {
                                    thrust.get(i).copied().unwrap_or(0.75)
                                },
                            })
                            .collect();
                        let w = &s.weather;
                        let night = ((1.0 - w.day) + 0.4 * w.dusk).clamp(0.0, 1.0);
                        let px = 2.0 * parts.fov_tan.unwrap_or(std::f64::consts::SQRT_2 / 4.0) / sw as f64;
                        crate::gpu::glow::push(&mut s.glow, &planes, &parts.eye.p, parts.time, night, px);
                    }
                    // a crashed aircraft burns
                    if let (Some(w), None) = (&game.world, &show) {
                        for p in &w.planes {
                            if let Some(k) = p.wreck {
                                let ground = if terrain {
                                    crate::sim::terrain::height(k.at.x, k.at.z)
                                } else {
                                    0.0
                                };
                                crate::gpu::explosion::push(
                                    &mut s.glow,
                                    &mut s.smoke,
                                    k.at.pt(),
                                    k.vel.pt(),
                                    ground,
                                    w.time - k.time,
                                    parts.eye.p,
                                );
                            }
                        }
                    }
                    s.frozen = (menu && show.is_none()).then(|| std::rc::Rc::new(()));
                    s.terrain = terrain;
                    s.trees = terrain && trees;
                    if terrain {
                        // clearer air: the mountains, not haze, make the horizon
                        s.fog_dist = 20000.0;
                    }
                    s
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
            }
        } else {
            self.scene = None;
            self.overlay_prev = None;
        }
        if !gpu && !reuse {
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
            if reuse {
                self.out.copy_from_slice(&self.menu_background);
            } else {
                self.post.apply(&mut self.out, sw, sh, &params);
                if menu {
                    self.menu_background.clone_from(&self.out);
                }
            }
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

        self.menu_cached = menu;
        if still_ui {
            self.overlay_dirty = Some([0; 4]);
            return &self.out;
        }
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
            let mut fonts = self.fonts.take().unwrap();
            let mut ui_state = std::mem::take(&mut self.ui);
            let was_options = self.shell.options.is_some();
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
            self.fonts = Some(fonts);
            self.ui = ui_state;
            if was_options && sh_state.options.is_none() {
                self.menu_cached = false;
            }
            self.shell = sh_state;
        }
        self.ui_still = gpu && (self.shell.menu_open || self.shell.options.is_some()) && self.toast.is_none();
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

    /// The mountains exist where they are drawn: with `sim_terrain`, the
    /// GPU renderer and the ground on.
    pub fn terrain_on(&self) -> bool {
        self.on("sim_terrain") && self.gpu_mode() && self.on("r_drawsky")
    }

    /// True when the GPU back end draws the 3D scene this frame.
    /// Hand over a detailed model (`assets/models/NAME.glb`; the web page
    /// fetches them).  It is imported when first needed.
    pub fn add_detail_model(&mut self, name: &str, bytes: Vec<u8>) {
        if let Some(i) = crate::assets::AIRCRAFT
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            self.detail_src.retain(|d| d.0 != i);
            self.detail.retain(|d| d.0 != i);
            self.detail_src.push((i, bytes));
        }
    }

    /// Detailed models stand in for the originals only with the GPU
    /// renderer; the software renderer (the parity reference) keeps the
    /// original models.  Models imported by `mdl_load` win.
    fn sync_detail(&mut self) {
        let want = self.gpu_mode() && self.on("r_detailmodels");
        if want && !self.detail_looked {
            self.detail_looked = true;
            #[cfg(not(target_arch = "wasm32"))]
            for (name, bytes) in model::detail_from_disk() {
                self.add_detail_model(&name, bytes);
            }
        }
        // Importing a model takes tens of milliseconds (more on the web),
        // so a model is imported only once an aircraft on show uses it.
        let mut fresh = false;
        if want && !self.detail_src.is_empty() {
            let mut used = vec![self.fb.current_aircraft()];
            used.extend(self.showroom_model());
            if let Some(w) = &self.game.world {
                used.extend(w.planes.iter().map(|p| p.model));
            }
            let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.detail_src)
                .into_iter()
                .partition(|d| used.contains(&d.0));
            self.detail_src = later;
            for (i, bytes) in now {
                fresh = true;
                let Some(orig) =
                    crate::impulse::srf::Srf::load_from_lines(&crate::assets::lines(crate::assets::AIRCRAFT[i].1))
                else {
                    continue;
                };
                match model::import(&bytes, &|_| None, Some(&orig)) {
                    Ok(m) => self.detail.push((i, std::rc::Rc::new(m.srf), std::rc::Rc::new(orig))),
                    Err(e) => {
                        let msg = format!("{}: detailed model: {e}", crate::assets::AIRCRAFT[i].0);
                        self.print(&msg, Tone::Warn);
                    }
                }
            }
        }
        if want == self.detail_on && !fresh {
            return;
        }
        self.detail_on = want;
        for (i, m, orig) in &self.detail {
            if !self.model_overrides.iter().any(|o| o.0 == *i) {
                self.fb.set_model(*i, if want { m } else { orig }.clone());
            }
        }
    }

    pub fn gpu_mode(&self) -> bool {
        self.gpu_available && self.get("r_renderer") as usize == 0
    }

    /// The graphics preset the current settings match (an index into
    /// [`GFX_PRESETS`]), or `None` for a custom mix.  `r_renderer` only
    /// counts where a GPU is available, and the software renderer's own
    /// settings not while the GPU one draws.
    pub fn gfx_preset(&self) -> Option<usize> {
        const SOFTWARE_ONLY: &[&str] = &["mat_resolution_scale", "mat_supersample", "mat_truecolor"];
        GFX_PRESETS.iter().position(|(_, vals)| {
            let gpu = self.gpu_available && vals.iter().any(|(n, v)| *n == "r_renderer" && *v == "gpu");
            vals.iter().all(|(name, v)| {
                if *name == "r_renderer" && !self.gpu_available {
                    return true;
                }
                if gpu && SOFTWARE_ONLY.contains(name) {
                    return true;
                }
                let Some(i) = self.cvar_index(name) else { return false };
                self.cvars[i].parse(v) == Some(self.cvars[i].value)
            })
        })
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
            // White liveries and runway paint occupy much more of a simulator
            // view than point highlights. Preserve the gradients on both.
            bloom: if !self.on("mat_bloom") { 0.0 } else { 0.12 },
            // (no depth of field from the cockpit: eyes refocus)
            dof_focus: if self.on("mat_dof") && self.focus > 0.0 && !self.game.view.is_some_and(|v| v.hide_target) {
                self.focus as f32
            } else {
                0.0
            },
            // Keep distant landmarks legible while hand-flying.
            dof_radius: if self.game.photo.is_none() { 1.25 } else { 9.0 } * self.get("mat_dof_aperture") as f32,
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
            shadows: self.on("r_shadows"),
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
mod tests;
