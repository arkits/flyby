//! The simulator side of the engine: game modes (alternating displays
//! and free flight), the world and its clock, cameras
//! (`cam_mode`), flight controls from held keys and gamepads, photo mode,
//! and the data the flight HUD shows.

use super::{Engine, Input, Tone};
use crate::flyby::SceneParts;
use crate::impulse::srf::Srf;
use crate::impulse::types::PosAtt;
use crate::sim::camera::{self, Mode as CamMode, Rig, Target, View};
use crate::sim::fdm::Controls;
use crate::sim::math::{v3, Frame, V3};
use crate::sim::world::{Mode as WorldMode, Pilot, World, HANGAR};

pub const SIM_MODES: &[&str] = &["show", "flight"];
/// `sim_start`: where free flight (and its respawn) puts the player.
/// ("cold": on the runway with the engine shut down; appended, so saved
/// indices keep their meaning)
pub const START_POSITIONS: &[&str] = &["air", "runway", "approach", "mountains", "cold"];
/// `sim_aircraft` choices: "random", then every model but the hangar.
pub const AIRCRAFT_CHOICES: &[&str] = &[
    "random", "A6", "ANGELS", "AV8B", "EA6B", "F1", "F117A", "F14SPRD", "F14SWBK", "F15", "F16", "F18", "F86BLUE",
    "MIG21", "MIG23SPD", "MIG23WBK", "MRG2000", "SU27", "T2BLUE", "T400", "T4BLUE", "THUNDER", "TU160SPD", "TU160WBK",
    "VIGGEN", "Swift", "Meridian",
];
/// The detailed simulator jet flown unless another is chosen (Swift).
pub const DEFAULT_AIRCRAFT: usize = AIRCRAFT_CHOICES.len() - 2;
/// Where the air show's spectators (the tower camera) stand.
pub const CROWD: V3 = v3(420.0, 5.0, -260.0);

/// Standard-gamepad state (W3C "standard" mapping; gilrs natively).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    /// Left and right sticks, -1..1 (y down = positive).
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
    /// Triggers, 0..1.
    pub lt: f32,
    pub rt: f32,
    /// `PAD_*` bits.
    pub buttons: u32,
}

pub const PAD_A: u32 = 1;
pub const PAD_B: u32 = 2;
pub const PAD_X: u32 = 4;
pub const PAD_Y: u32 = 8;
pub const PAD_LB: u32 = 16;
pub const PAD_RB: u32 = 32;
pub const PAD_BACK: u32 = 64;
pub const PAD_START: u32 = 128;

/// Held flight / camera actions (`+pitchup` ... bound to keys).
#[derive(Clone, Copy, Debug, Default)]
pub struct Actions {
    pub pitch_up: bool,
    pub pitch_down: bool,
    pub roll_left: bool,
    pub roll_right: bool,
    pub yaw_left: bool,
    pub yaw_right: bool,
    pub throttle_up: bool,
    pub throttle_down: bool,
    pub brake: bool,
}

impl Actions {
    /// Set the action named by a `+name` / `-name` command; false if unknown.
    pub fn set(&mut self, name: &str, on: bool) -> bool {
        let f = match name {
            "pitchup" => &mut self.pitch_up,
            "pitchdown" => &mut self.pitch_down,
            "rollleft" => &mut self.roll_left,
            "rollright" => &mut self.roll_right,
            "yawleft" => &mut self.yaw_left,
            "yawright" => &mut self.yaw_right,
            "throttleup" => &mut self.throttle_up,
            "throttledown" => &mut self.throttle_down,
            "brake" => &mut self.brake,
            _ => return false,
        };
        *f = on;
        true
    }
}

/// Photo mode: what to restore on leaving it.
#[derive(Clone, Copy, Debug)]
pub struct Photo {
    pub cam: f64,
    pub paused: bool,
    pub panel: bool,
}

/// Flight data for the HUD.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlightData {
    pub speed: f64,
    pub alt: f64,
    pub climb: f64,
    pub nz: f64,
    pub alpha: f64,
    pub throttle: f64,
    pub mach: f64,
    pub heading: f64,
    pub pitch: f64,
    pub bank: f64,
    pub on_ground: bool,
    pub stalled: bool,
    pub smoke: bool,
    /// The flight path meets a mountain within a few seconds.
    pub terrain_ahead: bool,
    /// The player is flying (free flight).
    pub player: bool,
    /// Velocity direction (world), for the flight-path marker.
    pub vel_dir: V3,
    pub nose: Frame,
    /// The player crashed: why, the impact speed (m/s) and seconds since.
    pub crash: Option<(crate::sim::world::Cause, f64, f64)>,
    /// Whether the engine runs, is starting or is shut down.
    pub engine: crate::sim::fdm::EngineState,
}

