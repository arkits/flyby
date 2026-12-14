//! Console variables, key bindings and command-line parsing, modelled on the
//! Source engine's: every option is a cvar (`cl_showfps 1`), keys are bound
//! to command strings (`bind "F" "incrementvar cl_showfps 0 2 1"`), and the
//! config file is just a list of commands.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bool,
    /// Integer in `[min, max]`.
    Int(i32, i32),
    /// Float in `[min, max]`.
    Float(f64, f64),
    /// One of a fixed list of names; the value is the index.
    Enum(&'static [&'static str]),
}

#[derive(Clone, Debug)]
pub struct Cvar {
    pub name: &'static str,
    pub kind: Kind,
    pub default: f64,
    pub value: f64,
    pub help: &'static str,
}

impl Cvar {
    /// The value as it is printed and saved.
    pub fn display(&self) -> String {
        match self.kind {
            Kind::Bool | Kind::Int(..) => format!("{}", self.value as i64),
            Kind::Float(..) => {
                let s = format!("{:.3}", self.value);
                let s = s.trim_end_matches('0').trim_end_matches('.');
                s.to_string()
            }
            Kind::Enum(names) => names.get(self.value as usize).copied().unwrap_or("?").to_string(),
        }
    }

    /// Parse and clamp `text` for this cvar.
    pub fn parse(&self, text: &str) -> Option<f64> {
        let t = text.trim();
        match self.kind {
            Kind::Bool => match t.to_ascii_lowercase().as_str() {
                "1" | "on" | "true" | "yes" => Some(1.0),
                "0" | "off" | "false" | "no" => Some(0.0),
                _ => t.parse::<f64>().ok().map(|v| if v != 0.0 { 1.0 } else { 0.0 }),
            },
            Kind::Int(lo, hi) => t.parse::<f64>().ok().map(|v| v.round().clamp(lo as f64, hi as f64)),
            Kind::Float(lo, hi) => t.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(lo, hi)),
            Kind::Enum(names) => names
                .iter()
                .position(|n| n.eq_ignore_ascii_case(t))
                .map(|i| i as f64)
                .or_else(|| {
                    t.parse::<f64>()
                        .ok()
                        .filter(|v| *v >= 0.0 && (*v as usize) < names.len())
                        .map(|v| v.floor())
                }),
        }
    }

    pub fn min_max(&self) -> (f64, f64) {
        match self.kind {
            Kind::Bool => (0.0, 1.0),
            Kind::Int(a, b) => (a as f64, b as f64),
            Kind::Float(a, b) => (a, b),
            Kind::Enum(n) => (0.0, (n.len() - 1) as f64),
        }
    }
}

pub const RENDERERS: &[&str] = &["gpu", "software"];
pub const RESOLUTION_SCALES: &[&str] = &["100", "75", "50", "33", "25"];
pub const SUPERSAMPLE: &[&str] = &["off", "2x", "3x", "4x"];
pub const FILTERS: &[&str] = &["nearest", "bilinear"];
pub const COLOR_MODES: &[&str] = &["normal", "mono", "sepia", "nightvision", "amber"];
pub const SMOKE_STYLES: &[&str] = &["ribbon", "solid", "wire", "trail"];

