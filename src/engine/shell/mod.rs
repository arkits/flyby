//! Flight deck menu, settings, command console and instrument overlays.

mod hud;
mod options;

use super::cvar::{self, Binds, Cvar, Kind};
use super::Engine;
use crate::ui::theme::*;
use crate::ui::{id, Face, Rect, Rgba, Ui};
use hud::*;
use options::*;

/// Console commands and what they do (for `help` and completion).
pub const COMMANDS: &[(&str, &str)] = &[
    ("help", "List commands"),
    ("cvarlist [filter]", "List settings and their values"),
    ("<cvar> [value]", "Show or set a setting"),
    ("toggle <cvar> [a b]", "Flip a setting (or cycle between a and b)"),
    ("incrementvar <cvar> min max step", "Step a setting, wrapping around"),
    ("stepvar <cvar> delta", "Step a setting, clamped"),
    ("reset <cvar> / resetall", "Restore defaults"),
    ("bind <key> [command]", "Bind a key, or show its binding"),
    ("unbind <key> / unbindall", "Remove bindings"),
    ("binddefaults", "Restore the default key bindings"),
    ("key_listboundkeys", "List key bindings"),
    ("pause / unpause", "Freeze the simulation clock"),
    ("nextshow", "Next show / manoeuvre (free flight: respawn)"),
    ("sim_mode show|flight", "Solo and team displays, or fly yourself"),
    ("cam_mode <camera>", "tower, chase, cockpit, orbit, free, director"),
    ("photomode", "Pause and frame a shot (orbit camera, lens settings)"),
    ("smoke", "Smoke on / off (free flight)"),
    (
        "runway / respawn",
        "Start on the runway / back in the air (free flight)",
    ),
    (
        "sim_maneuvers / sim_maneuver <name>",
        "List / fly an air-show manoeuvre",
    ),
    ("sim_loadmaneuvers <file>", "Load more manoeuvres (desktop)"),
    (
        "mdl_load <file.glb> [aircraft]",
        "Fly a glTF model in place of an aircraft (desktop; drop it on the web page)",
    ),
    (
        "mdl_reset <aircraft|all> / mdl_list",
        "Restore / list the aircraft models",
    ),
    ("+pitchup, +rollleft, ...", "Held flight controls (bind keys to them)"),
    ("newflight [seed]", "Restart with a new random seed"),
    (
        "enhanced [0|1]",
        "2x supersampling + 32-bit colour + hi-res clock (toggle)",
    ),
    (
        "gfx_preset original|improved|toggle",
        "Graphics preset: the original look or the improved one",
    ),
    ("render_tiff", "Render the scene to a 640x480 TIFF (the T key)"),
    ("status", "Flight and renderer status"),
    ("gamemenu / options / resume", "Open or close the menus"),
    ("toggleconsole", "Open or close this console"),
    ("echo <text> / clear", "Print text / clear the console"),
    ("host_writeconfig", "Save the configuration now"),
    ("quit", "Exit (desktop only)"),
];

const COMMAND_NAMES: &[&str] = &[
    "help",
    "cvarlist",
    "toggle",
    "incrementvar",
    "stepvar",
    "reset",
    "resetall",
    "bind",
    "unbind",
    "unbindall",
    "binddefaults",
    "key_listboundkeys",
    "pause",
    "unpause",
    "nextshow",
    "newflight",
    "enhanced",
    "gfx_preset",
    "render_tiff",
    "screenshot",
    "status",
    "gamemenu",
    "options",
    "resume",
    "toggleconsole",
    "echo",
    "clear",
    "host_writeconfig",
    "quit",
    "photomode",
    "smoke",
    "respawn",
    "runway",
    "sim_maneuvers",
    "sim_maneuver",
    "sim_loadmaneuvers",
    "r_reload_shaders",
    "mdl_load",
    "mdl_reset",
    "mdl_list",
];

