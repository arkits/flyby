//! The game shell drawn over the flight: the Half-Life 2 style main menu,
//! the VGUI options dialog (Video / Effects / Simulation / HUD / Keyboard),
//! the developer console and the HUD overlays (FPS counter, performance
//! graph, telemetry, notifications).

use super::cvar::{self, Binds, Cvar, Kind};
use super::Engine;
use crate::ui::theme::*;
use crate::ui::{id, Face, Rect, Rgba, Ui};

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
    (
        "sim_mode classic|airshow|flight",
        "The original show, an AI air show, or fly yourself",
    ),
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
    ("+pitchup, +rollleft, ...", "Held flight controls (bind keys to them)"),
    ("newflight [seed]", "Restart with a new random seed"),
    (
        "enhanced [0|1]",
        "2x supersampling + 32-bit colour + hi-res clock (toggle)",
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
        "r_drawgrid" => "Ground grid",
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
const MODE_NAMES: &[&str] = &[
    "Classic show (the original)",
    "Air show (AI display team)",
    "Free flight (you fly)",
];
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
    started: bool,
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
    Classic,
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

        if menu_t > 0.0 {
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
        // Darken the left of the screen so the menu reads over the flight.
        ui.c.gradient_h(Rect::new(0.0, 0.0, w * 0.62, h), Rgba(0, 0, 0, 190), Rgba(0, 0, 0, 0));
        ui.c.gradient_v(
            Rect::new(0.0, h * 0.7, w, h * 0.3),
            Rgba(0, 0, 0, 0),
            Rgba(0, 0, 0, 110),
        );

        let x = (w * 0.075).max(28.0);
        let mut y = (h * 0.24).max(30.0);
        // Logo
        let big = (h * 0.11).clamp(40.0, 76.0);
        let lw =
            ui.c.text_glow(x, y, "FLYBY", Face::Bold, big, WHITE, Rgba(255, 255, 255, 26));
        ui.c.text(x + lw + 4.0, y - big * 0.04, "2", Face::Bold, big * 0.52, ORANGE);
        y += ui.c.line_height(Face::Bold, big);

        // Menu entries
        let mut y = (h * 0.52).max(y + 50.0);
        let step = 36.0;
        let size = FONT_MENU;
        let modal = self.options.is_none() && !self.console_open;
        let resume = if self.started { "RESUME FLIGHT" } else { "START FLIGHT" };
        let mut items: Vec<(MenuAction, &str)> = vec![(MenuAction::Resume, resume)];
        let mode = e.sim_mode();
        for (m, action, label) in [
            (1, MenuAction::AirShow, "AIR SHOW"),
            (2, MenuAction::FreeFlight, "FREE FLIGHT"),
            (0, MenuAction::Classic, "CLASSIC SHOW"),
        ] {
            if m != mode {
                items.push((action, label));
            }
        }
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
            let focused = self.menu_focus == Some(i);
            let (hover, clicked) = ui.menu_item(wid, x, y, label, size, modal, focused);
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
                    MenuAction::AirShow | MenuAction::FreeFlight | MenuAction::Classic => {
                        self.started = true;
                        let m = match action {
                            MenuAction::AirShow => "airshow",
                            MenuAction::FreeFlight => "flight",
                            _ => "classic",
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

        // Footer
        let t = e.telemetry();
        let mode = MODE_NAMES
            .get(e.sim_mode())
            .copied()
            .unwrap_or("")
            .split(" (")
            .next()
            .unwrap_or("");
        let foot = format!("{mode}   ·   seed {}   ·   {}   ·   {}", e.seed, t.aircraft, t.maneuver);
        let fw = ui.c.measure(&foot, Face::Regular, FONT_SMALL);
        ui.text(w - fw - 16.0, h - 24.0, &foot, FONT_SMALL, Rgba(200, 200, 200, 140));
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
        let tabs = ["Video", "Effects", "Simulation", "HUD", "Keyboard"];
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
        ui.c.fill(text_r, Rgba(26, 26, 26, 235));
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

/* ------------------------------------------------------------------ */
/* options pages                                                       */

fn row_label(ui: &mut Ui, x: f32, y: f32, t: &str) {
    let lh = ui.c.line_height(Face::Regular, FONT_NORMAL);
    ui.text(x, y + (24.0 - lh) / 2.0, t, FONT_NORMAL, OFF_WHITE);
}

fn combo_row(ui: &mut Ui, o: &mut OptionsDialog, r: Rect, y: f32, label: &str, name: &'static str, items: &[&str]) {
    row_label(ui, r.x, y, label);
    let mut sel = o.get(name) as usize;
    if ui.combo(
        id(name),
        Rect::new(r.x + 190.0, y, (r.w - 190.0).min(280.0), 24.0),
        items,
        &mut sel,
    ) {
        o.set(name, sel as f64);
    }
}

fn mapped_combo_row(
    ui: &mut Ui,
    o: &mut OptionsDialog,
    r: Rect,
    y: f32,
    label: &str,
    name: &'static str,
    items: &[&str],
    values: &[f64],
) {
    row_label(ui, r.x, y, label);
    let v = o.get(name);
    let mut sel = values
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - v).abs().partial_cmp(&(b.1 - v).abs()).unwrap())
        .map(|(i, _)| i)
        .unwrap_or(0);
    if ui.combo(
        id(name),
        Rect::new(r.x + 190.0, y, (r.w - 190.0).min(280.0), 24.0),
        items,
        &mut sel,
    ) {
        o.set(name, values[sel]);
    }
}

fn slider_row(
    ui: &mut Ui,
    o: &mut OptionsDialog,
    r: Rect,
    y: f32,
    label: &str,
    name: &'static str,
    lo: f64,
    hi: f64,
    step: f64,
    fmt: &dyn Fn(f64) -> String,
) {
    row_label(ui, r.x, y, label);
    let mut v = o.get(name);
    let sw = (r.w - 190.0 - 64.0).min(240.0);
    if ui.slider(
        id(name),
        Rect::new(r.x + 190.0, y + 2.0, sw, 22.0),
        lo,
        hi,
        step,
        &mut v,
    ) {
        o.set(name, v);
    }
    ui.text(r.x + 190.0 + sw + 12.0, y + 4.0, &fmt(v), FONT_NORMAL, WHITE);
}

fn check_row(ui: &mut Ui, o: &mut OptionsDialog, x: f32, y: f32, label: &str, name: &'static str) {
    let mut b = o.get(name) != 0.0;
    if ui.checkbox(id(name), x, y, label, &mut b) {
        o.set(name, if b { 1.0 } else { 0.0 });
    }
}

/// An etched group box with a title.
fn group(ui: &mut Ui, r: Rect, title: &str) {
    let tw = ui.c.measure(title, Face::Regular, FONT_NORMAL);
    let light = BEVEL_LIGHT.with_alpha(90);
    let dark = BEVEL_DARK.with_alpha(200);
    let ty = r.y + 7.0;
    for (c, d) in [(dark, 0.0), (light, 1.0)] {
        ui.c.hline(r.x + d, ty + d, 8.0, c);
        ui.c.hline(r.x + 14.0 + tw + d, ty + d, r.w - 14.0 - tw, c);
        ui.c.vline(r.x + d, ty + d, r.h - 7.0, c);
        ui.c.vline(r.right() - 1.0 + d, ty + d, r.h - 7.0, c);
        ui.c.hline(r.x + d, r.bottom() - 1.0 + d, r.w, c);
    }
    ui.text(r.x + 11.0, r.y, title, FONT_NORMAL, WHITE);
}

fn hint(ui: &mut Ui, r: Rect, text: &str) {
    ui.text(r.x, r.bottom() - 14.0, text, FONT_SMALL, DULL_WHITE);
}

fn page_video(ui: &mut Ui, o: &mut OptionsDialog, e: &Engine, r: Rect) {
    let mut y = r.y;
    let sp = 34.0;
    if e.gpu_available {
        combo_row(ui, o, r, y, "Renderer", "r_renderer", RENDERER_NAMES);
        y += sp;
    }
    combo_row(ui, o, r, y, "Render resolution", "mat_resolution_scale", RES_NAMES);
    let (rw, rh) = e.render_size_for(o.get("mat_resolution_scale") as usize);
    let cx = r.x + 190.0 + (r.w - 190.0).min(280.0) + 10.0;
    let readout = cx + 60.0 < r.right();
    if readout {
        ui.text(cx, y + 5.0, &format!("{rw}×{rh}"), FONT_SMALL, DULL_WHITE);
    }
    y += sp;
    combo_row(ui, o, r, y, "Anti-aliasing", "mat_supersample", SS_NAMES);
    let k = o.get("mat_supersample") as usize + 1;
    if readout && k > 1 {
        ui.text(cx, y + 5.0, &format!("{}×{}", rw * k, rh * k), FONT_SMALL, DULL_WHITE);
    }
    y += sp;
    combo_row(ui, o, r, y, "Upscale filter", "mat_filter", FILTER_NAMES);
    y += sp;
    mapped_combo_row(ui, o, r, y, "Frame rate limit", "fps_max", FPSMAX_NAMES, FPSMAX_VALUES);
    y += sp + 2.0;
    check_row(
        ui,
        o,
        r.x,
        y,
        "32-bit colour (the original uses 16-bit)",
        "mat_truecolor",
    );
    y += 32.0;
    slider_row(ui, o, r, y, "Brightness", "mat_brightness", 0.5, 2.0, 0.05, &|v| {
        format!("{v:.2}")
    });
    y += sp;
    slider_row(ui, o, r, y, "Contrast", "mat_contrast", 0.5, 1.5, 0.05, &|v| {
        format!("{v:.2}")
    });
    let gpu = e.gpu_available && o.get("r_renderer") == 0.0;
    hint(
        ui,
        r,
        if gpu {
            "GPU: 4x MSAA. Resolution, supersampling and 32-bit colour apply to the software renderer."
        } else {
            "Supersampling renders the 3D view at a higher resolution and averages it down."
        },
    );
}

fn page_effects(ui: &mut Ui, o: &mut OptionsDialog, r: Rect) {
    let g1 = Rect::new(r.x, r.y, r.w, 100.0);
    group(ui, g1, "Post-processing");
    let ir = Rect::new(g1.x + 16.0, g1.y + 24.0, g1.w - 32.0, g1.h);
    combo_row(ui, o, ir, ir.y, "Colour grading", "mat_colormode", COLOR_NAMES);
    check_row(ui, o, ir.x, ir.y + 40.0, "Vignette", "mat_vignette");
    check_row(ui, o, ir.x + 190.0, ir.y + 40.0, "CRT scanlines", "mat_scanlines");
    check_row(ui, o, ir.x + 380.0, ir.y + 40.0, "Bloom (GPU)", "mat_bloom");

    let gl = Rect::new(r.x, g1.bottom() + 10.0, r.w, 176.0);
    group(ui, gl, "Camera (GPU)");
    let il = Rect::new(gl.x + 16.0, gl.y + 24.0, gl.w - 32.0, gl.h);
    check_row(ui, o, il.x, il.y, "Depth of field (autofocus)", "mat_dof");
    check_row(ui, o, il.x + 270.0, il.y, "Chromatic aberration", "mat_chromatic");
    check_row(
        ui,
        o,
        il.x,
        il.y + 62.0,
        "Filmic tone mapping (HDR lighting, ACES)",
        "mat_tonemap",
    );
    slider_row(
        ui,
        o,
        il,
        il.y + 90.0,
        "Exposure",
        "mat_exposure",
        0.25,
        4.0,
        0.05,
        &|v| format!("{:+.1} EV", libm::log2(v)),
    );
    slider_row(
        ui,
        o,
        il,
        il.y + 120.0,
        "Motion blur",
        "mat_motionblur",
        0.0,
        1.0,
        0.05,
        &|v| {
            if v <= 0.0 {
                "Off".into()
            } else {
                format!("{:.0}\u{b0} shutter", v * 360.0)
            }
        },
    );
    slider_row(
        ui,
        o,
        il,
        il.y + 28.0,
        "Aperture",
        "mat_dof_aperture",
        0.2,
        4.0,
        0.1,
        &|v| format!("f/{:.1}", 5.6 / v),
    );

    let g2 = Rect::new(r.x, gl.bottom() + 10.0, r.w, 92.0);
    group(ui, g2, "World detail");
    let (x0, y0) = (g2.x + 16.0, g2.y + 26.0);
    let col = ((g2.w - 32.0) / 4.0).floor();
    check_row(ui, o, x0, y0, "Sky and ground", "r_drawsky");
    check_row(ui, o, x0 + col, y0, "Airfield", "r_drawfield");
    check_row(ui, o, x0 + 2.0 * col, y0, "Ground grid", "r_drawgrid");
    check_row(ui, o, x0 + 3.0 * col, y0, "Aircraft", "r_drawaircraft");
    let iw = Rect::new(g2.x + 16.0, g2.y, g2.w - 32.0, g2.h);
    slider_row(ui, o, iw, y0 + 30.0, "Clouds (GPU)", "r_clouds", 0.0, 1.0, 0.05, &|v| {
        if v <= 0.0 {
            "Clear".into()
        } else {
            format!("{:.0}%", v * 100.0)
        }
    });
}

fn page_sim(ui: &mut Ui, o: &mut OptionsDialog, e: &Engine, r: Rect, cmds: &mut Vec<String>) {
    let g0 = Rect::new(r.x, r.y, r.w, 172.0);
    group(ui, g0, "Game");
    let ir = Rect::new(g0.x + 16.0, g0.y + 24.0, g0.w - 32.0, g0.h);
    combo_row(ui, o, ir, ir.y, "Mode", "sim_mode", MODE_NAMES);
    let aircraft: Vec<&str> = crate::engine::game::AIRCRAFT_CHOICES
        .iter()
        .map(|n| if *n == "random" { "Random" } else { n })
        .collect();
    combo_row(ui, o, ir, ir.y + 36.0, "Aircraft", "sim_aircraft", &aircraft);
    combo_row(
        ui,
        o,
        ir,
        ir.y + 72.0,
        "Air-show formation",
        "sim_formation",
        FORMATION_NAMES,
    );
    combo_row(ui, o, ir, ir.y + 108.0, "Camera", "cam_mode", CAM_NAMES);

    let g1 = Rect::new(r.x, g0.bottom() + 14.0, r.w, 96.0);
    group(ui, g1, "Smoke");
    let ir = Rect::new(g1.x + 16.0, g1.y + 24.0, g1.w - 32.0, g1.h);
    combo_row(ui, o, ir, ir.y, "Smoke style", "smoke_style", SMOKE_NAMES);
    check_row(ui, o, ir.x, ir.y + 38.0, "Smoke trail", "r_drawsmoke");
    check_row(ui, o, ir.x + 190.0, ir.y + 38.0, "Wing-tip vapour", "r_drawvapor");

    let mut y = g1.bottom() + 16.0;
    slider_row(
        ui,
        o,
        r,
        y,
        "Simulation speed",
        "host_timescale",
        0.25,
        4.0,
        0.25,
        &|v| format!("{v:.2}x"),
    );
    y += 32.0;
    check_row(
        ui,
        o,
        r.x,
        y,
        "High-resolution clock (classic show: smoother motion)",
        "host_hires_clock",
    );
    y += 34.0;
    let t = e.telemetry();
    ui.text(
        r.x,
        y,
        &format!(
            "Seed {}   ·   {}   ·   {}   ·   {:.1} s",
            e.seed, t.aircraft, t.maneuver, t.show_time
        ),
        FONT_NORMAL,
        OFF_WHITE,
    );
    let by = y + 22.0;
    let mut bx = r.x;
    let next = match e.sim_mode() {
        1 => "Next manoeuvre",
        2 => "Respawn",
        _ => "Next show",
    };
    if ui.button(id("sim-next"), Rect::new(bx, by, 128.0, 26.0), next, true) {
        cmds.push("nextshow".into());
    }
    bx += 136.0;
    if ui.button(id("sim-new"), Rect::new(bx, by, 110.0, 26.0), "New flight", true) {
        cmds.push("newflight".into());
    }
    bx += 118.0;
    let pl = if e.paused() { "Resume" } else { "Pause" };
    if ui.button(id("sim-pause"), Rect::new(bx, by, 96.0, 26.0), pl, true) {
        cmds.push("pause".into());
    }
    bx += 104.0;
    if e.sim_mode() == 2 && ui.button(id("sim-runway"), Rect::new(bx, by, 110.0, 26.0), "Runway start", true) {
        cmds.push("runway".into());
    }
}

fn page_hud(ui: &mut Ui, o: &mut OptionsDialog, r: Rect) {
    let mut y = r.y;
    combo_row(ui, o, r, y, "FPS counter", "cl_showfps", FPS_NAMES);
    y += 36.0;
    combo_row(ui, o, r, y, "Performance graph", "cl_showperf", PERF_NAMES);
    y += 36.0;
    slider_row(ui, o, r, y, "UI scale", "ui_scale", 0.5, 2.0, 0.05, &|v| {
        format!("{:.0}%", v * 100.0)
    });
    y += 46.0;
    let col = r.x + (r.w * 0.5).round();
    check_row(ui, o, r.x, y, "Flight telemetry HUD", "hud_telemetry");
    check_row(ui, o, col, y, "Show key hints", "hud_hints");
    y += 30.0;
    check_row(ui, o, r.x, y, "Developer console (~)", "con_enable");
    check_row(ui, o, col, y, "Flight HUD when you fly", "hud_flight");

    let g = Rect::new(r.x, y + 40.0, r.w, 110.0);
    group(ui, g, "Mouse and gamepad");
    let ir = Rect::new(g.x + 16.0, g.y + 24.0, g.w - 32.0, g.h);
    slider_row(
        ui,
        o,
        ir,
        ir.y,
        "Camera sensitivity",
        "m_sensitivity",
        0.1,
        5.0,
        0.1,
        &|v| format!("{v:.1}"),
    );
    slider_row(
        ui,
        o,
        ir,
        ir.y + 32.0,
        "Stick dead zone",
        "joy_deadzone",
        0.0,
        0.5,
        0.01,
        &|v| format!("{:.0}%", v * 100.0),
    );
    check_row(ui, o, ir.x, ir.y + 66.0, "Invert gamepad pitch", "joy_invert");

    let g = Rect::new(r.x, g.bottom() + 6.0, r.w, 76.0);
    group(ui, g, "Sound");
    let ir = Rect::new(g.x + 16.0, g.y + 24.0, g.w - 32.0, g.h);
    check_row(ui, o, ir.x, ir.y, "Engine and wind sound", "snd_enable");
    slider_row(ui, o, ir, ir.y + 28.0, "Volume", "snd_volume", 0.0, 1.0, 0.05, &|v| {
        format!("{:.0}%", v * 100.0)
    });
}

fn page_keyboard(ui: &mut Ui, o: &mut OptionsDialog, r: Rect) {
    let list = Rect::new(r.x, r.y, r.w - 16.0, r.h - 40.0);
    ui.sunken(list, Rgba(34, 34, 34, 255));
    let head = Rect::new(list.x + 1.0, list.y + 1.0, list.w - 2.0, 22.0);
    ui.c.fill(head, Rgba(70, 70, 70, 255));
    ui.c.bevel(head, BEVEL_LIGHT.with_alpha(100), BEVEL_DARK);
    let kx = (list.w * 0.62).round();
    ui.text(head.x + 7.0, head.y + 4.0, "Action", FONT_NORMAL, WHITE);
    ui.c.vline(head.x + kx - 1.0, head.y + 3.0, 16.0, BEVEL_DARK);
    ui.text(head.x + kx + 6.0, head.y + 4.0, "Key", FONT_NORMAL, WHITE);

    let body = Rect::new(list.x + 1.0, head.bottom(), list.w - 2.0, list.h - 24.0);
    let row_h = 21.0;
    let content = cvar::ACTIONS.len() as f32 * row_h;
    let p = ui.s.ptr;
    if body.contains(p.pos) && p.wheel != 0.0 {
        o.scroll += p.wheel * row_h * 2.0;
    }
    let sb = Rect::new(list.right() + 2.0, list.y, 14.0, list.h);
    ui.scrollbar(id("kb-sb"), sb, content, body.h, &mut o.scroll);

    ui.c.set_clip(Some(body));
    for (i, (label, cmd, _)) in cvar::ACTIONS.iter().enumerate() {
        let y = body.y + i as f32 * row_h - o.scroll;
        if y + row_h < body.y || y > body.bottom() {
            continue;
        }
        let rr = Rect::new(body.x, y, body.w, row_h);
        let keys = o.binds.keys_for(cmd);
        let sel = o.selected == Some(i);
        let key_text = if sel && o.capturing {
            "< press a key >".to_string()
        } else if keys.is_empty() {
            String::new()
        } else {
            keys.iter().map(|k| cvar::key_name(*k)).collect::<Vec<_>>().join(", ")
        };
        let (clicked, dbl) = ui.row(id(cmd), rr, body, &[(0.0, label), (kx, &key_text)], sel);
        if clicked {
            o.selected = Some(i);
            o.capturing = dbl;
        }
    }
    ui.c.set_clip(None);

    let by = r.bottom() - 30.0;
    let has = o.selected.is_some();
    if ui.button(id("kb-edit"), Rect::new(r.x, by, 96.0, 26.0), "Edit Key", has) {
        o.capturing = true;
    }
    if ui.button(id("kb-clear"), Rect::new(r.x + 104.0, by, 96.0, 26.0), "Clear Key", has) {
        if let Some(i) = o.selected {
            for k in o.binds.keys_for(cvar::ACTIONS[i].1) {
                o.binds.unbind(k);
            }
        }
    }
    if ui.button(
        id("kb-def"),
        Rect::new(r.right() - 16.0 - 110.0, by, 110.0, 26.0),
        "Use Defaults",
        true,
    ) {
        o.binds = Binds::defaults();
    }
}

/* ------------------------------------------------------------------ */
/* HUD                                                                 */

/// An HL2-style HUD panel: label in small caps, value large with glow.
fn hud_box(ui: &mut Ui, x: f32, y: f32, label: &str, value: &str, min_w: f32) -> f32 {
    let vs = 30.0;
    let lw = ui.c.measure(label, Face::Bold, 9.5);
    let vw = ui.c.measure(value, Face::Bold, vs);
    let w = (lw + vw + 34.0).max(min_w);
    let h = 50.0;
    ui.c.fill_round(Rect::new(x, y, w, h), 7.0, HUD_BG);
    ui.c.text(x + 12.0, y + h - 20.0, label, Face::Bold, 9.5, HUD_YELLOW_DIM);
    ui.c.text_glow(x + w - vw - 12.0, y + 6.0, value, Face::Bold, vs, HUD_YELLOW, HUD_GLOW);
    w
}

fn draw_telemetry(ui: &mut Ui, e: &Engine) {
    let (w, h) = ui.c.size();
    let t = e.telemetry();
    let y = h - 50.0 - 18.0;
    let mut x = 18.0;
    x += hud_box(ui, x, y, "ALT", &format!("{:.0}", t.position.y), 118.0) + 14.0;
    x += hud_box(ui, x, y, "HDG", &format!("{:03.0}", t.heading.round() % 360.0), 118.0) + 14.0;
    hud_box(ui, x, y, "RANGE", &format!("{:.0}", t.range), 130.0);

    // aircraft panel (bottom right, like the ammo counter)
    let name = t.aircraft.clone();
    let vw = ui.c.measure(&name, Face::Bold, 26.0);
    let sub = format!("{}  ·  {:.1}s", t.maneuver.to_uppercase(), t.show_time);
    let sw = ui.c.measure(&sub, Face::Bold, 9.5);
    let bw = vw.max(sw) + 28.0;
    let bx = w - bw - 18.0;
    ui.c.fill_round(Rect::new(bx, y, bw, 50.0), 7.0, HUD_BG);
    ui.c.text_glow(bx + 14.0, y + 5.0, &name, Face::Bold, 26.0, HUD_YELLOW, HUD_GLOW);
    ui.c.text(bx + 14.0, y + 34.0, &sub, Face::Bold, 9.5, HUD_YELLOW_DIM);

    // attitude strip above the right panel
    let s = format!("PITCH {:+.0}°   BANK {:+.0}°", t.pitch, t.bank);
    let aw = ui.c.measure(&s, Face::Bold, 9.5);
    ui.c.fill_round(Rect::new(w - aw - 18.0 - 24.0, y - 28.0, aw + 24.0, 20.0), 5.0, HUD_BG);
    ui.c.text(w - aw - 18.0 - 12.0, y - 24.0, &s, Face::Bold, 9.5, HUD_YELLOW_DIM);
}

/// Project a world direction into UI coordinates (None if behind).
fn project_dir(ui: &Ui, v: &crate::sim::camera::View, d: crate::sim::math::V3) -> Option<(f32, f32)> {
    let (w, h) = ui.c.size();
    let l = v.att.to_body(d);
    if l.z <= 0.05 {
        return None;
    }
    let mag = (w as f64 / 2.0) / libm::tan((v.fov * 0.5).to_radians());
    Some((
        (w as f64 / 2.0 + l.x / l.z * mag) as f32,
        (h as f64 / 2.0 - l.y / l.z * mag) as f32,
    ))
}

/// The flight HUD: pitch ladder and flight-path marker (cockpit and chase
/// views), airspeed, altitude, heading, throttle, g and warnings.
fn draw_flight_hud(ui: &mut Ui, e: &Engine, now: f64) {
    use crate::sim::math::v3;
    let f = e.game.flight;
    let (w, h) = ui.c.size();
    let green = HUD_YELLOW;
    let dim = HUD_YELLOW_DIM;
    let cam = e.get("cam_mode") as usize;
    if let (Some(v), true) = (e.game.view, cam == 1 || cam == 2) {
        // pitch ladder around the nose
        let hd = f.heading.to_radians();
        let right = v3(libm::cos(hd), 0.0, -libm::sin(hd));
        let c = (w / 2.0, h / 2.0);
        let clip = Rect::new(c.0 - w * 0.22, c.1 - h * 0.3, w * 0.44, h * 0.6);
        ui.c.set_clip(Some(clip));
        let mut p = -90i32;
        while p <= 90 {
            if (p as f64 - f.pitch).abs() < 30.0 {
                let pr = (p as f64).to_radians();
                let d = v3(
                    libm::sin(hd) * libm::cos(pr),
                    libm::sin(pr),
                    libm::cos(hd) * libm::cos(pr),
                );
                let half = if p == 0 { 0.16 } else { 0.07 };
                let gap = if p == 0 { 0.0 } else { 0.025 };
                for side in [-1.0, 1.0] {
                    let a = project_dir(ui, &v, d + right * (side * gap));
                    let b = project_dir(ui, &v, d + right * (side * half));
                    if let (Some(a), Some(b)) = (a, b) {
                        ui.c.line(a, b, 1.6, if p < 0 { dim } else { green });
                        if p != 0 && side > 0.0 {
                            ui.c.text(b.0 + 4.0, b.1 - 6.0, &format!("{}", p.abs()), Face::Bold, 9.5, dim);
                        }
                    }
                }
            }
            p += 10;
        }
        ui.c.set_clip(None);
        // flight-path marker
        if let Some((x, y)) = project_dir(ui, &v, f.vel_dir) {
            let r = 6.0;
            let n = 14;
            for i in 0..n {
                let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
                let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
                ui.c.line(
                    (x + r * a0.cos(), y + r * a0.sin()),
                    (x + r * a1.cos(), y + r * a1.sin()),
                    1.6,
                    green,
                );
            }
            ui.c.line((x - r - 9.0, y), (x - r, y), 1.6, green);
            ui.c.line((x + r, y), (x + r + 9.0, y), 1.6, green);
            ui.c.line((x, y - r), (x, y - r - 6.0), 1.6, green);
        }
        // boresight
        if let Some((x, y)) = project_dir(ui, &v, f.nose.f) {
            ui.c.line((x - 12.0, y), (x - 5.0, y + 5.0), 1.4, dim);
            ui.c.line((x - 5.0, y + 5.0), (x, y), 1.4, dim);
            ui.c.line((x, y), (x + 5.0, y + 5.0), 1.4, dim);
            ui.c.line((x + 5.0, y + 5.0), (x + 12.0, y), 1.4, dim);
        }
    }
    // airspeed (left) and altitude (right)
    let y = h / 2.0 - 25.0;
    hud_box(ui, 18.0, y, "KM/H", &format!("{:.0}", f.speed * 3.6), 120.0);
    let alt = format!("{:.0}", f.alt.max(0.0));
    let aw = ui.c.measure(&alt, Face::Bold, 30.0).max(60.0) + 60.0;
    hud_box(ui, w - aw - 18.0, y, "ALT M", &alt, aw);
    ui.c.text(
        w - aw - 18.0 + 12.0,
        y + 54.0,
        &format!("VS {:+.0} m/s", f.climb),
        Face::Bold,
        9.5,
        dim,
    );
    // heading (top)
    let hdg = format!("{:03.0}", f.heading.round() % 360.0);
    let hw = ui.c.measure(&hdg, Face::Bold, 22.0) + 24.0;
    ui.c.fill_round(Rect::new((w - hw) / 2.0, 14.0, hw, 34.0), 6.0, HUD_BG);
    ui.c.text_glow((w - hw) / 2.0 + 12.0, 18.0, &hdg, Face::Bold, 22.0, green, HUD_GLOW);
    // throttle, g, angle of attack (bottom left)
    let by = h - 50.0 - 18.0 - if e.on("hud_telemetry") { 64.0 } else { 0.0 };
    let mut x = 18.0;
    x += hud_box(ui, x, by, "THR", &format!("{:.0}%", f.throttle * 100.0), 104.0) + 12.0;
    x += hud_box(ui, x, by, "G", &format!("{:.1}", f.nz), 90.0) + 12.0;
    hud_box(ui, x, by, "AOA", &format!("{:.0}", f.alpha.to_degrees()), 96.0);
    // warnings
    let blink = (now / 300.0) as i64 % 2 == 0;
    let mut warn = Vec::new();
    if f.stalled {
        warn.push("STALL");
    }
    let impact = if f.climb < -1.0 { f.alt / -f.climb } else { f64::MAX };
    if !f.on_ground && (impact < 6.0 || (f.alt < 60.0 && f.climb < -5.0)) {
        warn.push("PULL UP");
    }
    for (i, t) in warn.iter().enumerate() {
        if blink {
            let tw = ui.c.measure(t, Face::Bold, 26.0);
            ui.c.text_glow(
                (w - tw) / 2.0,
                h * 0.64 + i as f32 * 34.0,
                t,
                Face::Bold,
                26.0,
                HUD_RED,
                Rgba(255, 0, 0, 60),
            );
        }
    }
    let mut tags = Vec::new();
    if f.smoke {
        tags.push("SMOKE");
    }
    if f.on_ground {
        tags.push("GEAR DOWN");
    }
    let mut tx = w - 18.0;
    for t in tags {
        let tw = ui.c.measure(t, Face::Bold, 10.5) + 20.0;
        tx -= tw;
        ui.c.fill_round(Rect::new(tx, by + 26.0, tw, 24.0), 5.0, HUD_BG);
        ui.c.text(tx + 10.0, by + 31.0, t, Face::Bold, 10.5, green);
        tx -= 8.0;
    }
}

impl Shell {
    /// Photo mode: lens and camera controls along the bottom (they hide
    /// while the pointer is away from them).
    fn draw_photo(&mut self, ui: &mut Ui, e: &Engine, cmds: &mut Vec<String>) {
        let (w, h) = ui.c.size();
        let pw = 640.0f32.min(w - 24.0);
        let ph = 128.0;
        let r = Rect::new((w - pw) / 2.0, h - ph - 16.0, pw, ph);
        let near = ui.s.ptr.pos.1 > h - ph - 90.0 || ui.s.active.is_some();
        let t = ui.s.anim(id("photo-panel"), near, 8.0);
        let title = "PHOTO MODE   ·   drag to orbit   ·   wheel to zoom   ·   Esc to finish";
        let tw = ui.c.measure(title, Face::Bold, 11.0);
        ui.c.fill_round(Rect::new((w - tw) / 2.0 - 14.0, 14.0, tw + 28.0, 28.0), 6.0, HUD_BG);
        ui.c.text((w - tw) / 2.0, 20.0, title, Face::Bold, 11.0, OFF_WHITE);
        if t <= 0.01 {
            return;
        }
        let saved = ui.c.opacity;
        ui.c.opacity = saved * t;
        ui.c.fill_round(r, 8.0, Rgba(20, 20, 20, 200));
        let col = |i: usize| r.x + 16.0 + i as f32 * (pw - 32.0) / 2.0;
        let sw = (pw - 32.0) / 2.0 - 150.0;
        let mut row = |ui: &mut Ui,
                       i: usize,
                       y: f32,
                       label: &str,
                       name: &str,
                       lo: f64,
                       hi: f64,
                       step: f64,
                       fmt: &dyn Fn(f64) -> String| {
            let x = col(i);
            ui.text(x, y + 4.0, label, FONT_NORMAL, OFF_WHITE);
            let mut v = e.get(name);
            if ui.slider(
                id(name).wrapping_add(7),
                Rect::new(x + 86.0, y + 2.0, sw, 22.0),
                lo,
                hi,
                step,
                &mut v,
            ) {
                cmds.push(format!("{name} {v}"));
            }
            ui.text(x + 92.0 + sw, y + 4.0, &fmt(v), FONT_NORMAL, WHITE);
        };
        let y0 = r.y + 14.0;
        row(ui, 0, y0, "Aperture", "mat_dof_aperture", 0.2, 4.0, 0.05, &|v| {
            format!("f/{:.1}", 2.8 / v)
        });
        row(ui, 1, y0, "Exposure", "mat_exposure", 0.25, 4.0, 0.05, &|v| {
            format!("{:+.1} EV", libm::log2(v))
        });
        row(ui, 0, y0 + 32.0, "Focus", "mat_dof_focus", 0.0, 1500.0, 5.0, &|v| {
            if v <= 0.0 {
                "Auto".into()
            } else {
                format!("{v:.0} m")
            }
        });
        row(ui, 1, y0 + 32.0, "Lens", "cam_fov", 0.0, 100.0, 1.0, &|v| {
            if v <= 0.0 {
                "Auto".into()
            } else {
                // 35 mm equivalent focal length
                format!("{:.0} mm", 18.0 / libm::tan((v * 0.5).to_radians()))
            }
        });
        let by = y0 + 70.0;
        let mut dof = e.on("mat_dof");
        if ui.checkbox(id("photo-dof"), col(0), by + 4.0, "Depth of field", &mut dof) {
            cmds.push(format!("mat_dof {}", dof as i32));
        }
        let cam = e.get("cam_mode") as usize;
        let mut bx = col(1);
        for (label, c) in [("Orbit", 3usize), ("Free", 4)] {
            let lbl = if cam == c {
                format!("[{label}]")
            } else {
                label.to_string()
            };
            if ui.button(id(label).wrapping_add(99), Rect::new(bx, by, 78.0, 26.0), &lbl, true) {
                cmds.push(format!("cam_mode {c}"));
            }
            bx += 86.0;
        }
        if ui.button(
            id("photo-done"),
            Rect::new(r.right() - 16.0 - 90.0, by, 90.0, 26.0),
            "Done",
            true,
        ) {
            cmds.push("photomode".into());
        }
        ui.c.opacity = saved;
    }
}

fn draw_toast(ui: &mut Ui, e: &Engine, now: f64) {
    let Some((msg, t0)) = e.toast() else { return };
    let age = (now - t0) / 1000.0;
    if !(0.0..2.4).contains(&age) {
        return;
    }
    let a = ((2.4 - age) / 0.5).min(age / 0.12).clamp(0.0, 1.0) as f32;
    let saved = ui.c.opacity;
    ui.c.opacity *= a;
    let tw = ui.c.measure(msg, Face::Bold, 13.0);
    let r = Rect::new(18.0, 18.0, tw + 28.0, 32.0);
    ui.c.fill_round(r, 6.0, HUD_BG);
    ui.c.fill_round(Rect::new(r.x, r.y, 4.0, r.h), 2.0, HUD_YELLOW_DIM);
    ui.c.text(r.x + 15.0, r.y + 8.0, msg, Face::Bold, 13.0, HUD_YELLOW);
    ui.c.opacity = saved;
}

fn draw_paused(ui: &mut Ui, now: f64) {
    let (w, _) = ui.c.size();
    let pulse = 0.75 + 0.25 * ((now / 1000.0 * 3.0).sin() as f32);
    let t = "PAUSED";
    let tw = ui.c.measure(t, Face::Bold, 18.0);
    let r = Rect::new((w - tw) / 2.0 - 20.0, 18.0, tw + 40.0, 36.0);
    ui.c.fill_round(r, 7.0, HUD_BG);
    ui.c.text_glow(
        r.x + 20.0,
        r.y + 7.0,
        t,
        Face::Bold,
        18.0,
        HUD_YELLOW.mul_alpha(pulse),
        HUD_GLOW,
    );
}

fn keycap(ui: &mut Ui, x: f32, y: f32, k: &str) -> f32 {
    let kw = ui.c.measure(k, Face::Bold, 10.5).max(10.0) + 12.0;
    let r = Rect::new(x, y, kw, 20.0);
    ui.c.fill_round(r, 3.0, Rgba(255, 220, 0, 40));
    ui.c.outline(r, Rgba(255, 220, 0, 110));
    let tw = ui.c.measure(k, Face::Bold, 10.5);
    ui.c.text(x + (kw - tw) / 2.0, y + 3.5, k, Face::Bold, 10.5, HUD_YELLOW);
    kw
}

fn draw_hints(ui: &mut Ui, e: &Engine) {
    let (w, h) = ui.c.size();
    let key = |cmd: &str| e.binds.keys_for(cmd).first().map(|k| cvar::key_name(*k));
    let mut items: Vec<(String, &str)> = vec![("ESC".into(), "Menu")];
    if e.on("con_enable") {
        items.push(("`".into(), "Console"));
    }
    let list: &[(&str, &str)] = match e.sim_mode() {
        2 => &[
            ("+pitchdown", "Fly"),
            ("+throttleup", "Throttle"),
            ("smoke", "Smoke"),
            ("incrementvar cam_mode 0 5 1", "Camera"),
            ("photomode", "Photo"),
            ("nextshow", "Respawn"),
        ],
        1 => &[
            ("incrementvar cam_mode 0 5 1", "Camera"),
            ("photomode", "Photo"),
            ("nextshow", "Next"),
            ("pause", "Pause"),
            ("incrementvar sim_mode 0 2 1", "Mode"),
        ],
        _ => &[
            ("incrementvar cl_showfps 0 2 1", "FPS"),
            ("incrementvar smoke_style 0 3 1", "Smoke"),
            ("incrementvar cam_mode 0 5 1", "Camera"),
            ("pause", "Pause"),
            ("nextshow", "Next"),
            ("incrementvar sim_mode 0 2 1", "Mode"),
        ],
    };
    for (cmd, what) in list {
        if let Some(k) = key(cmd) {
            let k = if *cmd == "+pitchdown" { "ARROWS".to_string() } else { k };
            items.push((k, what));
        }
    }
    // measure
    let mut total = 0.0;
    for (k, what) in &items {
        total += ui.c.measure(k, Face::Bold, 10.5).max(10.0) + 12.0 + 6.0;
        total += ui.c.measure(what, Face::Bold, 11.0) + 16.0;
    }
    let bw = total + 16.0;
    let y = if e.on("hud_telemetry") {
        h - 50.0 - 18.0 - 44.0
    } else {
        h - 52.0
    };
    let r = Rect::new(((w - bw) / 2.0).max(4.0), y, bw, 30.0);
    ui.c.fill_round(r, 7.0, HUD_BG);
    let mut x = r.x + 12.0;
    for (k, what) in &items {
        x += keycap(ui, x, r.y + 5.0, k) + 6.0;
        x += ui.c.text(x, r.y + 7.5, what, Face::Bold, 11.0, HUD_YELLOW_DIM) + 16.0;
    }
}

fn fps_color(fps: f32) -> Rgba {
    if fps >= 50.0 {
        GRAPH_GOOD
    } else if fps >= 28.0 {
        GRAPH_OK
    } else {
        GRAPH_BAD
    }
}

fn shadow_text(ui: &mut Ui, x: f32, y: f32, t: &str, face: Face, size: f32, c: Rgba) {
    ui.c.text(x + 1.0, y + 1.0, t, face, size, Rgba(0, 0, 0, 200));
    ui.c.text(x, y, t, face, size, c);
}

fn draw_fps(ui: &mut Ui, e: &Engine) {
    let mode = e.get("cl_showfps") as i32;
    if mode == 0 {
        return;
    }
    let (w, _) = ui.c.size();
    let m = &e.metrics;
    let main = format!("{:.0} fps", m.fps);
    let tw = ui.c.measure(&main, Face::Bold, 14.0);
    shadow_text(ui, w - tw - 14.0, 10.0, &main, Face::Bold, 14.0, fps_color(m.fps));
    if mode >= 2 {
        let s = format!("{:.1} ms  ·  min {:.1}  max {:.1}", m.avg_ms, m.min_ms, m.max_ms);
        let sw = ui.c.measure(&s, Face::Regular, 11.0);
        shadow_text(ui, w - sw - 14.0, 29.0, &s, Face::Regular, 11.0, OFF_WHITE);
    }
}

fn draw_perf(ui: &mut Ui, e: &Engine) {
    let detailed = e.get("cl_showperf") >= 2.0;
    let (w, _) = ui.c.size();
    let m = &e.metrics;
    let pw = 300.0;
    let gh = 64.0;
    let lines = if detailed { 6 } else { 1 };
    let ph = gh + 16.0 + 16.0 * lines as f32 + 10.0;
    let top = if e.get("cl_showfps") >= 2.0 {
        50.0
    } else if e.get("cl_showfps") >= 1.0 {
        34.0
    } else {
        12.0
    };
    let r = Rect::new(w - pw - 12.0, top, pw, ph);
    ui.c.fill_round(r, 6.0, Rgba(0, 0, 0, 140));

    // graph: stacked bars per frame, 0..50 ms
    let g = Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, gh);
    ui.c.fill(g, Rgba(0, 0, 0, 90));
    let scale = gh / 50.0;
    for (ms, lbl) in [(16.67_f32, "60"), (33.33, "30")] {
        let y = g.bottom() - ms * scale;
        ui.c.hline(g.x, y, g.w, Rgba(255, 255, 255, 50));
        ui.c.text(g.x + 2.0, y - 11.0, lbl, Face::Regular, 9.0, Rgba(255, 255, 255, 110));
    }
    let n = m.len();
    let bars = (g.w as usize).min(metrics_cap());
    let bw = g.w / bars as f32;
    let skip = n.saturating_sub(bars);
    for (i, s) in m.iter().skip(skip).enumerate() {
        let x = g.x + (bars - (n - skip) + i) as f32 * bw;
        let mut y = g.bottom();
        let mut seg = |ms: f32, c: Rgba| {
            let hgt = (ms * scale).min(y - g.y).max(0.0);
            if hgt > 0.0 {
                ui.c.fill(Rect::new(x, y - hgt, bw.max(1.0), hgt), c);
                y -= hgt;
            }
        };
        seg(s.sim_ms, Rgba(255, 150, 30, 230));
        seg(s.post_ms, Rgba(60, 190, 255, 230));
        seg(s.ui_ms, Rgba(190, 110, 255, 230));
        let rest = (s.frame_ms - s.sim_ms - s.post_ms - s.ui_ms).max(0.0);
        seg(rest, fps_color(1000.0 / s.frame_ms.max(0.1)).with_alpha(90));
    }

    let mut y = g.bottom() + 6.0;
    let fs = 11.0;
    let line = |ui: &mut Ui, y: &mut f32, t: &str, c: Rgba| {
        ui.c.text(r.x + 10.0, *y, t, Face::Regular, fs, c);
        *y += 16.0;
    };
    let last = m.latest();
    line(
        ui,
        &mut y,
        &format!("{:.0} fps   {:.1} ms   1% low {:.0}", m.fps, m.avg_ms, m.low1_fps),
        fps_color(m.fps),
    );
    if detailed {
        // legend + timings
        let mut x = r.x + 10.0;
        for (c, t) in [
            (Rgba(255, 150, 30, 255), format!("sim+3D {:.2}", last.sim_ms)),
            (Rgba(60, 190, 255, 255), format!("post {:.2}", last.post_ms)),
            (Rgba(190, 110, 255, 255), format!("ui {:.2} ms", last.ui_ms)),
        ] {
            ui.c.fill(Rect::new(x, y + 3.0, 8.0, 8.0), c);
            x += 12.0;
            x += ui.c.text(x, y, &t, Face::Regular, fs, OFF_WHITE) + 12.0;
        }
        y += 16.0;
        let (rw, rh) = e.render_dims();
        let (sw, sh) = e.size();
        line(
            ui,
            &mut y,
            &if e.gpu_mode() {
                format!("GPU {}  {sw}×{sh}  cpu threads {}", e.gpu_info, crate::par::threads())
            } else {
                format!(
                    "software  render {rw}×{rh}  display {sw}×{sh}  threads {}",
                    crate::par::threads()
                )
            },
            OFF_WHITE,
        );
        let t = e.telemetry();
        line(
            ui,
            &mut y,
            &format!(
                "sim {:.2}x{}   frames {}   scratch fail {}",
                e.sim_speed(),
                if e.paused() { " (paused)" } else { "" },
                e.fb.frames,
                e.fb.gfx.r.tmp.failures
            ),
            OFF_WHITE,
        );
        line(
            ui,
            &mut y,
            &format!(
                "seed {}   {}   {}   smoke nodes {}",
                e.seed, t.aircraft, t.maneuver, t.smoke_nodes
            ),
            OFF_WHITE,
        );
        line(
            ui,
            &mut y,
            &format!(
                "pos {:.0} {:.0} {:.0}   range {:.0}   focus {:.0}",
                t.position.x,
                t.position.y,
                t.position.z,
                t.range,
                e.focus_distance()
            ),
            DULL_WHITE,
        );
    }
}

fn metrics_cap() -> usize {
    super::metrics::HISTORY
}