/// The registry, in display order.
pub fn registry() -> Vec<Cvar> {
    let c = |name, kind, default: f64, help| Cvar {
        name,
        kind,
        default,
        value: default,
        help,
    };
    vec![
        // Video
        c(
            "r_renderer",
            Kind::Enum(RENDERERS),
            0.0,
            "gpu: depth-buffered GPU renderer (MSAA, smooth shading, fog); software: the original renderer",
        ),
        c(
            "mat_resolution_scale",
            Kind::Enum(RESOLUTION_SCALES),
            0.0,
            "3D render resolution in percent of the window (device pixels)",
        ),
        c(
            "mat_filter",
            Kind::Enum(FILTERS),
            0.0,
            "Upscaling filter when rendering below window resolution",
        ),
        c(
            "mat_supersample",
            Kind::Enum(SUPERSAMPLE),
            0.0,
            "Supersampling anti-aliasing: render at 2x-4x and downsample",
        ),
        c(
            "mat_truecolor",
            Kind::Bool,
            0.0,
            "32-bit colour instead of the original 16-bit (5:5:5) framebuffer",
        ),
        c(
            "mat_brightness",
            Kind::Float(0.5, 2.0),
            1.0,
            "Display brightness (gamma)",
        ),
        c("mat_contrast", Kind::Float(0.5, 1.5), 1.0, "Display contrast"),
        c(
            "mat_colormode",
            Kind::Enum(COLOR_MODES),
            0.0,
            "Colour grading: normal, mono, sepia, nightvision, amber",
        ),
        c(
            "mat_tonemap",
            Kind::Bool,
            1.0,
            "Filmic tone mapping: HDR lighting mapped with the ACES curve (GPU renderer)",
        ),
        c(
            "mat_exposure",
            Kind::Float(0.25, 4.0),
            1.0,
            "Camera exposure for tone mapping",
        ),
        c(
            "mat_dof",
            Kind::Bool,
            1.0,
            "Depth of field: the lens focuses on the aircraft (GPU renderer)",
        ),
        c(
            "mat_dof_aperture",
            Kind::Float(0.2, 4.0),
            1.0,
            "Lens aperture: larger = shallower depth of field, more bokeh",
        ),
        c(
            "mat_dof_speed",
            Kind::Float(0.5, 20.0),
            12.0,
            "Autofocus speed (how quickly focus follows the aircraft)",
        ),
        c(
            "mat_dof_debug",
            Kind::Bool,
            0.0,
            "Show the depth-of-field depth buffer (debug)",
        ),
        c(
            "mat_chromatic",
            Kind::Bool,
            0.0,
            "Chromatic aberration towards the frame edges (GPU renderer)",
        ),
        c(
            "mat_bloom",
            Kind::Bool,
            1.0,
            "Glow around bright highlights (GPU renderer)",
        ),
        c(
            "mat_motionblur",
            Kind::Float(0.0, 1.0),
            0.5,
            "Camera motion blur: shutter open for this fraction of a frame; the tracked aircraft stay sharp (GPU renderer)",
        ),
        c(
            "r_clouds",
            Kind::Float(0.0, 1.0),
            0.45,
            "Cloud cover (GPU renderer)",
        ),
        c(
            "r_shadows",
            Kind::Bool,
            1.0,
            "Sun shadow maps: aircraft and buildings shade themselves and what is below (GPU renderer)",
        ),
        c("mat_vignette", Kind::Bool, 0.0, "Darken the frame edges"),
        c("mat_scanlines", Kind::Bool, 0.0, "CRT scanline effect"),
        c("fps_max", Kind::Int(0, 300), 0.0, "Frame rate limit (0 = display rate)"),
        c("r_drawsky", Kind::Bool, 1.0, "Draw ground and sky"),
        c("r_drawfield", Kind::Bool, 1.0, "Draw the airfield"),
        c("r_drawgrid", Kind::Bool, 0.0, "Draw the ground grid"),
        c("env_time", Kind::Float(0.0,24.0), 15.5, "Local start hour"),
        c("env_day_minutes", Kind::Int(0, 120), 24.0, "Minutes per simulated day (0 holds current time)"),
        c("env_weather", Kind::Enum(&["dynamic","clear","scattered","overcast","rain","fog"]), 0.0, "Weather pattern"),
        c("r_drawaircraft", Kind::Bool, 1.0, "Draw the aircraft"),
        c("r_drawsmoke", Kind::Bool, 1.0, "Draw the smoke trail"),
        c("r_drawvapor", Kind::Bool, 1.0, "Draw wing-tip vapour trails"),
        c(
            "r_detailmodels",
            Kind::Bool,
            1.0,
            "Detailed F-16, F/A-18 and Su-27 (assets/models) with the GPU renderer",
        ),
        c(
            "r_drawtrees",
            Kind::Bool,
            1.0,
            "Trees on the forests of the aerial photographs (GPU renderer)",
        ),
        c(
            "r_drawglow",
            Kind::Bool,
            1.0,
            "Engine flames and navigation lights (GPU renderer)",
        ),
        // Game
        c(
            "sim_mode",
            Kind::Enum(crate::engine::game::SIM_MODES),
            0.0,
            "show: alternating solo and team displays; flight: you fly",
        ),
        c(
            "sim_terrain",
            Kind::Bool,
            1.0,
            "Mountains around the airfield, solid to fly into (drawn by the GPU renderer, and only there)",
        ),
        c(
            "sim_aircraft",
            Kind::Enum(crate::engine::game::AIRCRAFT_CHOICES),
            crate::engine::game::DEFAULT_AIRCRAFT as f64,
            "Aircraft for the air show's formations and free flight (random = a new one each flight)",
        ),
        c(
            "sim_start",
            Kind::Enum(crate::engine::game::START_POSITIONS),
            0.0,
            "Where free flight starts: air (over the field), runway, approach (final, lined up), mountains (towards the Tetons) or cold (on the runway, engine off: I starts it)",
        ),
        c(
            "sim_assist",
            Kind::Bool,
            1.0,
            "Flight assist: keys build up gently and the wings level themselves when you let go",
        ),
        c(
            "sim_formation",
            Kind::Int(0, 5),
            3.0,
            "Wingmen flying in formation with the air-show leader",
        ),
        c(
            "cam_mode",
            Kind::Enum(crate::sim::camera::MODES),
            0.0,
            "Camera: tower (the original view), chase, cockpit, orbit, free, director",
        ),
        c(
            "cam_fov",
            Kind::Float(0.0, 110.0),
            0.0,
            "Camera field of view in degrees (0 = the camera's own)",
        ),
        c(
            "mat_dof_focus",
            Kind::Float(0.0, 5000.0),
            0.0,
            "Manual focus distance in metres (0 = autofocus)",
        ),
        // Controls
        c(
            "m_sensitivity",
            Kind::Float(0.1, 5.0),
            1.0,
            "Mouse / right-stick camera sensitivity",
        ),
        c("joy_deadzone", Kind::Float(0.0, 0.5), 0.12, "Gamepad stick dead zone"),
        c("joy_invert", Kind::Bool, 0.0, "Invert the gamepad's pitch axis"),
        c("hud_flight", Kind::Bool, 1.0, "Flight HUD when you fly"),
        // Sound
        c("snd_enable", Kind::Bool, 1.0, "Engine, fly-by and wind sound"),
        c("snd_volume", Kind::Float(0.0, 1.0), 0.6, "Master volume"),
        // Simulation
        c(
            "smoke_style",
            Kind::Enum(SMOKE_STYLES),
            0.0,
            "Smoke: ribbon, solid, wire or trail",
        ),
        c(
            "host_timescale",
            Kind::Float(0.1, 8.0),
            1.0,
            "Simulation speed multiplier",
        ),
        c(
            "host_hires_clock",
            Kind::Bool,
            0.0,
            "Advance the simulation by fractional milliseconds (smoother motion)",
        ),
        // HUD
        c(
            "cl_showfps",
            Kind::Int(0, 2),
            0.0,
            "1 = FPS counter, 2 = FPS with frame times",
        ),
        c(
            "cl_showperf",
            Kind::Int(0, 2),
            0.0,
            "Performance graph: 1 = compact, 2 = detailed",
        ),
        c("hud_telemetry", Kind::Bool, 0.0, "Flight telemetry HUD"),
        c("hud_hints", Kind::Bool, 1.0, "Show key hints"),
        c("ui_scale", Kind::Float(0.5, 2.0), 1.0, "UI scale (1 = 100%)"),
        c("con_enable", Kind::Bool, 1.0, "Allow the developer console (` key)"),
    ]
}