/// Human-readable name of a cvar (notifications).
pub fn cvar_label(name: &str) -> &'static str {
    match name {
        "mat_resolution_scale" => "Render resolution",
        "mat_filter" => "Upscale filter",
        "mat_supersample" => "Anti-aliasing",
        "r_renderer" => "Renderer",
        "mat_truecolor" => "32-bit colour",
        "host_hires_clock" => "High-resolution clock",
        "mat_brightness" => "Brightness",
        "mat_contrast" => "Contrast",
        "mat_colormode" => "Colour grading",
        "mat_vignette" => "Vignette",
        "mat_bloom" => "Bloom",
        "mat_dof" => "Depth of field",
        "mat_tonemap" => "Tone mapping",
        "mat_exposure" => "Exposure",
        "mat_dof_aperture" => "Aperture",
        "mat_dof_speed" => "Autofocus speed",
        "mat_chromatic" => "Chromatic aberration",
        "mat_scanlines" => "Scanlines",
        "fps_max" => "Frame rate limit",
        "r_drawsky" => "Sky and ground",
        "r_drawfield" => "Airfield",
        "r_drawgrid" | "sim_grid" => "Ground grid",
        "r_drawaircraft" => "Aircraft",
        "r_drawsmoke" => "Smoke",
        "r_drawvapor" => "Vapour trails",
        "smoke_style" => "Smoke style",
        "host_timescale" => "Simulation speed",
        "cl_showfps" => "FPS counter",
        "cl_showperf" => "Performance graph",
        "hud_telemetry" => "Telemetry HUD",
        "hud_hints" => "Key hints",
        "ui_scale" => "UI scale",
        "con_enable" => "Developer console",
        "sim_mode" => "Game mode",
        "sim_aircraft" => "Aircraft",
        "sim_formation" => "Formation",
        "cam_mode" => "Camera",
        "cam_fov" => "Field of view",
        "mat_dof_focus" => "Focus distance",
        "m_sensitivity" => "Camera sensitivity",
        "joy_deadzone" => "Stick dead zone",
        "joy_invert" => "Invert pitch",
        "hud_flight" => "Flight HUD",
        "snd_enable" => "Sound",
        "snd_volume" => "Volume",
        _ => "Setting",
    }
}

const RES_NAMES: &[&str] = &["100% (native)", "75%", "50%", "33%", "25%"];
const RENDERER_NAMES: &[&str] = &["GPU (depth buffer, MSAA, fog)", "Software (original)"];
const SS_NAMES: &[&str] = &["Off", "2x supersampling", "3x supersampling", "4x supersampling"];
const FILTER_NAMES: &[&str] = &["Nearest (sharp pixels)", "Bilinear (smooth)"];
const COLOR_NAMES: &[&str] = &["Normal", "Monochrome", "Sepia", "Night vision", "Amber CRT"];
const SMOKE_NAMES: &[&str] = &["Ribbon (as shipped)", "Solid", "Wire", "Trail"];
const FPS_NAMES: &[&str] = &["Off", "FPS", "FPS + frame times"];
const MODE_NAMES: &[&str] = &["Air show", "Free flight (you fly)"];
const CAM_NAMES: &[&str] = &["Tower", "Chase", "Cockpit", "Orbit", "Free camera", "Director"];
const FORMATION_NAMES: &[&str] = &["Solo", "Pair", "Vic of three", "Diamond", "Five-ship", "Six-ship"];
const PERF_NAMES: &[&str] = &["Off", "Compact", "Detailed"];
const FPSMAX_NAMES: &[&str] = &[
    "Unlimited (display rate)",
    "30 fps",
    "60 fps",
    "120 fps",
    "144 fps",
    "240 fps",
];
const FPSMAX_VALUES: &[f64] = &[0.0, 30.0, 60.0, 120.0, 144.0, 240.0];

/// A cvar value as the UI shows it.
pub fn cvar_pretty(c: &Cvar) -> String {
    let i = c.value as usize;
    let pick = |names: &[&str]| names.get(i).copied().unwrap_or("?").to_string();
    match c.name {
        "mat_resolution_scale" => pick(RES_NAMES),
        "mat_filter" => pick(FILTER_NAMES),
        "mat_supersample" => pick(SS_NAMES),
        "r_renderer" => pick(RENDERER_NAMES),
        "mat_colormode" => pick(COLOR_NAMES),
        "smoke_style" => pick(SMOKE_NAMES),
        "sim_mode" => pick(MODE_NAMES),
        "cam_mode" => pick(CAM_NAMES),
        "sim_formation" => pick(FORMATION_NAMES),
        "cam_fov" if c.value <= 0.0 => "Auto".to_string(),
        "mat_dof_focus" if c.value <= 0.0 => "Auto".to_string(),
        "cl_showfps" => pick(FPS_NAMES),
        "cl_showperf" => pick(PERF_NAMES),
        "host_timescale" => format!("{:.2}x", c.value),
        "ui_scale" => format!("{:.0}%", c.value * 100.0),
        _ => match c.kind {
            Kind::Bool => (if c.value != 0.0 { "On" } else { "Off" }).to_string(),
            _ => c.display(),
        },
    }
}

