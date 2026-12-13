//! The simulated world: aircraft flying the flight model at a fixed 120 Hz
//! step, flown by the player or by AI pilots, with smoke and vapour trails.
//! Rendering interpolates between the last two steps, so motion is smooth
//! at any frame rate and the simulation is the same at any frame rate.

use super::fdm::{airframe, AirData, Airframe, Body, Controls, Event};
use super::math::{v3, Frame, V3};
use super::pilot::{parse, Autopilot, Maneuver, Op, BUILTIN};
use crate::aurora::smoke::SmokeInst;
use crate::impulse::types::PosAtt;

/// Simulation step (seconds).
pub const STEP: f64 = 1.0 / 120.0;
/// Smoke nodes are added every this many steps (30 Hz).
const SMOKE_EVERY: u64 = 4;
/// The hangar is in the original's aircraft list; it does not fly.
pub const HANGAR: usize = 12;
/// Display teams (model indices: ANGELS, THUNDER, T4BLUE, T2BLUE, F86BLUE).
pub const TEAMS: [usize; 5] = [1, 21, 20, 18, 11];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// AI pilots fly an air show.
    AirShow,
    /// The player flies.
    FreeFlight,
}

#[derive(Clone, Debug)]
pub enum Pilot {
    Player,
    Ai(Box<Autopilot>),
    /// Holds a formation slot (body-axis offset from the leader).
    Wing(V3),
}

/// Why the player's aircraft was lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Flew into the ground.
    Ground,
    /// Touched down too hard, too steep or banked.
    HardLanding,
    /// Flew into a mountainside.
    Terrain,
}

impl Cause {
    pub fn text(self) -> &'static str {
        match self {
            Cause::Ground => "Flew into the ground",
            Cause::HardLanding => "Hard landing",
            Cause::Terrain => "Flew into the mountains",
        }
    }
}

/// The player's crashed aircraft: it stays where it hit, burning, until
/// the player flies again.
#[derive(Clone, Copy, Debug)]
pub struct Wreck {
    /// Impact point (on the ground or the mountainside).
    pub at: V3,
    /// Velocity at impact (m/s).
    pub vel: V3,
    /// World time of the impact (`World::time`).
    pub time: f64,
    pub cause: Cause,
}

pub struct Plane {
    /// Index into `assets::AIRCRAFT`.
    pub model: usize,
    pub airframe: Airframe,
    pub body: Body,
    pub prev: Body,
    pub air: AirData,
    pub controls: Controls,
    pub pilot: Pilot,
    pub smoke: SmokeInst,
    pub vapor: SmokeInst,
    pub smoke_on: bool,
    vapor_on: bool,
    smoking: bool,
    /// Crashed (free flight's player only): frozen until a respawn.
    pub wreck: Option<Wreck>,
}

impl Plane {
    fn new(model: usize, body: Body, pilot: Pilot) -> Plane {
        let name = crate::assets::AIRCRAFT.get(model).map(|(n, _)| *n).unwrap_or("F16");
        Plane {
            model,
            airframe: airframe(name),
            body,
            prev: body,
            air: body.air_data(),
            controls: Controls::default(),
            pilot,
            smoke: SmokeInst::new(1200, 100),
            vapor: SmokeInst::new(120, 10),
            smoke_on: false,
            vapor_on: false,
            smoking: false,
            wreck: None,
        }
    }

    /// The pose to draw, `alpha` of the way from the previous step.
    pub fn pose(&self, alpha: f64) -> (V3, Frame) {
        (
            self.prev.pos.lerp(self.body.pos, alpha),
            self.prev.att.lerp(&self.body.att, alpha),
        )
    }

    pub fn pos_att(&self, alpha: f64) -> PosAtt {
        let (p, f) = self.pose(alpha);
        PosAtt {
            p: p.pt(),
            a: f.angle(),
        }
    }

    pub fn name(&self) -> &'static str {
        crate::assets::AIRCRAFT.get(self.model).map(|(n, _)| *n).unwrap_or("?")
    }
}

/// Simple deterministic generator (xorshift64*).
#[derive(Clone, Copy, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() >> 33) as usize % n.max(1)
    }
}