/// Split one command into arguments: whitespace separated, `"..."` quotes,
/// `//` starts a comment.
pub fn tokenize(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let Some(&c) = chars.peek() else { break };
        if c == '/' {
            let mut it = chars.clone();
            it.next();
            if it.peek() == Some(&'/') {
                break;
            }
        }
        let mut tok = String::new();
        if c == '"' {
            chars.next();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                tok.push(c);
            }
        } else {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || c == '"' {
                    break;
                }
                tok.push(c);
                chars.next();
            }
        }
        out.push(tok);
    }
    out
}

/// Split a command string into commands at `;` and newlines (outside quotes).
pub fn split_commands(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            ';' | '\n' | '\r' if !quoted => {
                if !cur.trim().is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

/// Windows virtual-key codes and their Source-style names.
pub const KEY_NAMES: &[(u32, &str)] = &[
    (0x08, "BACKSPACE"),
    (0x09, "TAB"),
    (0x0D, "ENTER"),
    (0x10, "SHIFT"),
    (0x11, "CTRL"),
    (0x12, "ALT"),
    (0x13, "PAUSE"),
    (0x1B, "ESCAPE"),
    (0x20, "SPACE"),
    (0x21, "PGUP"),
    (0x22, "PGDN"),
    (0x23, "END"),
    (0x24, "HOME"),
    (0x25, "LEFTARROW"),
    (0x26, "UPARROW"),
    (0x27, "RIGHTARROW"),
    (0x28, "DOWNARROW"),
    (0x2D, "INS"),
    (0x2E, "DEL"),
    (0x60, "KP_INS"),
    (0x61, "KP_END"),
    (0x62, "KP_DOWNARROW"),
    (0x63, "KP_PGDN"),
    (0x64, "KP_LEFTARROW"),
    (0x65, "KP_5"),
    (0x66, "KP_RIGHTARROW"),
    (0x67, "KP_HOME"),
    (0x68, "KP_UPARROW"),
    (0x69, "KP_PGUP"),
    (0x6A, "KP_MULTIPLY"),
    (0x6B, "KP_PLUS"),
    (0x6D, "KP_MINUS"),
    (0x6E, "KP_DEL"),
    (0x6F, "KP_SLASH"),
    (0xBA, "SEMICOLON"),
    (0xBB, "="),
    (0xBC, ","),
    (0xBD, "-"),
    (0xBE, "."),
    (0xBF, "/"),
    (0xC0, "`"),
    (0xDB, "["),
    (0xDC, "\\"),
    (0xDD, "]"),
    (0xDE, "'"),
];

pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_BACKQUOTE: u32 = 0xC0;

pub fn key_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        _ => KEY_NAMES
            .iter()
            .find(|(v, _)| *v == vk)
            .map(|(_, n)| n.to_string())
            .unwrap_or_else(|| format!("#{vk}")),
    }
}