/* ------------------------------------------------------------------ */

pub struct Console {
    pub input: String,
    cursor: usize,
    history: Vec<String>,
    hist: Option<usize>,
    scroll: f32,
    rect: Option<Rect>,
    names: Vec<String>,
}

impl Console {
    fn new() -> Self {
        let mut names: Vec<String> = COMMAND_NAMES.iter().map(|s| s.to_string()).collect();
        names.extend(cvar::registry().iter().map(|c| c.name.to_string()));
        names.sort();
        Console {
            input: String::new(),
            cursor: 0,
            history: Vec::new(),
            hist: None,
            scroll: 0.0,
            rect: None,
            names,
        }
    }

    fn byte_at(&self, ci: usize) -> usize {
        self.input
            .char_indices()
            .nth(ci)
            .map(|(b, _)| b)
            .unwrap_or(self.input.len())
    }

    pub fn insert(&mut self, ch: char) {
        let b = self.byte_at(self.cursor);
        self.input.insert(b, ch);
        self.cursor += 1;
        self.hist = None;
    }

    fn set_input(&mut self, s: String) {
        self.cursor = s.chars().count();
        self.input = s;
    }

    fn completions(&self) -> Vec<&str> {
        let t = self.input.trim_start();
        if t.is_empty() || t.contains(' ') {
            return Vec::new();
        }
        let t = t.to_ascii_lowercase();
        self.names
            .iter()
            .filter(|n| n.starts_with(&t))
            .map(|s| s.as_str())
            .take(10)
            .collect()
    }

    /// Handle a key; returns a submitted line.
    pub fn key(&mut self, vk: u32) -> Option<String> {
        let n = self.input.chars().count();
        match vk {
            0x0D => {
                let line = std::mem::take(&mut self.input);
                self.cursor = 0;
                self.hist = None;
                self.scroll = 0.0;
                let line = line.trim().to_string();
                if line.is_empty() {
                    return None;
                }
                if self.history.last() != Some(&line) {
                    self.history.push(line.clone());
                }
                return Some(line);
            }
            0x08 => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    let b = self.byte_at(self.cursor);
                    self.input.remove(b);
                }
            }
            0x2E => {
                if self.cursor < n {
                    let b = self.byte_at(self.cursor);
                    self.input.remove(b);
                }
            }
            0x25 => self.cursor = self.cursor.saturating_sub(1),
            0x27 => self.cursor = (self.cursor + 1).min(n),
            0x24 => self.cursor = 0,
            0x23 => self.cursor = n,
            0x26 => {
                if !self.history.is_empty() {
                    let i = match self.hist {
                        None => self.history.len() - 1,
                        Some(i) => i.saturating_sub(1),
                    };
                    self.hist = Some(i);
                    self.set_input(self.history[i].clone());
                }
            }
            0x28 => {
                if let Some(i) = self.hist {
                    if i + 1 < self.history.len() {
                        self.hist = Some(i + 1);
                        self.set_input(self.history[i + 1].clone());
                    } else {
                        self.hist = None;
                        self.set_input(String::new());
                    }
                }
            }
            0x09 => {
                let c = self.completions();
                if c.len() == 1 {
                    let s = format!("{} ", c[0]);
                    self.set_input(s);
                } else if c.len() > 1 {
                    // longest common prefix
                    let mut p = c[0].to_string();
                    for s in &c[1..] {
                        while !s.starts_with(&p) {
                            p.pop();
                        }
                    }
                    if p.len() > self.input.trim().len() {
                        self.set_input(p);
                    }
                }
            }
            0x21 => self.scroll += 10.0,
            0x22 => self.scroll = (self.scroll - 10.0).max(0.0),
            _ => {}
        }
        None
    }
}

/* ------------------------------------------------------------------ */

pub struct OptionsDialog {
    rect: Option<Rect>,
    pub tab: usize,
    names: Vec<&'static str>,
    pending: Vec<f64>,
    original: Vec<f64>,
    binds: Binds,
    original_binds: Binds,
    selected: Option<usize>,
    capturing: bool,
    scroll: f32,
}

