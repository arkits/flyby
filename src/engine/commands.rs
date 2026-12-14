//! Console commands: [`Engine::exec`] and the command dispatch.

use super::*;

impl Engine {
    /// Run console commands (`;`/newline separated).
    pub fn exec(&mut self, text: &str) {
        self.menu_cached = false;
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
                // Earlier saved F3 bindings cycled three entries.
                let hi = if self.cvars[i].name == "sim_mode" {
                    hi.min(1.0)
                } else {
                    hi
                };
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
                self.binds_cleared = true;
                self.config_dirty = true;
            }
            // Written after a config's bindings (see `Engine::load_config`).
            "bindversion" => self.bind_version = arg(1).parse().unwrap_or(0),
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
                self.shell.briefing = None;
            }
            "briefing" => {
                self.shell.menu_open = true;
                self.shell.options = None;
                let dialog = shell::OptionsDialog::new(self);
                self.shell.open_briefing(dialog);
            }
            "options" => {
                self.shell.menu_open = true;
                let mut dialog = shell::OptionsDialog::new(self);
                if let Ok(t) = arg(1).parse::<usize>() {
                    dialog.tab = t.min(6);
                }
                self.shell.options = Some(dialog);
            }
            "pause" => {
                let p = !self.sim.paused;
                self.set_paused(p);
            }
            "unpause" => self.set_paused(false),
            "nextshow" => {
                self.sync_world();
                let msg = if self.sim_mode() == 0 {
                    self.next_display();
                    self.sync_world();
                    "Next display"
                } else {
                    self.place_player();
                    "Respawned"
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
            "engine" => {
                // the starter switch: start a shut-down engine, stop a
                // running one (`engine start` / `engine stop` to be sure)
                use crate::sim::fdm::EngineState;
                if let Some(p) = self.game.world.as_mut().and_then(|w| {
                    w.planes
                        .iter_mut()
                        .find(|p| matches!(p.pilot, crate::sim::world::Pilot::Player))
                }) {
                    let e = &mut p.body.engine;
                    let next = match a.get(1).map(String::as_str) {
                        Some("start") if *e == EngineState::Off => EngineState::Starting(0.0),
                        Some("start") => *e,
                        Some("stop") => EngineState::Off,
                        _ => e.toggled(),
                    };
                    let msg = match (*e, next) {
                        (EngineState::Off, EngineState::Starting(_)) => Some("Engine start"),
                        (EngineState::Running, EngineState::Off) => Some("Engine shut down"),
                        (EngineState::Starting(_), EngineState::Off) => Some("Engine start aborted"),
                        _ => None,
                    };
                    *e = next;
                    if let (Some(m), true) = (msg, self.in_bind) {
                        self.toast = Some((m.to_string(), (self.now)()));
                    }
                }
            }
            "respawn" => {
                self.sync_world();
                self.place_player();
            }
            "sim_goto" => {
                // sim_goto X ALT Z [HEADING]: fly from anywhere (testing)
                let n: Vec<f64> = a[1..].iter().filter_map(|s| s.parse().ok()).collect();
                self.sync_world();
                match (&mut self.game.world, n.len()) {
                    (Some(w), 3 | 4) if w.mode == crate::sim::world::Mode::FreeFlight => {
                        let ground = crate::sim::terrain::height(n[0], n[2]);
                        w.goto(
                            crate::sim::math::v3(n[0], ground + n[1], n[2]),
                            n.get(3).copied().unwrap_or(0.0),
                        );
                    }
                    _ => self.print("sim_goto X ALT Z [HEADING]: free flight only", Tone::Warn),
                }
            }
            "runway" => {
                // (also right after `sim_mode flight` in the same line)
                self.sync_world();
                match &mut self.game.world {
                    Some(w) if w.mode == crate::sim::world::Mode::FreeFlight => {
                        w.spawn_on_runway();
                        self.game.throttle = 0.0;
                        self.print(
                            "On the runway: full throttle (Shift), pull back (Down) at 80 m/s.",
                            Tone::Value,
                        );
                    }
                    _ => self.print("runway: free flight only (sim_mode flight)", Tone::Warn),
                }
            }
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
                if self.sim_mode() == 0 {
                    self.game.team = true;
                    self.game.act_seconds = 0.0;
                    self.sync_world();
                }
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
            "mdl_load" => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let path = std::path::PathBuf::from(arg(1));
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            let dir = path.parent().map(|d| d.to_path_buf()).unwrap_or_default();
                            let load = move |uri: &str| std::fs::read(dir.join(uri)).ok();
                            let target = (a.len() > 2).then(|| arg(2).to_string());
                            self.load_model(arg(1), &bytes, &load, target.as_deref());
                        }
                        Err(e) => self.print(&format!("mdl_load: {}: {e}", arg(1)), Tone::Warn),
                    }
                }
                #[cfg(target_arch = "wasm32")]
                self.print("mdl_load: drop a .glb file on the page instead", Tone::Warn);
            }
            "mdl_reset" => {
                let which: Vec<usize> = if arg(1).eq_ignore_ascii_case("all") {
                    self.model_overrides.iter().map(|o| o.0).collect()
                } else {
                    match self.model_index(arg(1)) {
                        Ok(i) => vec![i],
                        Err(e) => {
                            self.print(&format!("mdl_reset: {e}"), Tone::Warn);
                            return;
                        }
                    }
                };
                for i in which {
                    self.model_overrides.retain(|o| o.0 != i);
                    let (name, text) = crate::assets::AIRCRAFT[i];
                    if let Some(m) = crate::impulse::srf::Srf::load_from_lines(&crate::assets::lines(text)) {
                        self.fb.set_model(i, std::rc::Rc::new(m));
                    }
                    self.print(&format!("{name}: the original model"), Tone::Value);
                }
            }
            "mdl_list" => {
                let lines: Vec<String> = crate::assets::AIRCRAFT
                    .iter()
                    .enumerate()
                    .map(|(i, (name, _))| {
                        let imported = self.model_overrides.iter().any(|o| o.0 == i);
                        format!("  {name}{}", if imported { "\t(imported)" } else { "" })
                    })
                    .collect();
                for l in lines {
                    self.print(&l, Tone::Normal);
                }
            }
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
            "gfx_preset" => {
                let names: Vec<&str> = GFX_PRESETS.iter().map(|(n, _)| *n).collect();
                let current = self.gfx_preset();
                let target = match arg(1).to_ascii_lowercase().as_str() {
                    "" => {
                        let now = current.map_or("custom", |i| names[i]);
                        self.print(
                            &format!("gfx_preset is \"{now}\" [{}|toggle]", names.join("|")),
                            Tone::Value,
                        );
                        None
                    }
                    // From a custom mix, toggle goes to "improved".
                    "toggle" => Some(if current == Some(1) { 0 } else { 1 }),
                    n => match names.iter().position(|p| *p == n) {
                        Some(i) => Some(i),
                        None => {
                            self.print(&format!("gfx_preset: unknown preset '{n}'"), Tone::Warn);
                            None
                        }
                    },
                };
                if let Some(i) = target {
                    let (name, vals) = GFX_PRESETS[i];
                    for (cvar, v) in vals {
                        self.set(cvar, v);
                    }
                    let label = if name == "original" { "Original" } else { "Improved" };
                    if self.in_bind {
                        self.toast = Some((format!("Graphics: {label}"), (self.now)()));
                    } else {
                        self.print(&format!("Graphics preset: {label}"), Tone::Value);
                    }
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
    /// The built-in model called `name` (case-insensitive), or with an
    /// empty name the one flying now.
    fn model_index(&self, name: &str) -> Result<usize, String> {
        if name.is_empty() {
            return Ok(match &self.game.world {
                Some(w) => w.planes.first().map_or(0, |p| p.model),
                None => self.fb.current_aircraft(),
            });
        }
        crate::assets::AIRCRAFT
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("no aircraft called '{name}' (mdl_list)"))
    }

    /// Import a glTF model (`file_name` for messages) in place of built-in
    /// aircraft `target` (default: the one flying now).
    pub fn load_model(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        load_uri: &dyn Fn(&str) -> Option<Vec<u8>>,
        target: Option<&str>,
    ) {
        // (the world of a `sim_mode` set in the same line decides "now")
        self.sync_world();
        let i = match self.model_index(target.unwrap_or("")) {
            Ok(i) => i,
            Err(e) => {
                self.print(&format!("mdl_load: {e}"), Tone::Warn);
                return;
            }
        };
        let (name, text) = crate::assets::AIRCRAFT[i];
        let orig = crate::impulse::srf::Srf::load_from_lines(&crate::assets::lines(text));
        match model::import(bytes, load_uri, orig.as_ref()) {
            Ok(m) => {
                let srf = std::rc::Rc::new(m.srf);
                self.model_overrides.retain(|o| o.0 != i);
                self.model_overrides.push((i, srf.clone()));
                self.fb.set_model(i, srf);
                self.print(&format!("{file_name} replaces {name} ({})", m.summary), Tone::Value);
                self.toast = Some((format!("{file_name} replaces {name}"), (self.now)()));
            }
            Err(e) => {
                self.print(&format!("mdl_load: {file_name}: {e}"), Tone::Warn);
                self.toast = Some((format!("{file_name}: {e}"), (self.now)()));
            }
        }
    }

    fn load_maneuvers(&mut self, path: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string());
        #[cfg(target_arch = "wasm32")]
        let text: Result<String, String> = Err("no file access in the browser".into());
        if text.is_ok() && self.sim_mode() == 0 {
            self.game.team = true;
            self.game.act_seconds = 0.0;
            self.sync_world();
        }
        let result = text.and_then(|t| match &mut self.game.world {
            Some(w) => w.load_maneuvers(&t),
            None => crate::sim::pilot::parse(&t).map(|m| m.len()),
        });
        match result {
            Ok(n) => self.print(&format!("Loaded {n} manoeuvres from {path}"), Tone::Value),
            Err(e) => self.print(&format!("sim_loadmaneuvers: {path}: {e}"), Tone::Warn),
        }
    }
}