pub struct World {
    pub mode: Mode,
    pub planes: Vec<Plane>,
    /// Simulation time (seconds).
    pub time: f64,
    acc: f64,
    /// Interpolation between the last two steps (0..1).
    pub alpha: f64,
    tick: u64,
    rng: Rng,
    pub maneuvers: Vec<Maneuver>,
    /// The manoeuvre being flown (air show), as an index into `maneuvers`.
    pub current: Option<usize>,
    last: Option<usize>,
    /// Messages for the HUD ("Crashed" ...).
    pub events: Vec<String>,
    /// The player's controls (set by the engine every frame).
    pub input: Controls,
    pub player_smoke: bool,
    /// The mountains around the field are solid (`sim::terrain`).
    pub terrain: bool,
}

/// Formation slots in units of the airframe's size: left and right wing,
/// slot, then outer left and right.
const SLOTS: [(f64, f64, f64); 5] = [
    (-1.5, -0.25, -1.5),
    (1.5, -0.25, -1.5),
    (0.0, -0.5, -3.0),
    (-3.0, -0.5, -3.0),
    (3.0, -0.5, -3.0),
];

impl World {
    /// A new world.  `model` picks the aircraft (None = random); `wingmen`
    /// is the formation size behind the leader (air show only).
    pub fn new(mode: Mode, seed: u64, model: Option<usize>, wingmen: usize) -> World {
        let mut rng = Rng::new(seed);
        let n = crate::assets::AIRCRAFT.len();
        let model = model.filter(|&m| m < n && m != HANGAR).unwrap_or_else(|| {
            if wingmen > 0 {
                TEAMS[rng.below(TEAMS.len())]
            } else {
                let mut m = rng.below(n - 1);
                if m >= HANGAR {
                    m += 1;
                }
                m
            }
        });
        let mut w = World {
            mode,
            planes: Vec::new(),
            time: 0.0,
            acc: 0.0,
            alpha: 1.0,
            tick: 0,
            rng,
            maneuvers: parse(BUILTIN).unwrap_or_default(),
            current: None,
            last: None,
            events: Vec::new(),
            input: Controls::default(),
            player_smoke: false,
            terrain: false,
        };
        let a = airframe(crate::assets::AIRCRAFT[model].0);
        match mode {
            Mode::FreeFlight => {
                let body = Body::flying(v3(0.0, 350.0, -2500.0), Frame::default(), a.show_speed);
                let mut p = Plane::new(model, body, Pilot::Player);
                p.body.spool = 0.7;
                w.input.throttle = 0.7;
                w.planes.push(p);
            }
            Mode::AirShow => {
                let body = Body::flying(v3(0.0, 300.0, -2200.0), Frame::default(), a.show_speed);
                let ap = Autopilot::new(Vec::new(), 300.0, a.show_speed);
                w.planes.push(Plane::new(model, body, Pilot::Ai(Box::new(ap))));
                for s in SLOTS.iter().take(wingmen.min(SLOTS.len())) {
                    let off = v3(s.0, s.1, s.2) * a.size;
                    let mut b = body;
                    b.pos += off;
                    w.planes.push(Plane::new(model, b, Pilot::Wing(off)));
                }
            }
        }
        w
    }

    /// Add manoeuvres (text in the `maneuvers.txt` format).
    pub fn load_maneuvers(&mut self, text: &str) -> Result<usize, String> {
        let more = parse(text)?;
        let n = more.len();
        for m in more {
            match self.maneuvers.iter_mut().find(|x| x.name == m.name) {
                Some(x) => *x = m,
                None => self.maneuvers.push(m),
            }
        }
        Ok(n)
    }

    /// The plane the cameras follow: the player, else the leader.
    pub fn focus(&self) -> Option<&Plane> {
        self.planes.first()
    }

    pub fn maneuver_name(&self) -> &str {
        match (self.mode, self.current) {
            (Mode::FreeFlight, _) => "Free flight",
            (_, Some(i)) => self.maneuvers.get(i).map(|m| m.name.as_str()).unwrap_or(""),
            _ => "Repositioning",
        }
    }

    /// Run the simulation forward by `dt` seconds of simulation time.
    pub fn advance(&mut self, dt: f64) {
        self.acc += dt.clamp(0.0, 0.25);
        while self.acc >= STEP {
            self.acc -= STEP;
            self.step();
        }
        self.alpha = (self.acc / STEP).clamp(0.0, 1.0);
    }