impl OptionsDialog {
    pub fn new(e: &Engine) -> Self {
        let pending: Vec<f64> = e.cvars.iter().map(|c| c.value).collect();
        OptionsDialog {
            rect: None,
            tab: 0,
            names: e.cvars.iter().map(|c| c.name).collect(),
            original: pending.clone(),
            pending,
            binds: e.binds.clone(),
            original_binds: e.binds.clone(),
            selected: None,
            capturing: false,
            scroll: 0.0,
        }
    }

    fn idx(&self, name: &str) -> usize {
        self.names.iter().position(|n| *n == name).expect("cvar")
    }

    fn get(&self, name: &str) -> f64 {
        self.pending[self.idx(name)]
    }

    fn set(&mut self, name: &str, v: f64) {
        let i = self.idx(name);
        self.pending[i] = v;
    }

    fn dirty(&self) -> bool {
        self.pending != self.original || self.binds.map != self.original_binds.map
    }

    fn apply_commands(&mut self, e: &Engine, cmds: &mut Vec<String>) {
        for (i, c) in e.cvars.iter().enumerate() {
            if self.pending[i] != c.value {
                let tmp = Cvar {
                    value: self.pending[i],
                    ..c.clone()
                };
                cmds.push(format!("{} \"{}\"", c.name, tmp.display()));
            }
        }
        if self.binds.map != e.binds.map {
            cmds.push("unbindall".to_string());
            for (k, c) in &self.binds.map {
                cmds.push(format!("bind \"{}\" \"{}\"", cvar::key_name(*k), c.replace('"', "'")));
            }
        }
        self.original = self.pending.clone();
        self.original_binds = self.binds.clone();
    }
}

/* ------------------------------------------------------------------ */

pub struct Shell {
    pub menu_open: bool,
    pub options: Option<OptionsDialog>,
    pub console_open: bool,
    pub console: Console,
    pub(super) started: bool,
    last_tab: usize,
    hints_from: Option<f64>,
    /// A line submitted with the console's Submit button.
    pub pending_submit: Option<String>,
    menu_focus: Option<usize>,
    menu_activate: Option<usize>,
    menu_len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuAction {
    Resume,
    AirShow,
    FreeFlight,
    Advance,
    NewFlight,
    Options,
    Console,
    Tiff,
    Quit,
}

impl Shell {
    pub fn new() -> Self {
        Shell {
            menu_open: false,
            options: None,
            console_open: false,
            console: Console::new(),
            started: false,
            last_tab: 0,
            hints_from: None,
            pending_submit: None,
            menu_focus: None,
            menu_activate: None,
            menu_len: 0,
        }
    }

    pub fn show_hints(&mut self, now: f64) {
        self.started = true;
        self.hints_from = Some(now);
    }

    /// Up / Down / Enter on the main menu (true if consumed).
    pub fn menu_key(&mut self, vk: u32) -> bool {
        if !self.menu_open || self.options.is_some() || self.menu_len == 0 {
            return false;
        }
        let n = self.menu_len;
        match vk {
            0x26 => self.menu_focus = Some(self.menu_focus.map_or(n - 1, |i| (i + n - 1) % n)),
            0x28 | 0x09 => self.menu_focus = Some(self.menu_focus.map_or(0, |i| (i + 1) % n)),
            0x0D | 0x20 => self.menu_activate = Some(self.menu_focus.unwrap_or(0)),
            _ => return false,
        }
        true
    }

    /// Key capture for the Keyboard tab; true if the key was consumed.
    pub fn capture_key(&mut self, vk: u32) -> bool {
        let Some(o) = &mut self.options else { return false };
        if !o.capturing {
            return false;
        }
        o.capturing = false;
        if vk == cvar::VK_ESCAPE {
            return true;
        }
        if let Some(row) = o.selected {
            let cmd = cvar::ACTIONS[row].1;
            for k in o.binds.keys_for(cmd) {
                o.binds.unbind(k);
            }
            o.binds.set(vk, cmd);
        }
        true
    }