impl FlightData {
    /// The ground is a few seconds away (the HUD's PULL UP and its alarm).
    pub fn pull_up(&self) -> bool {
        if self.crash.is_some() {
            return false;
        }
        let impact = if self.climb < -1.0 {
            self.alt / -self.climb
        } else {
            f64::MAX
        };
        !self.on_ground && (impact < 6.0 || (self.alt < 60.0 && self.climb < -5.0) || self.terrain_ahead)
    }

    /// The cockpit alarm to sound, if any (pull up wins over stall).
    pub fn alarm(&self) -> crate::audio::Alarm {
        use crate::audio::Alarm;
        if !self.player || self.crash.is_some() {
            Alarm::None
        } else if self.pull_up() {
            Alarm::PullUp
        } else if self.stalled && !self.on_ground {
            Alarm::Stall
        } else {
            Alarm::None
        }
    }
}

#[derive(Default)]
pub struct Game {
    pub(super) team: bool,
    pub(super) act_seconds: f64,
    pub(super) display_number: u32,
    pub(super) jet: Option<super::jets::Jet>,
    pub world: Option<World>,
    world_key: Option<(usize, u32, usize, usize)>,
    pub rig: Rig,
    pub view: Option<View>,
    pub actions: Actions,
    /// Keys holding a `+` command, and the command.
    pub held: Vec<(u32, String)>,
    /// Keys pressed and released between the same two frames: released
    /// on the next one, so a quick tap acts for a frame and never sticks.
    pending_up: Vec<u32>,
    stick: (f64, f64, f64),
    pub throttle: f64,
    last_sim_ms: Option<f64>,
    last_pointer: Option<(f32, f32)>,
    pub photo: Option<Photo>,
    classic_last: Option<V3>,
    pad_prev: u32,
    pub pad: Option<Pad>,
    pub flight: FlightData,
    /// Wall-clock seconds of the last frame (camera smoothing).
    pub dt: f64,
    mode_prev: Option<usize>,
    /// `cam_mode` at the last sync (an explicit camera choice wins over
    /// the mode's default).
    cam_seen: Option<f64>,
    /// Where the camera watches a crash from (free flight).
    crash_cam: Option<V3>,
}

/// Rough half-length of a model (camera distances).
pub fn model_size(srf: &Srf) -> f64 {
    srf.bbox
        .iter()
        .map(|p| libm::sqrt(p.x * p.x + p.y * p.y + p.z * p.z))
        .fold(2.0, f64::max)
        * 0.8
}

pub fn view_posatt(v: &View) -> PosAtt {
    PosAtt {
        p: v.pos.pt(),
        a: v.att.angle(),
    }
}

/// The camera after a crash: it stops where it was (backed off to frame
/// the fireball), watches the smoke rise, and shakes with the blast.
fn crash_view(
    hold: &mut Option<V3>,
    last: Option<&View>,
    k: &crate::sim::world::Wreck,
    age: f64,
    terrain: bool,
) -> View {
    use crate::sim::math::v3;
    let ground = |x: f64, z: f64| {
        if terrain {
            crate::sim::terrain::height(x, z)
        } else {
            0.0
        }
    };
    let from = *hold.get_or_insert_with(|| {
        let prev = last.map_or(k.at + v3(0.0, 40.0, -150.0), |v| v.pos);
        let mut d = prev - k.at;
        d.y = 0.0;
        let dir = if d.len() < 1.0 { v3(0.0, 0.0, -1.0) } else { d.norm() };
        let dist = (prev - k.at).len().clamp(140.0, 420.0);
        let mut p = k.at + dir * dist;
        p.y = (prev.y.max(k.at.y + 25.0)).max(ground(p.x, p.z) + 20.0);
        p
    });
    let look = k.at + v3(0.0, 12.0 + (age * 5.0).min(60.0), 0.0);
    let f = (look - from).norm();
    let mut att = Frame::look(f, v3(0.0, 1.0, 0.0));
    let mut pos = from;
    // the blast: a hard jolt decaying over two seconds
    let amp = 2.5 * libm::exp(-age * 2.2);
    if amp > 0.01 {
        let n = |a: f64, b: f64| libm::sin(age * a + b) * libm::sin(age * a * 0.37 + b * 2.0);
        pos = pos + att.r * (amp * n(61.0, 0.3)) + att.u * (amp * n(53.0, 1.7));
        att = Frame::look(
            (look + att.r * (amp * 0.6 * n(47.0, 2.9)) - pos).norm(),
            v3(0.0, 1.0, 0.0),
        );
    }
    View {
        pos,
        att,
        fov: 55.0,
        hide_target: false,
    }
}

