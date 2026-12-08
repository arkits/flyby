//! AI pilots and air-show manoeuvres.  Manoeuvres are data: a small text
//! format (`assets/maneuvers.txt`, or more loaded at run time) of steps
//! that an autopilot flies through the flight model — it moves the stick,
//! it never sets the attitude directly.
//!
//! ```text
//! maneuver "Cuban Eight"
//!   entry 170 400      // speed (m/s) and minimum altitude (m) to start
//!   smoke on
//!   pull 225 5         // pull through 225 degrees at 5 g
//!   roll 180
//!   ...
//! end
//! ```
//!
//! Steps: `level SECS`, `line SECS` (hold the current flight path),
//! `pull DEG [G]`, `push DEG [G]`, `roll DEG [RATE]` (negative = left;
//! rate 0..1 of the maximum), `barrel DEG [G]` (rolling pull),
//! `turn DEG [BANK]` (level turn, negative = left), `climb DEG` (to a flight
//! path angle), `speed MPS`, `alt M`, `throttle 0..1`, `smoke on|off`.

use super::fdm::{AirData, Airframe, Body, Controls};
use super::math::{Frame, V3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Level(f64),
    Line(f64),
    Pull(f64, f64),
    Roll(f64, f64),
    Barrel(f64, f64),
    Turn(f64, f64),
    Climb(f64),
    Speed(f64),
    Alt(f64),
    Throttle(f64),
    Smoke(bool),
    /// Turn back towards the display centre (inserted by the show).
    Return,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Maneuver {
    pub name: String,
    pub ops: Vec<Op>,
    /// Entry speed (m/s, 0 = the airframe's show speed) and minimum altitude.
    pub entry_speed: f64,
    pub entry_alt: f64,
}

/// The built-in manoeuvres.
pub const BUILTIN: &str = include_str!("../../assets/maneuvers.txt");

/// Parse manoeuvre definitions.  Errors name the line.
pub fn parse(text: &str) -> Result<Vec<Maneuver>, String> {
    let mut out = Vec::new();
    let mut cur: Option<Maneuver> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split("//").next().unwrap_or("").split('#').next().unwrap_or("");
        let toks = crate::engine::cvar::tokenize(line);
        if toks.is_empty() {
            continue;
        }
        let err = |m: &str| format!("line {}: {m}: {}", n + 1, raw.trim());
        let num = |i: usize, def: Option<f64>| -> Result<f64, String> {
            match toks.get(i) {
                Some(t) => t.parse::<f64>().map_err(|_| err("expected a number")),
                None => def.ok_or_else(|| err("missing number")),
            }
        };
        let kw = toks[0].to_ascii_lowercase();
        if kw == "maneuver" {
            if cur.is_some() {
                return Err(err("'end' missing before"));
            }
            cur = Some(Maneuver {
                name: toks.get(1).cloned().unwrap_or_else(|| "Unnamed".into()),
                ops: Vec::new(),
                entry_speed: 0.0,
                entry_alt: 250.0,
            });
            continue;
        }
        let Some(m) = cur.as_mut() else {
            return Err(err("outside a 'maneuver' block"));
        };
        let op = match kw.as_str() {
            "end" => {
                out.push(cur.take().unwrap());
                continue;
            }
            "entry" => {
                m.entry_speed = num(1, None)?;
                m.entry_alt = num(2, Some(m.entry_alt))?;
                continue;
            }
            "level" => Op::Level(num(1, Some(2.0))?),
            "line" => Op::Line(num(1, Some(1.0))?),
            "pull" => Op::Pull(num(1, None)?, num(2, Some(4.0))?),
            "push" => Op::Pull(num(1, None)?, -num(2, Some(2.0))?.abs()),
            "roll" => Op::Roll(num(1, None)?, num(2, Some(1.0))?.clamp(0.05, 1.0)),
            "barrel" => Op::Barrel(num(1, Some(360.0))?, num(2, Some(3.0))?),
            "turn" => Op::Turn(num(1, None)?, num(2, Some(60.0))?.clamp(10.0, 85.0)),
            "climb" => Op::Climb(num(1, None)?.clamp(-89.0, 89.0)),
            "speed" => Op::Speed(num(1, None)?),
            "alt" => Op::Alt(num(1, None)?),
            "throttle" => Op::Throttle(num(1, None)?.clamp(0.0, 1.0)),
            "smoke" => Op::Smoke(matches!(
                toks.get(1).map(|s| s.to_ascii_lowercase()).as_deref(),
                Some("on" | "1" | "true")
            )),
            _ => return Err(err("unknown step")),
        };
        m.ops.push(op);
    }
    if cur.is_some() {
        return Err("'end' missing at the end of the file".into());
    }
    Ok(out)
}