    pub fn draw(&mut self, ui: &mut Ui, e: &Engine, now: f64, cmds: &mut Vec<String>) {
        let menu_t =
            ui.s.anim(id("menu-fade"), self.menu_open || self.options.is_some(), 6.0);

        // HUD (under the menus)
        let hud_t = 1.0 - menu_t;
        let photo = e.photo_mode();
        if hud_t > 0.0 && photo {
            ui.c.opacity = hud_t;
            self.draw_photo(ui, e, cmds);
            ui.c.opacity = 1.0;
        } else if hud_t > 0.0 {
            ui.c.opacity = hud_t;
            if e.game.flight.player && e.on("hud_flight") {
                draw_flight_hud(ui, e, now);
            }
            if e.on("hud_telemetry") {
                draw_telemetry(ui, e);
            }
            draw_toast(ui, e, now);
            if e.paused() {
                draw_paused(ui, now);
            }
            if e.on("hud_hints") {
                if let Some(t0) = self.hints_from {
                    let age = (now - t0) / 1000.0;
                    if age > 7.0 {
                        self.hints_from = None;
                    } else {
                        let a = ((7.0 - age) / 0.8).min(age / 0.3).clamp(0.0, 1.0) as f32;
                        ui.c.opacity = hud_t * a;
                        draw_hints(ui, e);
                    }
                }
            }
            ui.c.opacity = 1.0;
        }
        draw_fps(ui, e);
        if e.get("cl_showperf") > 0.0 {
            draw_perf(ui, e);
        }

        if menu_t > 0.0 && self.options.is_none() {
            ui.c.opacity = menu_t;
            self.draw_main_menu(ui, e, cmds);
            ui.c.opacity = 1.0;
        }
        if self.options.is_some() {
            self.draw_options(ui, e, cmds);
        }
        if self.console_open {
            self.draw_console(ui, e);
        }
    }

    fn draw_main_menu(&mut self, ui: &mut Ui, e: &Engine, cmds: &mut Vec<String>) {
        let (w, h) = ui.c.size();
        let x = 26.0;
        let panel = x * 2.0 + 264.0;
        ui.c.fill(Rect::new(0.0, 0.0, panel, h), INK.with_alpha(243));
        ui.c.vline(panel, 0.0, h, ORANGE);
        let top = (h * 0.15 - 54.0).clamp(22.0, 160.0);
        let status = if self.started { "PAUSED" } else { "STANDBY" };
        let title = Rect::new(x, top, 264.0, 28.0);
        ui.c.fill(title, ORANGE);
        ui.text_in(title, 7.0, "飛行制御装置", Face::Mincho, 17.0, INK);
        ui.stripes(Rect::new(x + 120.0, top + 4.0, 144.0, 20.0), INK);
        let lw = ui.c.text(x - 1.0, top + 23.0, "FLYBY", Face::Display, 108.0, OFF_WHITE);
        ui.c.text(x + lw + 7.0, top + 23.0, "02", Face::Display, 108.0, ORANGE);
        ui.c.hline(x, top + 146.0, 264.0, ORANGE);
        ui.c.text(x, top + 151.0, "FLIGHT SIMULATOR", Face::Bold, 16.0, ORANGE);
        let sw = ui.c.measure(status, Face::Mono, 15.0);
        ui.c.text(x + 264.0 - sw, top + 153.0, status, Face::Mono, 15.0, MINT);
        ui.c.fill(Rect::new(x + 251.0 - sw, top + 158.0, 7.0, 7.0), MINT);
        let mut y = top + 187.0;
        let step = ((h - y - 33.0) / 8.5).clamp(34.0, 42.0);
        let modal = self.options.is_none() && !self.console_open;
        let mode = e.sim_mode();
        let resume = match (self.started, mode) {
            (true, 0) => "RESUME SHOW",
            (true, _) => "RESUME FLIGHT",
            (false, 0) => "START AIR SHOW",
            _ => "START FLIGHT",
        };
        let mut items = vec![(MenuAction::Resume, resume)];
        if mode == 0 {
            items.push((MenuAction::FreeFlight, "FREE FLIGHT"));
        } else {
            items.push((MenuAction::AirShow, "AIR SHOW"));
        }
        items.push((MenuAction::Advance, if mode == 0 { "NEXT DISPLAY" } else { "RESPAWN" }));
        items.push((MenuAction::NewFlight, "NEW FLIGHT"));
        items.push((MenuAction::Options, "OPTIONS"));
        if e.on("con_enable") {
            items.push((MenuAction::Console, "DEVELOPER CONSOLE"));
        }
        items.push((MenuAction::Tiff, "RENDER TIFF SNAPSHOT"));
        if e.can_quit {
            items.push((MenuAction::Quit, "QUIT"));
        }
        self.menu_len = items.len();
        let activate = self.menu_activate.take();
        for (i, (action, label)) in items.into_iter().enumerate() {
            if action == MenuAction::Quit {
                y += step * 0.4;
            }
            let wid = id("mm").wrapping_add(action as u64);
            let focused = self.menu_focus.unwrap_or(0) == i;
            let (hover, clicked) = ui.menu_item(wid, x, y, label, i + 1, modal, focused);
            if hover {
                self.menu_focus = Some(i);
            }
            if clicked || (modal && activate == Some(i)) {
                match action {
                    MenuAction::Resume => {
                        self.started = true;
                        cmds.push("resume".into());
                        self.hints_from = Some(f64::MIN);
                    }
                    MenuAction::NewFlight => {
                        self.started = true;
                        cmds.push("newflight; resume".into());
                    }
                    MenuAction::Advance => {
                        self.started = true;
                        cmds.push("nextshow; resume".into());
                    }
                    MenuAction::AirShow | MenuAction::FreeFlight => {
                        self.started = true;
                        let m = if action == MenuAction::AirShow {
                            "show"
                        } else {
                            "flight"
                        };
                        cmds.push(format!("sim_mode {m}; resume"));
                        self.hints_from = Some(f64::MIN);
                    }
                    MenuAction::Options => cmds.push("options".into()),
                    MenuAction::Console => self.console_open = true,
                    MenuAction::Tiff => cmds.push("render_tiff".into()),
                    MenuAction::Quit => cmds.push("quit".into()),
                }
            }
            y += step;
        }

        self.draw_quick_settings(ui, e, x + 330.0, modal, cmds);

        // Flight identification and local clock stay clear of the aircraft.
        let t = e.telemetry();
        let r = Rect::new(w - 324.0, 24.0, 300.0, 85.0);
        ui.c.fill(r, INK.with_alpha(236));
        ui.c.outline(r, ORANGE);
        ui.c.text(r.x + 11.0, r.y + 6.0, "現在時刻", Face::Mincho, 15.0, ORANGE);
        ui.c.text(
            r.x + 10.0,
            r.y + 21.0,
            &e.environment.clock(),
            Face::Display,
            49.0,
            ORANGE,
        );
        ui.c.vline(r.x + 112.0, r.y + 9.0, 67.0, BEVEL_LIGHT);
        let weather = e.cvars[e.cvar_index("env_weather").unwrap()].display().to_uppercase();
        for (i, (label, value)) in [
            ("MODE", if mode == 0 { "AIR SHOW" } else { "FREE FLIGHT" }),
            ("UNIT", &t.aircraft),
            ("WX", &weather),
        ]
        .iter()
        .enumerate()
        {
            let row = r.y + 10.0 + 22.0 * i as f32;
            ui.c.text(r.x + 125.0, row, label, Face::Bold, 14.0, ORANGE);
            ui.c.text(r.x + 179.0, row, value, Face::Mono, 15.0, MINT);
        }
    }