    /// Fly the air show's next manoeuvre now.
    pub fn next_maneuver(&mut self) {
        if let Some(Plane {
            pilot: Pilot::Ai(ap), ..
        }) = self.planes.first_mut()
        {
            ap.idx = ap.ops.len();
        }
    }

    /// Start a named manoeuvre (air show).
    pub fn fly_maneuver(&mut self, name: &str) -> bool {
        let Some(i) = self.maneuvers.iter().position(|m| m.name.eq_ignore_ascii_case(name)) else {
            return false;
        };
        self.start_maneuver(i);
        true
    }

    fn start_maneuver(&mut self, i: usize) {
        let Some(lead) = self.planes.first() else { return };
        let m = &self.maneuvers[i];
        let a = lead.airframe;
        let speed = if m.entry_speed > 0.0 {
            m.entry_speed
        } else {
            a.show_speed
        };
        let alt = m.entry_alt.max(200.0);
        // fly back to the display centre at the entry height and speed,
        // then settle them before starting
        let mut ops = vec![Op::Smoke(false), Op::Return];
        if (lead.body.pos.y - alt).abs() > 60.0 {
            ops.push(Op::Alt(alt));
        }
        ops.push(Op::Speed(speed));
        ops.extend(m.ops.iter().copied());
        ops.push(Op::Smoke(false));
        let mut ap = Autopilot::new(ops, alt, speed);
        ap.throttle = 0.95;
        self.planes[0].pilot = Pilot::Ai(Box::new(ap));
        self.current = Some(i);
        self.last = Some(i);
    }

    fn step(&mut self) {
        self.tick += 1;
        self.time += STEP;
        // the show: when the leader's programme ends, pick another
        if self.mode == Mode::AirShow && !self.maneuvers.is_empty() {
            let done = matches!(&self.planes.first(), Some(Plane { pilot: Pilot::Ai(ap), .. }) if ap.done());
            if done {
                let n = self.maneuvers.len();
                let mut i = self.rng.below(n);
                if Some(i) == self.last && n > 1 {
                    i = (i + 1 + self.rng.below(n - 1)) % n;
                }
                self.start_maneuver(i);
            }
        }
        let input = self.input;
        let player_smoke = self.player_smoke;
        let mut leader: Option<Body> = None;
        let mut crashed: Vec<(usize, Cause)> = Vec::new();
        for (idx, p) in self.planes.iter_mut().enumerate() {
            p.prev = p.body;
            if p.wreck.is_some() {
                p.smoke_on = false;
                continue;
            }
            match &mut p.pilot {
                Pilot::Player => {
                    p.controls = input;
                    p.smoke_on = player_smoke;
                }
                Pilot::Ai(ap) => {
                    p.controls = ap.fly(&p.body, &p.airframe, &p.air, STEP);
                    p.smoke_on = ap.smoke;
                }
                Pilot::Wing(off) => {
                    // rigid formation: the leader's pose, offset in its axes
                    if let Some(l) = leader {
                        let mut b = l;
                        b.pos = l.pos + l.att.to_world(*off);
                        p.body = b;
                        p.air = l.air_data();
                        p.controls = Controls::default();
                    }
                    continue;
                }
            }
            let before = p.body;
            let (air, ev) = p.body.step(&p.airframe, &p.controls, STEP);
            p.air = air;
            if self.terrain && p.body.pos.y < super::terrain::height(p.body.pos.x, p.body.pos.z) + 1.0 {
                crashed.push((idx, Cause::Terrain));
            } else if ev == Event::Crash {
                // a gentle descent that went wrong is a landing
                let landing = before.vel.y > -12.0 && before.att.pitch() > -0.35;
                crashed.push((idx, if landing { Cause::HardLanding } else { Cause::Ground }));
            }
            if idx == 0 {
                leader = Some(p.body);
            }
        }
        // wingmen follow the leader's smoke and vapour
        let lead_smoke = self.planes.first().map(|p| p.smoke_on).unwrap_or(false);
        let lead_nz = self.planes.first().map(|p| p.air.nz).unwrap_or(1.0);
        for p in self.planes.iter_mut() {
            if let Pilot::Wing(_) = p.pilot {
                p.smoke_on = lead_smoke;
                p.air.nz = lead_nz;
            }
        }
        for (i, cause) in crashed {
            self.crash(i, cause);
        }
        let t = self.time;
        let add = self.tick.is_multiple_of(SMOKE_EVERY);
        for p in self.planes.iter_mut() {
            let pa = PosAtt {
                p: p.body.pos.pt(),
                a: p.body.att.angle(),
            };
            trail(&mut p.smoke, &mut p.smoking, p.smoke_on, add, &pa, t);
            let vapor = p.air.nz > p.airframe.g_limit * 0.55 && p.air.speed > 60.0;
            trail(&mut p.vapor, &mut p.vapor_on, vapor, add, &pa, t);
        }
    }