pub fn key_from_name(name: &str) -> Option<u32> {
    let up = name.to_ascii_uppercase();
    let b = up.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_uppercase() || b[0].is_ascii_digit()) {
        return Some(b[0] as u32);
    }
    if let Some(n) = up.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=12).contains(&n) {
            return Some(0x6F + n);
        }
    }
    if let Some(n) = up.strip_prefix('#').and_then(|n| n.parse::<u32>().ok()) {
        return Some(n);
    }
    KEY_NAMES.iter().find(|(_, n)| *n == up).map(|(v, _)| *v)
}

/// The actions listed on the Keyboard tab, with their default keys.
pub const ACTIONS: &[(&str, &str, &str)] = &[
    ("Developer console", "toggleconsole", "`"),
    ("Render scene to TIFF", "render_tiff", "T"),
    ("Pause simulation", "pause", "P"),
    ("Skip to next show", "nextshow", "N"),
    ("New flight (reseed)", "newflight", "F5"),
    ("Toggle FPS counter", "incrementvar cl_showfps 0 2 1", "F"),
    ("Toggle performance graph", "incrementvar cl_showperf 0 2 1", "G"),
    ("Toggle telemetry HUD", "toggle hud_telemetry", "H"),
    ("Toggle smoke", "toggle r_drawsmoke", "K"),
    ("Toggle vapour trails", "toggle r_drawvapor", "J"),
    ("Smoke: ribbon", "smoke_style ribbon", "1"),
    ("Smoke: solid", "smoke_style solid", "2"),
    ("Smoke: wire", "smoke_style wire", "3"),
    ("Smoke: trail", "smoke_style trail", "4"),
    ("Cycle smoke style", "incrementvar smoke_style 0 3 1", "C"),
    ("Slower", "stepvar host_timescale -0.25", "-"),
    ("Faster", "stepvar host_timescale 0.25", "="),
    ("Normal speed", "host_timescale 1", "BACKSPACE"),
    ("Cycle colour mode", "incrementvar mat_colormode 0 4 1", "M"),
    ("Toggle scanlines", "toggle mat_scanlines", "L"),
    ("Toggle enhanced mode", "enhanced", "F6"),
    ("Graphics: original / improved", "gfx_preset toggle", "F7"),
    ("Sound on / off", "toggle snd_enable", "U"),
    ("Toggle GPU / software renderer", "incrementvar r_renderer 0 1 1", "R"),
    ("Cycle game mode", "incrementvar sim_mode 0 1 1", "F3"),
    ("Cycle camera", "incrementvar cam_mode 0 5 1", "V"),
    ("Photo mode", "photomode", "O"),
    ("Pitch up (stick back)", "+pitchup", "DOWNARROW"),
    ("Pitch down (stick forward)", "+pitchdown", "UPARROW"),
    ("Roll left", "+rollleft", "LEFTARROW"),
    ("Roll right", "+rollright", "RIGHTARROW"),
    ("Rudder left", "+yawleft", "Q"),
    ("Rudder right", "+yawright", "E"),
    ("Throttle up", "+throttleup", "SHIFT"),
    ("Throttle down", "+throttledown", "Z"),
    ("Brakes / airbrake", "+brake", "B"),
    ("Smoke on / off", "smoke", "SPACE"),
    ("Engine start / shut down", "engine", "I"),
];