/// The world as scene parts for the GPU renderer.
pub(super) fn world_parts<'a>(
    w: &'a World,
    fb: &'a crate::flyby::FlyBy,
    view: &View,
    jet: Option<&'a super::jets::Jet>,
    gear: &'a super::gear::GearCache,
) -> SceneParts<'a> {
    let (models, field) = fb.models();
    let (smoke, vapor) = fb.smoke_classes();
    let mut aircraft = Vec::new();
    let mut smokes = Vec::new();
    for (i, p) in w.planes.iter().enumerate() {
        if !(i == 0 && view.hide_target) && p.wreck.is_none() {
            if let Some(m) = models.get(p.model) {
                // on the ground: wheels down (the engine's own jets have theirs)
                let m = match jet {
                    Some(j) => j.mesh(p.body.on_ground),
                    None if p.body.on_ground => gear.peek(m).unwrap_or(m),
                    None => m,
                };
                aircraft.push((m.as_ref(), p.pos_att(w.alpha)));
            }
        }
        smokes.push((smoke, &p.smoke, false));
        smokes.push((vapor, &p.vapor, true));
    }
    let focus = w.focus().map(|p| p.pose(w.alpha).0).unwrap_or_default();
    SceneParts {
        field,
        aircraft,
        eye: view_posatt(view),
        fov_tan: Some(libm::tan((view.fov * 0.5).to_radians())),
        smokes,
        time: w.time,
        draw: fb.draw,
        focus: focus.pt(),
    }
}

// Preserve direction across the dead zone and soften small corrections
// without losing full deflection at the rim.
fn flight_stick(x: f64, y: f64, dead: f64) -> (f64, f64) {
    let radius = libm::sqrt(x * x + y * y);
    if radius <= dead {
        return (0.0, 0.0);
    }
    let t = (radius.min(1.0) - dead) / (1.0 - dead);
    let gain = t * (0.55 + 0.45 * t * t) / radius;
    (x * gain, y * gain)
}

fn key_axis(value: f64, target: f64, dt: f64) -> f64 {
    let speed = if target == 0.0 { 14.0 } else { 6.0 };
    value + (target - value) * (1.0 - libm::exp(-dt * speed))
}

/// Keyboard deflection with flight assist: a held key builds up to full
/// deflection over ~0.6 s (a tap is a small correction, not a snap roll);
/// letting go or reversing centres it at once.
fn key_ramp(value: f64, target: f64, dt: f64) -> f64 {
    if target == 0.0 || value * target < 0.0 {
        let v = value * libm::exp(-dt * 14.0);
        return if target == 0.0 { v } else { 0.0 };
    }
    let start = if value == 0.0 { 0.15 * target } else { value };
    start + (target - start).clamp(-1.6 * dt, 1.6 * dt)
}

impl Engine {
    pub fn sim_mode(&self) -> usize {
        self.get("sim_mode") as usize
    }

    /// Run a `+action` / `-action` command (false if not one).
    pub(super) fn action_command(&mut self, cmd: &str) -> bool {
        let (on, name) = match cmd.as_bytes().first() {
            Some(b'+') => (true, &cmd[1..]),
            Some(b'-') => (false, &cmd[1..]),
            _ => return false,
        };
        self.game.actions.set(name, on)
    }

    /// Release every held `+` key (focus lost, menus opened).
    pub(super) fn release_held(&mut self) {
        for (_, cmd) in std::mem::take(&mut self.game.held) {
            let minus = format!("-{}", &cmd[1..]);
            self.exec(&minus);
        }
        self.game.actions = Actions::default();
        self.game.pending_up.clear();
    }

    /// Keys released this frame end their `+` commands.
    pub(super) fn handle_key_ups(&mut self, input: &Input) {
        if input.focus_lost {
            self.release_held();
            return;
        }
        let mut ups = std::mem::take(&mut self.game.pending_up);
        for &vk in &input.keys_up {
            if input.keys.contains(&vk) {
                self.game.pending_up.push(vk);
            } else {
                ups.push(vk);
            }
        }
        for vk in ups {
            if let Some(i) = self.game.held.iter().position(|(k, _)| *k == vk) {
                let (_, cmd) = self.game.held.remove(i);
                let minus = format!("-{}", &cmd[1..]);
                self.exec(&minus);
            }
        }
    }

    /// A bound key went down: `+` commands are held until it goes up.
    pub(super) fn press_bound(&mut self, vk: u32, cmd: &str) {
        if cmd.starts_with('+') && !cmd.contains(';') {
            if self.game.held.iter().any(|(k, _)| *k == vk) {
                return; // auto-repeat
            }
            self.game.held.push((vk, cmd.to_string()));
        }
        self.in_bind = true;
        self.exec(cmd);
        self.in_bind = false;
    }