    fn crash(&mut self, i: usize, cause: Cause) {
        let name = self.planes[i].name();
        if self.mode == Mode::FreeFlight && matches!(self.planes[i].pilot, Pilot::Player) {
            // the player's aircraft stays where it hit
            let p = &mut self.planes[i];
            let vel = p.prev.vel;
            let mut at = p.body.pos;
            if !at.is_finite() {
                at = p.prev.pos;
            }
            let ground = if self.terrain {
                super::terrain::height(at.x, at.z)
            } else {
                0.0
            };
            at.y = at.y.max(ground);
            p.body.pos = at;
            p.body.vel = V3::default();
            p.body.spool = 0.0;
            p.body.on_ground = false;
            p.prev = p.body;
            p.smoke_on = false;
            p.wreck = Some(Wreck {
                at,
                vel,
                time: self.time,
                cause,
            });
            self.events.push(format!("{name}: {}", cause.text()));
            return;
        }
        let what = if i == 0 && self.mode == Mode::AirShow {
            format!(" ({})", self.maneuver_name())
        } else {
            String::new()
        };
        self.events.push(format!("{name} crashed{what}"));
        let a = self.planes[i].airframe;
        let body = Body::flying(v3(0.0, 350.0, -2500.0), Frame::default(), a.show_speed);
        let p = &mut self.planes[i];
        p.body = body;
        p.prev = body;
        p.smoke.clear();
        p.vapor.clear();
        p.smoking = false;
        p.vapor_on = false;
        if let Pilot::Ai(_) = p.pilot {
            self.next_maneuver();
        }
    }

    /// Put the player back in the air.
    pub fn respawn(&mut self) {
        if let Some(i) = self.planes.iter().position(|p| matches!(p.pilot, Pilot::Player)) {
            let a = self.planes[i].airframe;
            let body = Body::flying(v3(0.0, 350.0, -2500.0), Frame::default(), a.show_speed);
            let p = &mut self.planes[i];
            p.body = body;
            p.prev = body;
            p.body.spool = 0.7;
            p.wreck = None;
        }
    }

    /// Put the player on the runway threshold, engines idle.
    /// Put the player in flight at `pos` (metres; y above the valley
    /// floor), heading `heading_deg` (0 north, 90 east) at 140 m/s.
    pub fn goto(&mut self, pos: V3, heading_deg: f64) {
        if let Some(i) = self.planes.iter().position(|p| matches!(p.pilot, Pilot::Player)) {
            let h = heading_deg.to_radians();
            let f = v3(libm::sin(h), 0.0, libm::cos(h));
            let body = Body::flying(pos, super::math::Frame::look(f, v3(0.0, 1.0, 0.0)), 140.0);
            let p = &mut self.planes[i];
            p.body = body;
            p.prev = body;
            p.smoke.clear();
            p.wreck = None;
        }
    }

    pub fn spawn_on_runway(&mut self) {
        if let Some(i) = self.planes.iter().position(|p| matches!(p.pilot, Pilot::Player)) {
            let body = Body {
                // Main runway centreline and south threshold in AIRPORT.txt.
                pos: v3(92.81, super::fdm::GEAR_HEIGHT, -1390.0),
                on_ground: true,
                ..Body::default()
            };
            let p = &mut self.planes[i];
            p.body = body;
            p.prev = body;
            p.smoke.clear();
            p.wreck = None;
            self.input.throttle = 0.0;
        }
    }
}