    /// The quick settings panel in the main menu's bottom-right corner:
    /// sound on / off and the graphics preset, one click each.  Skipped when
    /// the window is too narrow to keep it clear of the menu (`min_x`).
    fn draw_quick_settings(&mut self, ui: &mut Ui, e: &Engine, min_x: f32, enabled: bool, cmds: &mut Vec<String>) {
        let (w, h) = ui.c.size();
        let (pw, ph) = (300.0, 124.0);
        let r = Rect::new((w - pw - 24.0).round(), (h - ph - 52.0).round(), pw, ph);
        if r.x < min_x || r.y < 8.0 {
            return;
        }
        ui.c.fill(r, INK.with_alpha(240));
        ui.c.outline(r, ORANGE);
        ui.c.text(r.x + 12.0, r.y + 6.0, "設定", Face::Mincho, 18.0, ORANGE);
        ui.c.text(r.x + 58.0, r.y + 8.0, "QUICK SETTINGS", Face::Bold, 17.0, ORANGE);
        ui.stripes(Rect::new(r.x + 180.0, r.y + 10.0, 110.0, 14.0), ORANGE);
        let lx = r.x + 14.0;
        let cx = r.x + 92.0;
        let cw = r.right() - 14.0 - cx;
        let mut y = r.y + 42.0;

        ui.text_in(
            Rect::new(lx, y, 70.0, 26.0),
            0.0,
            "Sound",
            Face::Regular,
            FONT_NORMAL,
            OFF_WHITE,
        );
        let snd = if e.on("snd_enable") { 0 } else { 1 };
        if let Some(i) = ui.segmented(
            id("qs-sound"),
            Rect::new(cx, y, cw, 26.0),
            &["On", "Off"],
            Some(snd),
            enabled,
        ) {
            if i != snd {
                cmds.push(format!("snd_enable {}", if i == 0 { 1 } else { 0 }));
            }
        }
        y += 36.0;

        ui.text_in(
            Rect::new(lx, y, 70.0, 26.0),
            0.0,
            "Graphics",
            Face::Regular,
            FONT_NORMAL,
            OFF_WHITE,
        );
        let preset = e.gfx_preset();
        if let Some(i) = ui.segmented(
            id("qs-gfx"),
            Rect::new(cx, y, cw, 26.0),
            &["Original", "Improved"],
            preset,
            enabled,
        ) {
            if Some(i) != preset {
                let name = crate::engine::GFX_PRESETS[i].0;
                cmds.push(format!("gfx_preset {name}"));
            }
        }
        y += 30.0;
        let note = match preset {
            None => "Custom mix (see Options)",
            Some(0) => "Software renderer, 16-bit, as shipped",
            Some(_) if e.gpu_available => "GPU: shadows, clouds, bloom, depth of field",
            Some(_) => "2x supersampling, 32-bit colour",
        };
        ui.text(lx, y, note, FONT_SMALL, DULL_WHITE);
    }