/// Turn a heading error into the range (-180, 180].
fn wrap_deg(d: f64) -> f64 {
    let mut d = d % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d <= -180.0 {
        d += 360.0;
    }
    d
}

/// The state of the step being flown.
#[derive(Clone, Copy, Debug, Default)]
struct StepState {
    t: f64,
    /// Accumulated rotation (radians) or heading change (degrees).
    acc: f64,
    /// The wings' direction when the step started (pulls keep it).
    r0: V3,
    alt0: f64,
    heading: f64,
    /// Turn: rolling out.
    phase: u8,
}

/// An autopilot flying a list of steps.
#[derive(Clone, Debug, Default)]
pub struct Autopilot {
    pub ops: Vec<Op>,
    pub idx: usize,
    st: StepState,
    started: bool,
    pub throttle: f64,
    pub smoke: bool,
    /// The altitude the level-flight steps hold.
    pub hold_alt: f64,
    /// Speed the level-flight steps hold with the throttle (0 = fixed).
    pub hold_speed: f64,
    /// Low-altitude recovery in progress.
    pub recovering: bool,
}

impl Autopilot {
    pub fn new(ops: Vec<Op>, hold_alt: f64, hold_speed: f64) -> Self {
        Autopilot {
            ops,
            throttle: 0.9,
            hold_alt,
            hold_speed,
            ..Autopilot::default()
        }
    }

    pub fn done(&self) -> bool {
        self.idx >= self.ops.len()
    }

    fn next(&mut self) {
        self.idx += 1;
        self.started = false;
    }