    /// Gamepad buttons (edges) and the photo-mode / menu shortcuts.
    pub(super) fn handle_pad(&mut self, input: &Input) {
        self.game.pad = input.pad;
        let Some(pad) = input.pad else {
            self.game.pad_prev = 0;
            return;
        };
        let pressed = pad.buttons & !self.game.pad_prev;
        self.game.pad_prev = pad.buttons;
        if pressed & PAD_START != 0 {
            self.exec("gamemenu");
        }
        if self.ui_modal() {
            return;
        }
        if pressed & PAD_A != 0 {
            self.exec("smoke");
        }
        if pressed & PAD_Y != 0 {
            self.exec("incrementvar cam_mode 0 5 1");
        }
        if pressed & PAD_X != 0 {
            self.exec("nextshow");
        }
        if pressed & PAD_BACK != 0 {
            self.exec("photomode");
        }
    }

    /// Menus, options or the console are up (flight input goes to them).
    pub(super) fn ui_modal(&self) -> bool {
        self.shell.menu_open || self.shell.options.is_some() || self.shell.console_open
    }

    pub(super) fn next_display(&mut self) {
        if self.game.team {
            self.game.display_number = self.game.display_number.wrapping_add(1);
        }
        self.game.team = !self.game.team;
        self.game.act_seconds = 0.0;
    }

    /// (Re)build the world when the mode, seed, formation or aircraft
    /// changes.
    pub(super) fn sync_world(&mut self) {
        let mode = if self.sim_mode() == 1 {
            2
        } else {
            usize::from(self.game.team)
        };
        let cam_now = self.get("cam_mode");
        if self.game.mode_prev.unwrap_or(0) != mode {
            {
                // each mode has its natural camera, unless one was chosen
                // along with the mode (`sim_mode flight; cam_mode cockpit`)
                let cam = match mode {
                    1 => "director",
                    2 => "chase",
                    _ => "tower",
                };
                let change_act = mode != 2 && matches!(self.game.mode_prev, Some(0 | 1));
                if !change_act && self.game.cam_seen.unwrap_or(0.0) == cam_now {
                    self.set("cam_mode", cam);
                }
                if mode == 0 && self.game.mode_prev.is_some() {
                    // the original show restarts (its clock has moved on)
                    self.fb.skip_show();
                }
                self.game.rig.reset();
            }
        }
        self.game.mode_prev = Some(mode);
        self.game.cam_seen = Some(self.get("cam_mode"));
        if mode == 0 {
            self.game.jet = None;
            self.game.world = None;
            self.game.world_key = None;
            return;
        }
        let key = (
            mode,
            self.seed,
            self.get("sim_formation") as usize,
            self.get("sim_aircraft") as usize,
        );
        let terrain = self.terrain_on();
        if let Some(w) = &mut self.game.world {
            w.terrain = terrain;
        }
        if self.game.world_key == Some(key) && self.game.world.is_some() {
            return;
        }
        let choice = AIRCRAFT_CHOICES[key.3];
        self.game.jet = super::jets::build(choice);
        let airframe = self.game.jet.as_ref().map_or(choice, |j| j.trainer);
        let model = crate::assets::AIRCRAFT
            .iter()
            .position(|(m, _)| *m == airframe)
            .filter(|&m| m != HANGAR);
        let wm = if mode == 2 {
            WorldMode::FreeFlight
        } else {
            WorldMode::AirShow
        };
        let wingmen = if mode == 1 { key.2 } else { 0 };
        let seed = if mode == 1 {
            self.seed.wrapping_add(self.game.display_number)
        } else {
            self.seed
        };
        let mut w = World::new(wm, seed as u64, model, wingmen);
        w.terrain = terrain;
        self.game.throttle = w.input.throttle;
        self.game.world = Some(w);
        self.game.world_key = Some(key);
        self.game.last_sim_ms = None;
        self.game.rig.reset();
        if mode == 2 {
            self.place_player();
        }
    }

    /// Put the player at the `sim_start` position (free flight).
    pub(super) fn place_player(&mut self) {
        use crate::sim::math::v3;
        let start = START_POSITIONS[(self.get("sim_start") as usize).min(START_POSITIONS.len() - 1)];
        let Some(w) = &mut self.game.world else { return };
        if w.mode != WorldMode::FreeFlight {
            return;
        }
        let throttle = match start {
            "runway" | "cold" => {
                w.spawn_on_runway();
                0.0
            }
            "approach" => {
                // 4 km out on the main runway's extended centreline, on
                // a 3-degree glide path, heading north
                w.goto(v3(92.81, 210.0, -5390.0), 0.0);
                0.45
            }
            "mountains" => {
                // up the valley towards the Grand Teton
                let (x, z) = (-3000.0, 6000.0);
                w.goto(v3(x, crate::sim::terrain::height(x, z) + 900.0, z), 0.0);
                0.75
            }
            _ => {
                w.respawn();
                0.7
            }
        };
        if let Some(p) = w.planes.first_mut() {
            p.body.spool = throttle;
            if start == "cold" {
                p.body.engine = crate::sim::fdm::EngineState::Off;
            }
            p.prev = p.body;
        }
        w.input.throttle = throttle;
        self.game.throttle = throttle;
        self.game.rig.reset();
    }