    fn draw_options(&mut self, ui: &mut Ui, e: &Engine, cmds: &mut Vec<String>) {
        let Some(mut o) = self.options.take() else { return };
        let (sw, sh) = ui.c.size();
        let mut r = o.rect.unwrap_or_else(|| {
            let (w, h) = (620.0_f32.min(sw - 16.0), 540.0_f32.min(sh - 16.0));
            Rect::new(((sw - w) / 2.0).round(), ((sh - h) / 2.0).round(), w, h)
        });
        let mut close = ui.frame(id("options"), &mut r, "Options");
        o.rect = Some(r);

        // page + tabs
        let tabs = ["Video", "Effects", "Simulation", "HUD", "Keyboard", "World"];
        let page = Rect::new(r.x + 12.0, r.y + 38.0 + 26.0, r.w - 24.0, r.h - 38.0 - 26.0 - 50.0);
        ui.c.fill(page, PAGE_BG);
        ui.c.bevel(page, BEVEL_LIGHT.with_alpha(140), BEVEL_DARK);
        ui.tabs(id("opt-tabs"), r.x + 14.0, r.y + 38.0, &tabs, &mut o.tab);
        self.last_tab = o.tab;

        let inner = page.inset(18.0);
        match o.tab {
            0 => page_video(ui, &mut o, e, inner),
            1 => page_effects(ui, &mut o, inner),
            2 => page_sim(ui, &mut o, e, inner, cmds),
            3 => page_hud(ui, &mut o, inner),
            5 => page_world(ui, &mut o, inner),
            _ => page_keyboard(ui, &mut o, page.inset(12.0)),
        }

        // OK / Cancel / Apply
        let bw = 80.0;
        let by = r.bottom() - 38.0;
        let mut bx = r.right() - 12.0 - bw;
        let dirty = o.dirty();
        if ui.button(id("opt-apply"), Rect::new(bx, by, bw, 26.0), "Apply", dirty) {
            o.apply_commands(e, cmds);
        }
        bx -= bw + 8.0;
        if ui.button(id("opt-cancel"), Rect::new(bx, by, bw, 26.0), "Cancel", true) {
            close = true;
        }
        bx -= bw + 8.0;
        if ui.button(id("opt-ok"), Rect::new(bx, by, bw, 26.0), "OK", true) {
            o.apply_commands(e, cmds);
            close = true;
        }
        if dirty {
            ui.text(
                r.x + 16.0,
                by + 6.0,
                "Changes take effect when applied.",
                FONT_SMALL,
                DULL_WHITE,
            );
        }
        if !close {
            self.options = Some(o);
        }
    }