    /// Stick commands to fly the current step.  `dt` is the step length.
    pub fn fly(&mut self, b: &Body, a: &Airframe, air: &AirData, dt: f64) -> Controls {
        let mut c = Controls {
            throttle: self.throttle,
            ..Controls::default()
        };
        let fr = &b.att;
        let gamma = libm::asin((air.climb / air.speed.max(1.0)).clamp(-1.0, 1.0));

        // Ground avoidance: below a safe height and heading down, roll
        // upright and pull out, whatever the step.
        let floor = 60.0 + (-air.climb).max(0.0) * 2.5;
        if (b.pos.y < floor && gamma < 0.0) || (self.recovering && gamma < 0.1) {
            self.recovering = true;
            // nose well down: pull straight through (quicker than rolling);
            // otherwise roll upright first, then pull
            let steep = fr.pitch() < -0.7;
            if steep || fr.u.y > 0.3 {
                c.roll = if steep { -b.p * 0.3 } else { roll_to(fr, 0.0, b.p) };
                c.g = Some(a.g_limit * 0.8);
            } else {
                c.roll = roll_to(fr, 0.0, b.p);
                c.g = Some(0.3);
            }
            c.throttle = 1.0;
            return c;
        }
        if self.recovering {
            self.recovering = false;
            // abandon the step that got us here
            if !self.done() {
                self.next();
            }
        }

        let Some(&op) = self.ops.get(self.idx) else {
            self.level(&mut c, b, a, air, 0.0);
            return c;
        };
        if !self.started {
            self.started = true;
            self.st = StepState {
                r0: fr.r,
                alt0: b.pos.y,
                heading: Frame::heading_deg(fr.f),
                ..StepState::default()
            };
            if matches!(op, Op::Level(_)) {
                self.hold_alt = b.pos.y;
            }
        }
        self.st.t += dt;
        let t = self.st.t;
        match op {
            Op::Throttle(x) => {
                self.throttle = x;
                self.hold_speed = 0.0;
                self.next();
            }
            Op::Smoke(on) => {
                self.smoke = on;
                self.next();
            }
            Op::Level(secs) => {
                let hold = self.hold_alt;
                self.level(&mut c, b, a, air, hold);
                if t >= secs {
                    self.next();
                }
            }
            Op::Line(secs) => {
                c.roll = keep_wings(fr, self.st.r0, b.p);
                c.g = Some(fr.u.y);
                if t >= secs {
                    self.next();
                }
            }
            Op::Pull(deg, g) => {
                let ramp = (t / 0.8).min(1.0);
                let target = 1.0 + (g - 1.0) * ramp;
                c.roll = keep_wings(fr, self.st.r0, b.p);
                c.g = Some(target);
                self.st.acc += b.q * dt;
                let want = deg.abs().to_radians();
                // ease off before the end (the nose keeps rotating briefly)
                if (self.st.acc * g.signum()).max(0.0) + b.q.abs() * 0.08 >= want || t > 40.0 {
                    self.next();
                }
            }
            Op::Roll(deg, rate) => {
                let dir = deg.signum();
                c.g = Some(fr.u.y);
                self.st.acc += b.p * dt * dir;
                let want = deg.abs().to_radians();
                // Out of a steep climb or dive the bank angle means little:
                // count the roll.  Otherwise aim for the bank the roll should
                // end at and capture it.
                if fr.pitch().abs() > 1.0 {
                    c.roll = dir * rate;
                    if self.st.acc + b.p.abs() * 0.12 >= want || t > 20.0 {
                        self.next();
                    }
                } else {
                    if self.st.phase == 0 {
                        self.st.r0 = V3 {
                            x: wrap_rad(start_bank(fr) + dir * want),
                            y: 0.0,
                            z: 0.0,
                        };
                        self.st.phase = 1;
                    }
                    let target = self.st.r0.x;
                    let left = wrap_rad(target - fr.bank()) * dir;
                    if self.st.acc < want * 0.5 || left > 0.5 {
                        c.roll = dir * rate;
                    } else {
                        c.roll = roll_to(fr, target, b.p).clamp(-rate, rate);
                        if (left.abs() < 0.05 && b.p.abs() < 0.3) || t > 20.0 {
                            self.next();
                        }
                    }
                }
            }
            Op::Barrel(deg, g) => {
                let dir = deg.signum();
                c.roll = dir * 0.35;
                c.g = Some(g);
                self.st.acc += b.p * dt * dir;
                if self.st.acc + b.p.abs() * 0.12 >= deg.abs().to_radians() || t > 30.0 {
                    self.next();
                }
            }
            Op::Turn(deg, bank) => {
                let h = Frame::heading_deg(fr.f);
                self.st.acc += wrap_deg(h - self.st.heading);
                self.st.heading = h;
                if self.st.phase == 0 {
                    let dir = deg.signum();
                    let bank_r = (bank * dir).to_radians();
                    c.roll = roll_to(fr, bank_r, b.p);
                    let hold = self.st.alt0;
                    c.g = alt_g(b, air, hold, fr.bank());
                    // roll out early enough to stop on the heading
                    let lead = bank * 0.5;
                    if (self.st.acc * dir) + lead >= deg.abs() {
                        self.st.phase = 1;
                    }
                } else {
                    let hold = self.st.alt0;
                    c.roll = roll_to(fr, 0.0, b.p);
                    c.g = alt_g(b, air, hold, fr.bank());
                    if fr.bank().abs() < 0.08 {
                        self.next();
                    }
                }
                if t > 60.0 {
                    self.next();
                }
            }
            Op::Climb(deg) => {
                let want = deg.to_radians();
                c.roll = roll_to(fr, 0.0, b.p);
                let err = want - gamma;
                let g = (1.0 + err * 6.0).clamp(-1.5, 4.0) * libm::cos(gamma).max(0.2);
                c.g = Some(g.max(-1.5));
                if err.abs() < 0.03 || t > 20.0 {
                    self.next();
                }
            }
            Op::Speed(v) => {
                let hold = self.st.alt0;
                self.level(&mut c, b, a, air, hold);
                c.throttle = ((v - air.speed) * 0.08 + 0.55).clamp(0.0, 1.0);
                c.brake = air.speed > v + 25.0;
                if (air.speed - v).abs() < 6.0 || t > 40.0 {
                    self.next();
                }
            }
            Op::Alt(h) => {
                self.level(&mut c, b, a, air, h);
                if (b.pos.y - h).abs() < 25.0 || t > 60.0 {
                    self.hold_alt = h;
                    self.next();
                }
            }
            Op::Return => {
                // bearing to the display centre
                let to = V3 {
                    x: -b.pos.x,
                    y: 0.0,
                    z: -b.pos.z,
                };
                let dist = to.len();
                let want = Frame::heading_deg(to);
                let err = wrap_deg(want - Frame::heading_deg(fr.f));
                // turn towards the centre, then fly in until close to it;
                // too close to turn onto it, fly out first
                // (phase 2: extending outbound, then turn without checking)
                if t <= dt * 1.5 && dist < 1500.0 && err.abs() > 50.0 {
                    self.st.phase = 2;
                }
                if self.st.phase == 2 && dist > 1900.0 {
                    self.st.phase = 0;
                }
                let limit = if self.st.phase == 1 { 30.0 } else { 70.0 };
                let mut bank = (err * 3.0).clamp(-limit, limit).to_radians();
                if self.st.phase == 2 {
                    bank = 0.0;
                }
                c.roll = roll_to(fr, bank, b.p);
                let hold = self.hold_alt;
                c.g = alt_g(b, air, hold, fr.bank());
                self.hold_speed_with_throttle(&mut c, air);
                if self.st.phase == 0 && err.abs() < 20.0 {
                    self.st.phase = 1;
                }
                let close = (dist < 500.0 && self.st.phase != 2) || (self.st.phase == 1 && err.abs() > 90.0);
                if close || t > 120.0 {
                    self.next();
                }
            }
        }
        c
    }