    /// Stick, rudder and throttle from held keys and the gamepad.
    fn controls(&mut self, dt: f64) -> Controls {
        let a = self.game.actions;
        let modal = self.ui_modal() || self.game.photo.is_some();
        let free_cam = self.get("cam_mode") as usize == 4;
        let key = |p: bool, n: bool| -> f64 {
            if modal || free_cam {
                0.0
            } else {
                (p as i32 - n as i32) as f64
            }
        };
        let (sp, sr, sy) = self.game.stick;
        let assist = self.on("sim_assist");
        let axis = if assist { key_ramp } else { key_axis };
        let mut pitch = axis(sp, key(a.pitch_up, a.pitch_down), dt);
        let mut roll = axis(sr, key(a.roll_right, a.roll_left), dt);
        let rudder = self.game.pad.filter(|_| !modal).map_or(0.0, |p| {
            ((p.buttons & PAD_RB != 0) as i32 - (p.buttons & PAD_LB != 0) as i32) as f64
        });
        let yaw = key_axis(
            sy,
            if rudder != 0.0 {
                rudder
            } else {
                key(a.yaw_right, a.yaw_left)
            },
            dt,
        );
        self.game.stick = (pitch, roll, yaw);
        let mut thr = self.game.throttle;
        if !modal {
            thr += (a.throttle_up as i32 - a.throttle_down as i32) as f64 * 0.6 * dt;
        }
        let mut brake = a.brake && !modal;
        if let (Some(p), false) = (self.game.pad, modal) {
            let dz = self.get("joy_deadzone");
            let inv = if self.on("joy_invert") { -1.0 } else { 1.0 };
            let (px, py) = flight_stick(p.lx as f64, p.ly as f64, dz);
            if px != 0.0 {
                roll = px;
            }
            if py != 0.0 {
                pitch = py * inv;
            }
            thr += (p.rt as f64 - p.lt as f64) * 0.7 * dt;
            brake |= p.buttons & PAD_B != 0;
        }
        self.game.throttle = thr.clamp(0.0, 1.0);
        // Flight assist: with no roll input the wings come back level from
        // gentle banks (not from steep turns or inverted flight).
        let f = &self.game.flight;
        let mut roll_cmd = roll;
        if assist && !modal && f.player && !f.on_ground && roll.abs() < 0.02 && f.bank.abs() < 75.0 {
            roll_cmd = (-f.bank.to_radians() * 0.8).clamp(-0.4, 0.4);
        }
        Controls {
            pitch,
            roll: roll_cmd,
            yaw,
            throttle: self.game.throttle,
            brake,
            g: None,
        }
    }

    /// Camera input: mouse drag and wheel (outside the menus), the right
    /// stick, and held keys for the free camera.
    fn camera_input(&mut self, input: &Input, dt: f64) -> camera::Input {
        let mut ci = camera::Input::default();
        let modal = self.ui_modal();
        let last = self.game.last_pointer.replace(input.pointer);
        let sens = self.get("m_sensitivity");
        // (not while a HUD overlay is being dragged)
        if !modal && input.down && !input.pressed && self.ui.active.is_none() {
            if let Some((lx, ly)) = last {
                let (dx, dy) = ((input.pointer.0 - lx) as f64, (input.pointer.1 - ly) as f64);
                let s = 0.0045 * sens / self.pixel_ratio.max(0.5) as f64;
                ci.look = (dx * s, -dy * s);
                ci.active |= dx != 0.0 || dy != 0.0;
            }
        }
        if !modal && input.wheel != 0.0 {
            ci.zoom = input.wheel as f64;
            ci.active = true;
        }
        if let (Some(p), false) = (self.game.pad, modal) {
            let r = 2.2 * dt * sens;
            if p.rx.abs() > 0.15 || p.ry.abs() > 0.15 {
                ci.look.0 += p.rx as f64 * r;
                ci.look.1 -= p.ry as f64 * r;
                ci.active = true;
            }
        }
        if self.get("cam_mode") as usize == 4 && !modal {
            let a = self.game.actions;
            let ax = |p: bool, n: bool| (p as i32 - n as i32) as f64;
            ci.travel = v3(
                ax(a.roll_right, a.roll_left),
                ax(a.yaw_right, a.yaw_left),
                ax(a.pitch_down, a.pitch_up),
            );
            if let Some(p) = self.game.pad {
                ci.travel.x += p.lx as f64;
                ci.travel.z -= p.ly as f64;
            }
            ci.active |= ci.travel.len() > 0.0;
        }
        ci
    }