    fn draw_console(&mut self, ui: &mut Ui, e: &Engine) {
        let (sw, sh) = ui.c.size();
        let mut r = self.console.rect.unwrap_or_else(|| {
            let w = (sw * 0.62).clamp(360.0, 760.0).min(sw - 16.0);
            let h = (sh * 0.62).clamp(240.0, 520.0).min(sh - 16.0);
            Rect::new(((sw - w) / 2.0).round(), (sh * 0.08).round(), w, h)
        });
        if ui.frame(id("console"), &mut r, "Console") {
            self.console_open = false;
        }
        self.console.rect = Some(r);

        let text_r = Rect::new(r.x + 12.0, r.y + 38.0, r.w - 24.0 - 16.0, r.h - 38.0 - 48.0);
        ui.c.fill(text_r, ENTRY_BG);
        ui.c.bevel(text_r, BEVEL_DARK, BEVEL_LIGHT.with_alpha(100));
        let lh = 15.0;
        let visible = ((text_r.h - 8.0) / lh).floor().max(1.0) as usize;
        let log = e.log();
        let total = log.len();
        let p = ui.s.ptr;
        if text_r.contains(p.pos) && p.wheel != 0.0 {
            self.console.scroll -= p.wheel * 3.0;
        }
        let max_scroll = total.saturating_sub(visible) as f32;
        self.console.scroll = self.console.scroll.clamp(0.0, max_scroll);
        // scroll bar (works in lines from the bottom)
        let sb = Rect::new(text_r.right() + 2.0, text_r.y, 14.0, text_r.h);
        let mut top = (max_scroll - self.console.scroll) * lh;
        ui.scrollbar(id("con-sb"), sb, total as f32 * lh, visible as f32 * lh, &mut top);
        self.console.scroll = (max_scroll - top / lh).round().clamp(0.0, max_scroll);

        let end = total - self.console.scroll as usize;
        let start = end.saturating_sub(visible);
        ui.c.set_clip(Some(text_r.inset(2.0)));
        let mut y = text_r.bottom() - 4.0 - (end - start) as f32 * lh;
        for (line, tone) in &log[start..end] {
            // Tab stops for columns (help, cvarlist, key lists).
            let mut x = text_r.x + 6.0;
            for (i, part) in line.split('\t').enumerate() {
                let stop = text_r.x + 6.0 + [0.0, 230.0, 330.0, 430.0][i.min(3)];
                x = x.max(stop);
                x += ui.text(x, y, part, 12.0, Engine::tone_color(*tone)) + 10.0;
            }
            y += lh;
        }
        ui.c.set_clip(None);

        // input line
        let ir = Rect::new(r.x + 12.0, r.bottom() - 38.0, r.w - 24.0 - 88.0, 24.0);
        ui.sunken(ir, ENTRY_BG);
        ui.c.set_clip(Some(ir.inset(2.0)));
        let tx = ir.x + 6.0;
        let ty = ir.y + (ir.h - ui.c.line_height(Face::Regular, 12.5)) / 2.0;
        ui.text(tx, ty, &self.console.input, 12.5, WHITE);
        if (ui.s.time * 2.0) as i64 % 2 == 0 {
            let before: String = self.console.input.chars().take(self.console.cursor).collect();
            let cx = tx + ui.c.measure(&before, Face::Regular, 12.5);
            ui.c.vline(cx, ir.y + 5.0, ir.h - 10.0, WHITE);
        }
        ui.c.set_clip(None);
        let submit = Rect::new(ir.right() + 8.0, ir.y, 80.0, 24.0);
        if ui.button(
            id("con-submit"),
            submit,
            "Submit",
            !self.console.input.trim().is_empty(),
        ) {
            // Simulate Enter through the normal path next frame.
            let line = std::mem::take(&mut self.console.input);
            self.console.cursor = 0;
            self.pending_submit = Some(line);
        }

        // completion list (Source shows it under the entry)
        let comps = self.console.completions();
        if !comps.is_empty() {
            let row = 17.0;
            let cw = 330.0_f32;
            let cr = Rect::new(ir.x, ir.bottom() + 2.0, cw, comps.len() as f32 * row + 6.0);
            ui.c.fill(cr, Rgba(46, 46, 46, 245));
            ui.c.outline(cr, Rgba(120, 120, 120, 255));
            for (i, n) in comps.iter().enumerate() {
                let yy = cr.y + 3.0 + i as f32 * row;
                ui.text(cr.x + 6.0, yy + 1.0, n, 12.0, OFF_WHITE);
                if let Some(c) = e.cvars.iter().find(|c| c.name == *n) {
                    ui.text(cr.x + 190.0, yy + 1.0, &c.display(), 12.0, CONSOLE_CVAR);
                }
            }
        }
    }
}

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}