/// Second keys for some actions (W/S/A/D fly like the arrow keys).
pub const EXTRA_BINDS: &[(&str, &str)] = &[
    ("W", "+pitchdown"),
    ("S", "+pitchup"),
    ("A", "+rollleft"),
    ("D", "+rollright"),
    ("PGUP", "+throttleup"),
    ("PGDN", "+throttledown"),
];

/// Version of the default bindings, saved in the config as `bindversion`.
/// Bump it when `ACTIONS` / `EXTRA_BINDS` gain an entry, so older configs
/// pick up the new keys (`Binds::upgrade`).
pub const BINDS_VERSION: u32 = 3;

/// Commands that older configs may bind but that no longer do anything;
/// `Binds::upgrade` frees their keys.
const RETIRED_BINDS: &[&str] = &["incrementvar mat_renderer 0 2 1"];

#[derive(Clone, Debug, Default)]
pub struct Binds {
    pub map: Vec<(u32, String)>,
}

impl Binds {
    pub fn defaults() -> Self {
        let mut b = Binds::default();
        for (_, cmd, key) in ACTIONS {
            if let Some(vk) = key_from_name(key) {
                b.set(vk, cmd);
            }
        }
        for (key, cmd) in EXTRA_BINDS {
            if let Some(vk) = key_from_name(key) {
                b.set(vk, cmd);
            }
        }
        b
    }

    /// Bring bindings from an older config up to date: drop retired
    /// commands, then bind every default action that is on no key to its
    /// default key, if that key is free.
    pub fn upgrade(&mut self) {
        self.map.retain(|(_, c)| !RETIRED_BINDS.contains(&c.as_str()));
        let defaults = ACTIONS
            .iter()
            .map(|(_, c, k)| (*k, *c))
            .chain(EXTRA_BINDS.iter().copied());
        let missing: Vec<(&str, &str)> = defaults.filter(|(_, c)| self.keys_for(c).is_empty()).collect();
        for (key, cmd) in missing {
            if let Some(vk) = key_from_name(key) {
                if self.get(vk).is_none() {
                    self.map.push((vk, cmd.to_string()));
                }
            }
        }
    }

    pub fn get(&self, vk: u32) -> Option<&str> {
        self.map.iter().find(|(k, _)| *k == vk).map(|(_, c)| c.as_str())
    }

    pub fn set(&mut self, vk: u32, cmd: &str) {
        self.unbind(vk);
        self.map.push((vk, cmd.to_string()));
    }

    pub fn unbind(&mut self, vk: u32) {
        self.map.retain(|(k, _)| *k != vk);
    }

    /// Keys bound to exactly `cmd`.
    pub fn keys_for(&self, cmd: &str) -> Vec<u32> {
        let mut v: Vec<u32> = self.map.iter().filter(|(_, c)| c == cmd).map(|(k, _)| *k).collect();
        v.sort();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_quotes_and_comments() {
        assert_eq!(tokenize(r#"bind "F" "toggle x" // hi"#), vec!["bind", "F", "toggle x"]);
        assert_eq!(split_commands("a 1; b \"x;y\"\nc"), vec!["a 1", " b \"x;y\"", "c"]);
    }

    #[test]
    fn key_names_round_trip() {
        for vk in [0x41, 0x31, 0x70, 0x7B, 0xC0, 0x1B, 0xBD, 0x26] {
            assert_eq!(key_from_name(&key_name(vk)), Some(vk));
        }
    }

    #[test]
    fn cvar_parse_clamps() {
        let r = registry();
        let ts = r.iter().find(|c| c.name == "host_timescale").unwrap();
        assert_eq!(ts.parse("100"), Some(8.0));
        let sm = r.iter().find(|c| c.name == "smoke_style").unwrap();
        assert_eq!(sm.parse("WIRE"), Some(2.0));
        assert_eq!(sm.parse("9"), None);
    }
}