    /// The simulator's frame: advance the world, place the camera, draw
    /// with the software renderer when the GPU is not used.  Returns false
    /// in Classic mode (the ported show runs instead).
    /// This frame's sound: every aircraft heard from the camera.
    pub(super) fn update_audio(&mut self, wall_dt: f64) {
        use crate::audio::{mix, Emitter, Listener};
        let master = if self.get("snd_enable") != 0.0
            && !self.paused()
            && !self.sim.menu_paused
            && self.showroom_since.is_none()
        {
            self.get("snd_volume") as f32
        } else {
            0.0
        };
        // positions first (listener last), velocities from the tracker
        // where the simulation has none
        let mut emitters: Vec<Emitter> = Vec::new();
        let ear_att;
        let ear_pos;
        match (&self.game.world, &self.game.view) {
            (Some(w), Some(view)) => {
                let focus = w.focus().map(|p| p as *const _);
                for p in w.planes.iter().filter(|p| p.wreck.is_none()) {
                    let (pos, att) = p.pose(w.alpha);
                    emitters.push(Emitter {
                        pos,
                        vel: p.body.vel,
                        fwd: att.f,
                        power: p.body.spool,
                        core: p.body.engine.core(),
                        inside: view.hide_target && focus == Some(p as *const _),
                    });
                }
                ear_pos = view.pos;
                ear_att = view.att;
            }
            (Some(_), None) => {
                self.audio = Default::default();
                return;
            }
            (None, _) => {
                let eye = self.fb.eye_override.unwrap_or_else(|| self.fb.eye());
                ear_pos = V3::from_pt(&eye.p);
                ear_att = Frame::from_angle(&eye.a);
                if let Some((pa, _)) = self.fb.drawn_pose() {
                    let att = Frame::from_angle(&pa.a);
                    emitters.push(Emitter {
                        pos: V3::from_pt(&pa.p),
                        vel: V3::default(),
                        fwd: att.f,
                        power: 0.8,
                        core: 1.0,
                        inside: false,
                    });
                }
            }
        }
        let classic = self.game.world.is_none();
        let mut pts: Vec<V3> = emitters.iter().map(|e| e.pos).collect();
        pts.push(ear_pos);
        let vel = self.audio_track.velocities(&pts, wall_dt);
        if classic {
            for (e, v) in emitters.iter_mut().zip(&vel) {
                e.vel = *v;
            }
        }
        let ear = Listener {
            pos: ear_pos,
            vel: *vel.last().unwrap(),
            att: ear_att,
        };
        self.audio = mix(&ear, &emitters, master, self.game.world.is_some());
        if let Some(w) = &self.game.world {
            self.audio.alarm = self.game.flight.alarm();
            // a new wreck sets off the boom (an id per crash)
            if let Some(k) = w.focus().and_then(|p| p.wreck) {
                if w.time - k.time < 0.5 {
                    self.audio.boom = ((k.time * 120.0) as u32).wrapping_add(1);
                }
            }
        }
    }