/// Keep a smoke instance in step with `on`.
fn trail(inst: &mut SmokeInst, active: &mut bool, on: bool, add: bool, pa: &PosAtt, t: f64) {
    if on && !*active {
        inst.begin_append();
        inst.append(pa, t);
        *active = true;
    } else if !on && *active {
        inst.append(pa, t);
        inst.end_append();
        *active = false;
    } else if on && add {
        inst.append(pa, t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn air_show_runs_without_crashing() {
        for seed in [1u64, 2, 3] {
            let mut w = World::new(Mode::AirShow, seed, None, 3);
            w.terrain = true;
            let mut shows = std::collections::BTreeSet::new();
            let mut far = 0.0f64;
            for _ in 0..(240.0 / 0.05) as usize {
                w.advance(0.05);
                if let Some(i) = w.current {
                    shows.insert(i);
                }
                let p = w.planes[0].body.pos;
                far = far.max((p.x * p.x + p.z * p.z).sqrt());
            }
            // the display stays over the flat ground around the field
            assert!(far < crate::sim::terrain::FLAT, "seed {seed}: {far:.0} m out");
            assert!(w.events.is_empty(), "seed {seed}: {:?}", w.events);
            assert!(shows.len() >= 3, "seed {seed}: flew {shows:?}");
            let lead = &w.planes[0];
            assert!(lead.body.pos.y > 30.0);
            let d = (lead.body.pos.x.powi(2) + lead.body.pos.z.powi(2)).sqrt();
            assert!(d < 6000.0, "stays near the field: {d}");
            // the formation holds its slots
            let off = w.planes[1].body.pos - lead.body.pos;
            assert!(off.len() < 40.0);
        }
    }

    #[test]
    fn fixed_step_is_frame_rate_independent() {
        let run = |dt: f64| {
            let mut w = World::new(Mode::AirShow, 7, Some(9), 0);
            let mut t = 0.0;
            while t < 30.0 - 1e-9 {
                w.advance(dt);
                t += dt;
            }
            w.planes[0].body.pos
        };
        let a = run(1.0 / 30.0);
        let b = run(1.0 / 144.0);
        assert!((a - b).len() < 5.0, "{a:?} vs {b:?}");
    }

    #[test]
    fn player_flies_and_respawns_after_a_crash() {
        let mut w = World::new(Mode::FreeFlight, 1, Some(9), 0);
        w.input = Controls {
            pitch: -1.0,
            throttle: 1.0,
            ..Controls::default()
        };
        for _ in 0..600 {
            w.advance(1.0 / 60.0);
        }
        assert!(!w.events.is_empty(), "nosed into the ground");
        // the wreck stays put, burning, until the player flies again
        let wreck = w.planes[0].wreck.expect("wrecked");
        assert_eq!(wreck.cause, Cause::Ground);
        assert!(wreck.vel.len() > 50.0);
        let at = w.planes[0].body.pos;
        for _ in 0..120 {
            w.advance(1.0 / 60.0);
        }
        assert_eq!(w.planes[0].body.pos, at);
        w.respawn();
        assert!(w.planes[0].wreck.is_none());
        assert!(w.planes[0].body.pos.y > 100.0, "respawned");
    }

    #[test]
    fn mountains_are_solid() {
        use crate::sim::terrain::height;
        // a peak somewhere out on a ring, and a heading straight at it
        let (mut best, mut at) = (0.0, (0.0, 0.0));
        for i in 0..72 {
            let a = i as f64 * 5.0f64.to_radians();
            let (x, z) = (14000.0 * libm::cos(a), 14000.0 * libm::sin(a));
            if height(x, z) > best {
                best = height(x, z);
                at = (x, z);
            }
        }
        assert!(best > 400.0);
        for solid in [false, true] {
            let mut w = World::new(Mode::FreeFlight, 1, Some(9), 0);
            w.terrain = solid;
            let p = &mut w.planes[0];
            // level, 2 km short of the peak, below its summit, pointing at it
            let d = (at.0 * at.0 + at.1 * at.1).sqrt();
            let start = v3(at.0 * (1.0 - 2000.0 / d), best * 0.5, at.1 * (1.0 - 2000.0 / d));
            let dir = v3(at.0 / d, 0.0, at.1 / d);
            p.body.pos = start;
            p.body.vel = dir * 200.0;
            p.body.att = Frame::look(dir, v3(0.0, 1.0, 0.0));
            p.prev = p.body;
            w.input.throttle = 0.8;
            for _ in 0..(20.0 * 60.0) as usize {
                w.advance(1.0 / 60.0);
            }
            assert_eq!(!w.events.is_empty(), solid, "solid {solid}: {:?}", w.events);
        }
    }
}