    /// Wings level at altitude `alt` (0 = keep the current one).
    fn level(&mut self, c: &mut Controls, b: &Body, _a: &Airframe, air: &AirData, alt: f64) {
        let alt = if alt > 0.0 { alt } else { b.pos.y };
        c.roll = roll_to(&b.att, 0.0, b.p);
        c.g = alt_g(b, air, alt, b.att.bank());
        self.hold_speed_with_throttle(c, air);
    }

    fn hold_speed_with_throttle(&self, c: &mut Controls, air: &AirData) {
        if self.hold_speed > 0.0 {
            c.throttle = ((self.hold_speed - air.speed) * 0.1 + 0.6).clamp(0.0, 1.0);
            c.brake = air.speed > self.hold_speed + 15.0;
        }
    }
}

fn wrap_rad(a: f64) -> f64 {
    let tau = 2.0 * std::f64::consts::PI;
    let mut a = a % tau;
    if a > std::f64::consts::PI {
        a -= tau;
    } else if a <= -std::f64::consts::PI {
        a += tau;
    }
    a
}

fn start_bank(fr: &Frame) -> f64 {
    fr.bank()
}

/// Roll stick towards bank angle `bank` (radians), damped by roll rate `p`.
pub fn roll_to(fr: &Frame, bank: f64, p: f64) -> f64 {
    let mut err = bank - fr.bank();
    if err > std::f64::consts::PI {
        err -= 2.0 * std::f64::consts::PI;
    } else if err < -std::f64::consts::PI {
        err += 2.0 * std::f64::consts::PI;
    }
    (err * 2.2 - p * 0.35).clamp(-1.0, 1.0)
}

/// Roll stick that keeps the wings along `r0` (the plane of a loop).
fn keep_wings(fr: &Frame, r0: V3, p: f64) -> f64 {
    // rolled left by phi: dot(r0, u) = -sin(phi), so roll right by that
    (-r0.dot(fr.u) * 3.0 - p * 0.3).clamp(-1.0, 1.0)
}

/// Load factor holding altitude `alt` in a bank.
fn alt_g(b: &Body, air: &AirData, alt: f64, bank: f64) -> Option<f64> {
    let vs_want = ((alt - b.pos.y) * 0.35).clamp(-40.0, 40.0);
    let g = (1.0 + (vs_want - air.climb) * 0.06) / libm::cos(bank).max(0.35);
    Some(g.clamp(-1.0, 7.0))
}

#[cfg(test)]
mod tests {
    use super::super::fdm::{airframe, Event};
    use super::super::math::v3;
    use super::*;

    #[test]
    fn builtin_maneuvers_parse() {
        let all = parse(BUILTIN).expect("parse");
        assert!(all.len() >= 8, "{} manoeuvres", all.len());
        assert!(all.iter().all(|m| !m.ops.is_empty()));
        assert!(parse("maneuver x\n  wiggle 3\nend").is_err());
        assert!(parse("maneuver x\n  pull 90\n").is_err());
    }

    /// Fly every built-in manoeuvre from its entry state: no crash, no
    /// runaway, and it finishes.
    #[test]
    fn autopilot_flies_every_maneuver() {
        let a = airframe("F16");
        for m in parse(BUILTIN).unwrap() {
            let speed = if m.entry_speed > 0.0 {
                m.entry_speed
            } else {
                a.show_speed
            };
            let alt = m.entry_alt.max(300.0) + 100.0;
            let mut b = Body::flying(v3(0.0, alt, 0.0), Frame::default(), speed);
            let mut ap = Autopilot::new(m.ops.clone(), alt, speed);
            ap.throttle = 0.9;
            let mut air = b.air_data();
            let mut t = 0.0;
            while !ap.done() {
                let c = ap.fly(&b, &a, &air, 1.0 / 120.0);
                let (ad, ev) = b.step(&a, &c, 1.0 / 120.0);
                assert_ne!(ev, Event::Crash, "{} crashed at t={t:.1} {:?}", m.name, b.pos);
                air = ad;
                t += 1.0 / 120.0;
                assert!(t < 120.0, "{} did not finish (step {})", m.name, ap.idx);
            }
            assert!(b.pos.y > 30.0, "{} ended at {:?}", m.name, b.pos);
        }
    }
}