    pub(super) fn game_frame(&mut self, input: &Input, wall_dt: f64, gpu: bool) -> bool {
        self.game.dt = wall_dt;
        let controls = self.controls(wall_dt);
        let ci = self.camera_input(input, wall_dt);
        let cam = CamMode::from_index(self.get("cam_mode") as usize);
        let fov_override = self.get("cam_fov");
        let sim_ms = self.sim.at((self.now)());
        let dt = match self.game.last_sim_ms.replace(sim_ms) {
            Some(prev) => ((sim_ms - prev) / 1000.0).max(0.0),
            None => 0.0,
        };
        if self.game.world.is_none() {
            self.classic_camera(cam, &ci, wall_dt, dt, fov_override);
            return false;
        }
        let w = self.game.world.as_mut().unwrap();
        w.input = controls;
        w.advance(dt);
        let wrecked = w.focus().is_some_and(|p| p.wreck.is_some());
        for e in std::mem::take(&mut w.events) {
            // (the crash screen says it for the player)
            if !wrecked {
                self.toast = Some((e.clone(), (self.now)()));
            }
            self.print(&e, Tone::Warn);
        }
        let w = self.game.world.as_ref().unwrap();
        let Some(plane) = w.focus() else { return true };
        let (pos, att) = plane.pose(w.alpha);
        let (models, _) = self.fb.models();
        let mut size = self
            .game
            .jet
            .as_ref()
            .map(|j| &j.model)
            .or_else(|| models.get(plane.model))
            .map(|m| model_size(m))
            .unwrap_or(8.0);
        // a formation is framed as a whole (the chase camera still sits
        // behind the leader)
        let mut center = pos;
        if w.planes.len() > 1 && cam != CamMode::Chase && cam != CamMode::Cockpit {
            let n = w.planes.len() as f64;
            center = w.planes.iter().fold(V3::default(), |a, p| a + p.pose(w.alpha).0) * (1.0 / n);
            let spread = w
                .planes
                .iter()
                .map(|p| (p.pose(w.alpha).0 - center).len())
                .fold(0.0, f64::max);
            size = size.max(spread * 0.9);
        }
        let target = Target {
            pos: center,
            vel: plane.body.vel,
            att,
            size,
        };
        let mut view = self.game.rig.update(cam, &target, (CROWD, None), wall_dt, dt, &ci);
        if fov_override > 0.0 {
            view.fov = fov_override;
        }
        if let Some(k) = plane.wreck {
            view = crash_view(
                &mut self.game.crash_cam,
                self.game.view.as_ref(),
                &k,
                w.time - k.time,
                w.terrain,
            );
        } else {
            self.game.crash_cam = None;
        }
        self.game.view = Some(view);
        let terrain_ahead = w.terrain
            && (1..=8).any(|t| {
                let p = plane.body.pos + plane.body.vel * t as f64;
                p.y < crate::sim::terrain::height(p.x, p.z) + 30.0
            });
        self.game.flight = FlightData {
            speed: plane.air.speed,
            alt: plane.body.pos.y,
            climb: plane.air.climb,
            nz: plane.air.nz,
            alpha: plane.air.alpha,
            throttle: plane.body.spool,
            mach: plane.air.mach,
            heading: Frame::heading_deg(att.f),
            pitch: att.pitch().to_degrees(),
            bank: att.bank().to_degrees(),
            on_ground: plane.body.on_ground,
            stalled: plane.air.stalled,
            smoke: plane.smoke_on,
            terrain_ahead,
            player: matches!(plane.pilot, Pilot::Player),
            vel_dir: plane.body.vel.norm(),
            nose: att,
            crash: plane.wreck.map(|k| (k.cause, k.vel.len(), w.time - k.time)),
            engine: plane.body.engine,
        };
        if !gpu {
            let eye = view_posatt(&view);
            let tan = libm::tan((view.fov * 0.5).to_radians());
            let objects: Vec<(usize, PosAtt)> = w
                .planes
                .iter()
                .enumerate()
                .filter(|(i, p)| !(*i == 0 && view.hide_target) && p.wreck.is_none())
                .map(|(_, p)| (p.model, p.pos_att(w.alpha)))
                .collect();
            let trails: Vec<_> = w
                .planes
                .iter()
                .flat_map(|p| [(&p.smoke, false), (&p.vapor, true)])
                .collect();
            let time = w.time;
            // draw_external resolves indices through the port's model table.
            // Scope the substitution to this draw so user imports survive.
            let saved = self.game.jet.as_ref().map(|_| models[plane.model].clone());
            if let Some(jet) = &self.game.jet {
                self.fb.set_model(plane.model, jet.mesh(plane.body.on_ground).clone());
            }
            self.fb.draw_external(&eye, tan, &objects, &trails, time);
            if let Some(saved) = saved {
                self.fb.set_model(plane.model, saved);
            }
        }
        true
    }

    /// Engine cameras over the original show (Classic mode).  The tower
    /// camera is the original's own view, untouched.
    fn classic_camera(&mut self, cam: CamMode, ci: &camera::Input, wall_dt: f64, sim_dt: f64, fov_override: f64) {
        let pose = self.fb.pose().map(|(pa, m)| (pa, model_size(m)));
        let Some((pa, size)) = pose else {
            self.fb.eye_override = None;
            self.fb.fov_tan = None;
            self.fb.hide_aircraft = false;
            return;
        };
        let pos = V3::from_pt(&pa.p);
        let att = Frame::from_angle(&pa.a);
        let jumped = self.game.classic_last.map(|l| (l - pos).len() > 150.0).unwrap_or(true);
        if jumped {
            self.game.rig.reset();
        }
        self.game.classic_last = Some(pos);
        self.game.flight = FlightData {
            speed: 100.0,
            alt: pos.y,
            nz: 1.0,
            throttle: 1.0,
            mach: 100.0 / 340.0,
            heading: Frame::heading_deg(att.f),
            pitch: att.pitch().to_degrees(),
            bank: att.bank().to_degrees(),
            smoke: true,
            vel_dir: att.f,
            nose: att,
            ..FlightData::default()
        };
        if cam == CamMode::Tower && fov_override <= 0.0 && self.game.photo.is_none() {
            self.fb.eye_override = None;
            self.fb.fov_tan = None;
            self.fb.hide_aircraft = false;
            let eye = self.fb.eye();
            let mut v = View {
                pos: V3::from_pt(&eye.p),
                att: Frame::look(pos - V3::from_pt(&eye.p), v3(0.0, 1.0, 0.0)),
                fov: (2.0 * libm::atan(1.41421356 / 4.0)).to_degrees(),
                hide_target: false,
            };
            v.att.orthonormalize();
            self.game.view = Some(v);
            self.game.rig.last = Some(v);
            return;
        }
        let target = Target {
            pos,
            vel: att.f * 100.0,
            att,
            size,
        };
        let tower = V3::from_pt(&self.fb.eye().p);
        let mut view = self.game.rig.update(cam, &target, (tower, None), wall_dt, sim_dt, ci);
        if fov_override > 0.0 {
            view.fov = fov_override;
        }
        self.fb.eye_override = Some(view_posatt(&view));
        self.fb.fov_tan = Some(libm::tan((view.fov * 0.5).to_radians()));
        self.fb.hide_aircraft = view.hide_target;
        self.game.view = Some(view);
    }

    /// Enter or leave photo mode.
    pub(super) fn toggle_photo(&mut self) {
        match self.game.photo.take() {
            Some(p) => {
                self.set_index_by_name("cam_mode", p.cam);
                self.set_paused(p.paused);
            }
            None => {
                let cam = self.get("cam_mode");
                self.game.photo = Some(Photo {
                    cam,
                    paused: self.sim.paused,
                    panel: true,
                });
                self.set_paused(true);
                // orbit from wherever the camera is now
                if let (Some(v), Some(t)) = (self.game.view, self.focus_point()) {
                    let d = v.pos - t;
                    let dist = d.len().clamp(4.0, 3000.0);
                    self.game.rig.orbit_dist = dist;
                    self.game.rig.orbit_yaw = libm::atan2(d.x, d.z);
                    self.game.rig.orbit_pitch = libm::asin((d.y / dist).clamp(-1.0, 1.0));
                }
                if !matches!(cam as usize, 3 | 4) {
                    self.set("cam_mode", "orbit");
                }
            }
        }
    }

    /// What the camera follows.
    pub fn focus_point(&self) -> Option<V3> {
        match &self.game.world {
            Some(w) => w.focus().map(|p| p.pose(w.alpha).0),
            None => self.fb.pose().map(|(pa, _)| V3::from_pt(&pa.p)),
        }
    }

    /// Where the followed aircraft is and what it is doing.
    pub fn telemetry(&self) -> crate::flyby::Telemetry {
        let Some(w) = &self.game.world else {
            let mut t = self.fb.telemetry();
            if let (Some(v), Some(p)) = (self.game.view, self.focus_point()) {
                t.range = (p - v.pos).len();
            }
            return t;
        };
        let Some(p) = w.focus() else {
            return self.fb.telemetry();
        };
        let (pos, att) = p.pose(w.alpha);
        let signed = |d: f64| if d > 180.0 { d - 360.0 } else { d };
        crate::flyby::Telemetry {
            aircraft: self.game.jet.as_ref().map_or(p.name(), |j| j.name).to_string(),
            maneuver: w.maneuver_name().to_string(),
            position: pos.pt(),
            heading: Frame::heading_deg(att.f),
            pitch: signed(att.pitch().to_degrees()),
            bank: signed(att.bank().to_degrees()),
            range: self.game.view.map(|v| (pos - v.pos).len()).unwrap_or(0.0),
            show_time: w.time,
            smoke_nodes: p.smoke.n_pth,
        }
    }

    pub fn photo_mode(&self) -> bool {
        self.game.photo.is_some()
    }

    fn set_index_by_name(&mut self, name: &str, v: f64) {
        if let Some(i) = self.cvar_index(name) {
            self.set_index(i, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick_preserves_diagonals_and_softens_center() {
        assert_eq!(flight_stick(0.05, 0.05, 0.12), (0.0, 0.0));
        assert_eq!(flight_stick(-1.0, 0.0, 0.12), (-1.0, 0.0));
        let (x, y) = flight_stick(0.6, 0.8, 0.12);
        assert!((x - 0.6).abs() + (y - 0.8).abs() < 1e-9);
        assert!(flight_stick(0.5, 0.0, 0.0).0 < 0.4);
        let tap = key_axis(0.0, 1.0, 0.1);
        assert!(key_axis(tap, 0.0, 0.1) < tap * 0.3);
    }

    #[test]
    fn aircraft_choices_name_real_models() {
        for n in &AIRCRAFT_CHOICES[1..] {
            if let Some(jet) = super::super::jets::build(n) {
                assert!(jet.model.p.len() > 1000);
                assert!(jet.model.v.iter().all(|v| V3::from_pt(&v.n).len() > 0.99));
                assert!(crate::assets::AIRCRAFT.iter().any(|(m, _)| *m == jet.trainer));
                continue;
            }
            assert!(crate::assets::AIRCRAFT.iter().any(|(m, _)| m == n), "{n}");
        }
        assert_eq!(AIRCRAFT_CHOICES.len(), crate::assets::AIRCRAFT.len() + 2);
    }
}
