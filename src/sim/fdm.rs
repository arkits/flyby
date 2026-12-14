//! Flight dynamics: a rigid body with aerodynamic lift (stalling past the
//! critical angle of attack), induced and wave drag, thrust falling off
//! with altitude, gravity and a simple landing gear.  Rotation follows a
//! fly-by-wire style rate command: with the stick centred the nose follows
//! the flight path at constant angle of attack (a trimmed, stable aircraft);
//! stick deflection adds pitch, roll and yaw rate, limited by control
//! authority at low dynamic pressure, the angle-of-attack limit and the
//! airframe's g limit.  Units are SI; one world unit is one metre.

use super::math::{v3, Frame, V3};

pub const G: f64 = 9.81;
pub const RHO0: f64 = 1.225;
/// Height of the aircraft origin above the ground when on its wheels.
pub const GEAR_HEIGHT: f64 = 1.8;

/// Per-type performance figures (approximate, public-domain ballpark).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Airframe {
    pub mass: f64,
    pub wing_area: f64,
    /// Maximum thrust at sea level (N).
    pub thrust: f64,
    /// Lift slope (per radian) and the stall angle of attack (radians).
    pub cl_alpha: f64,
    pub alpha_stall: f64,
    pub cd0: f64,
    /// Induced drag factor: `CD = cd0 + k CL^2`.
    pub k: f64,
    /// Maximum roll, pitch and yaw rates (rad/s).
    pub roll_rate: f64,
    pub pitch_rate: f64,
    pub yaw_rate: f64,
    pub g_limit: f64,
    /// Display speed (m/s) the AI flies its manoeuvres at.
    pub show_speed: f64,
    /// Approximate half-length of the model (camera distances).
    pub size: f64,
}

const FIGHTER: Airframe = Airframe {
    mass: 13000.0,
    wing_area: 28.0,
    thrust: 125_000.0,
    cl_alpha: 4.6,
    alpha_stall: 0.44,
    cd0: 0.021,
    k: 0.1,
    roll_rate: 4.2,
    pitch_rate: 0.75,
    yaw_rate: 0.25,
    g_limit: 9.0,
    show_speed: 165.0,
    size: 8.0,
};

/// Figures for the model named `name` (an entry of `assets::AIRCRAFT`).
pub fn airframe(name: &str) -> Airframe {
    match name {
        "F15" | "SU27" => Airframe {
            mass: 20000.0,
            wing_area: 56.0,
            thrust: 210_000.0,
            size: 9.5,
            ..FIGHTER
        },
        "F14SPRD" | "F14SWBK" => Airframe {
            mass: 25000.0,
            wing_area: 52.0,
            thrust: 200_000.0,
            roll_rate: 3.0,
            g_limit: 7.5,
            size: 9.5,
            ..FIGHTER
        },
        "ANGELS" | "F18" => Airframe {
            mass: 16000.0,
            wing_area: 38.0,
            thrust: 150_000.0,
            size: 8.5,
            g_limit: 7.5,
            ..FIGHTER
        },
        "MIG21" | "F1" | "VIGGEN" | "MRG2000" | "MIG23SPD" | "MIG23WBK" => Airframe {
            mass: 9000.0,
            wing_area: 24.0,
            thrust: 75_000.0,
            g_limit: 8.0,
            ..FIGHTER
        },
        "AV8B" => Airframe {
            mass: 9000.0,
            wing_area: 22.0,
            thrust: 95_000.0,
            g_limit: 7.0,
            show_speed: 150.0,
            ..FIGHTER
        },
        "F117A" => Airframe {
            mass: 18000.0,
            wing_area: 85.0,
            thrust: 95_000.0,
            cl_alpha: 3.0,
            alpha_stall: 0.3,
            cd0: 0.03,
            roll_rate: 2.0,
            pitch_rate: 0.45,
            g_limit: 6.0,
            show_speed: 150.0,
            size: 10.0,
            ..FIGHTER
        },
        "A6" | "EA6B" => Airframe {
            mass: 20000.0,
            wing_area: 49.0,
            thrust: 75_000.0,
            cd0: 0.028,
            roll_rate: 1.8,
            pitch_rate: 0.45,
            g_limit: 6.0,
            show_speed: 140.0,
            size: 9.0,
            ..FIGHTER
        },
        "F86BLUE" | "T2BLUE" | "T4BLUE" | "T400" => Airframe {
            mass: 6000.0,
            wing_area: 24.0,
            thrust: 34_000.0,
            cd0: 0.022,
            roll_rate: 3.2,
            pitch_rate: 0.6,
            g_limit: 7.0,
            show_speed: 135.0,
            size: 6.0,
            ..FIGHTER
        },
        "TU160SPD" | "TU160WBK" => Airframe {
            mass: 140_000.0,
            wing_area: 360.0,
            thrust: 700_000.0,
            cd0: 0.02,
            roll_rate: 0.8,
            pitch_rate: 0.2,
            yaw_rate: 0.1,
            g_limit: 3.0,
            show_speed: 150.0,
            size: 27.0,
            ..FIGHTER
        },
        _ => FIGHTER,
    }
}

/// Air density at height `y` (isothermal atmosphere).
pub fn density(y: f64) -> f64 {
    RHO0 * libm::exp(-y.max(0.0) / 8500.0)
}

/// Stick, rudder and throttle, each in `[-1, 1]` (`throttle` in `[0, 1]`).
/// Positive pitch is nose up (stick back), positive roll is right, positive
/// yaw is nose right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    pub pitch: f64,
    pub roll: f64,
    pub yaw: f64,
    pub throttle: f64,
    pub brake: bool,
    /// Load factor demand (g) overriding `pitch` (autopilots).
    pub g: Option<f64>,
}

/// Seconds from pressing the starter to a running engine at idle.
pub const START_SECONDS: f64 = 12.0;

/// Whether the engine runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum EngineState {
    #[default]
    Running,
    /// Shut down: no thrust, the throttle does nothing.
    Off,
    /// Spooling up on the starter, seconds since it was pressed.
    Starting(f64),
}

impl EngineState {
    /// Core speed as a fraction of idle: 0 shut down, 1 running.
    pub fn core(self) -> f64 {
        match self {
            EngineState::Running => 1.0,
            EngineState::Off => 0.0,
            EngineState::Starting(t) => {
                // the starter turns it over, then light-off speeds it up
                let x = (t / START_SECONDS).clamp(0.0, 1.0);
                x * x * (3.0 - 2.0 * x)
            }
        }
    }

    /// The starter switch: start a stopped engine, stop a running one (or
    /// abort a start).
    pub fn toggled(self) -> EngineState {
        match self {
            EngineState::Off => EngineState::Starting(0.0),
            _ => EngineState::Off,
        }
    }
}

/// The aircraft's state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    pub pos: V3,
    pub vel: V3,
    pub att: Frame,
    /// Body rates (rad/s): roll right, pitch up, yaw right.
    pub p: f64,
    pub q: f64,
    pub r: f64,
    /// Engine output (follows the throttle with spool-up lag).
    pub spool: f64,
    pub engine: EngineState,
    pub on_ground: bool,
}

/// Air data from the last step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AirData {
    pub speed: f64,
    pub alpha: f64,
    pub beta: f64,
    /// Load factor along the body's up axis (g).
    pub nz: f64,
    pub mach: f64,
    pub stalled: bool,
    /// Vertical speed (m/s).
    pub climb: f64,
}

/// What happened during a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    None,
    TouchDown,
    Crash,
}

fn lift_coefficient(a: &Airframe, alpha: f64) -> (f64, bool) {
    let s = if alpha < 0.0 { -1.0 } else { 1.0 };
    let aa = alpha.abs();
    let cl_max = a.cl_alpha * a.alpha_stall;
    if aa <= a.alpha_stall {
        return (a.cl_alpha * alpha, false);
    }
    // past the stall the lift breaks down to roughly a flat plate's
    let t = ((aa - a.alpha_stall) / 0.25).min(1.0);
    let broken = cl_max * (1.0 - 0.45 * t);
    let plate = 0.9 * libm::sin(2.0 * aa).abs();
    (s * broken.max(plate), true)
}

impl Body {
    /// In flight at `pos`, flying along `att.f` at `speed`.
    pub fn flying(pos: V3, att: Frame, speed: f64) -> Body {
        Body {
            pos,
            vel: att.f * speed,
            att,
            spool: 0.6,
            ..Body::default()
        }
    }

    pub fn air_data(&self) -> AirData {
        let speed = self.vel.len();
        let vb = self.att.to_body(self.vel);
        AirData {
            speed,
            alpha: libm::atan2(-vb.y, vb.z.max(1e-6)),
            beta: libm::atan2(vb.x, vb.z.max(1e-6)),
            nz: 1.0,
            mach: speed / 340.0,
            stalled: false,
            climb: self.vel.y,
        }
    }

    /// Advance by `dt` seconds.
    pub fn step(&mut self, a: &Airframe, c: &Controls, dt: f64) -> (AirData, Event) {
        let mut air = self.air_data();
        let speed = air.speed;
        let rho = density(self.pos.y);
        let qbar = 0.5 * rho * speed * speed;
        let mut force = V3::default();
        let mut path_q = 0.0;
        let mut path_r = 0.0;

        // engine
        if let EngineState::Starting(t) = self.engine {
            self.engine = if t + dt >= START_SECONDS {
                EngineState::Running
            } else {
                EngineState::Starting(t + dt)
            };
        }
        let throttle = if self.engine == EngineState::Running {
            c.throttle.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let spool_rate = if throttle > self.spool { 0.7 } else { 1.2 };
        self.spool += (throttle - self.spool).clamp(-spool_rate * dt, spool_rate * dt);
        let thrust = self.spool * a.thrust * libm::pow(rho / RHO0, 0.7);
        force += self.att.f * thrust;

        if speed > 1.0 {
            let vhat = self.vel * (1.0 / speed);
            let (cl, stalled) = lift_coefficient(a, air.alpha);
            air.stalled = stalled;
            let lift_dir = self.att.u.reject(vhat).norm();
            let side_dir = self.att.r.reject(vhat).norm();
            let wave = 0.045 * ((air.mach - 0.85) / 0.25).clamp(0.0, 1.0);
            let brake = if c.brake && !self.on_ground { 0.06 } else { 0.0 };
            let sa = libm::sin(air.alpha);
            let cd = a.cd0 + wave + brake + a.k * cl * cl + 0.6 * sa * sa;
            let qs = qbar * a.wing_area;
            force += lift_dir * (qs * cl);
            force += side_dir * (qs * -0.9 * air.beta);
            force -= vhat * (qs * cd);
        }
        let weight = a.mass * G;
        force.y -= weight;

        // load factor felt along the up axis (everything but gravity)
        air.nz = (force + v3(0.0, weight, 0.0)).dot(self.att.u) / weight;
        let accel = force * (1.0 / a.mass);

        // how fast the flight path is turning, in body axes: with the stick
        // centred the nose follows it (constant angle of attack)
        if speed > 5.0 {
            let vhat = self.vel * (1.0 / speed);
            let dv = accel.reject(vhat) * (1.0 / speed);
            let w = vhat.cross(dv);
            path_q = w.dot(-self.att.r);
            path_r = w.dot(self.att.u);
        }

        // control authority falls off below ~90 m/s
        let auth = (qbar / (0.5 * RHO0 * 90.0 * 90.0)).clamp(0.12, 1.0);
        // Pitch is an angle-of-attack (load factor) command, like a
        // fly-by-wire jet's: stick centred = 1 g, full aft = the g or
        // angle-of-attack limit, full forward = -3 g.  The autopilot asks
        // for a load factor directly.
        let lift_per_rad = (qbar * a.wing_area * a.cl_alpha).max(1.0);
        let a_lim = a.alpha_stall * 0.92;
        let a_1g = (weight / lift_per_rad).min(a_lim);
        let a_pos = (a.g_limit * weight / lift_per_rad).min(a_lim);
        let a_neg = (-3.0 * weight / lift_per_rad).max(-a_lim * 0.6);
        let alpha_cmd = match c.g {
            Some(g) => (g * weight / lift_per_rad).clamp(a_neg, a_pos),
            None => {
                let s = c.pitch.clamp(-1.0, 1.0);
                if s >= 0.0 {
                    a_1g + s * (a_pos - a_1g)
                } else {
                    a_1g - s * (a_neg - a_1g)
                }
            }
        };
        let rate = a.pitch_rate * auth;
        let mut q_target = path_q + ((alpha_cmd - air.alpha) * 5.0).clamp(-rate, rate);
        // past the stall the nose drops back towards the flight path
        if air.stalled {
            q_target -= 2.0 * air.alpha;
        }
        let p_target = c.roll.clamp(-1.0, 1.0) * a.roll_rate * auth;
        // weathervane stability takes the sideslip out
        let r_target = c.yaw.clamp(-1.0, 1.0) * a.yaw_rate * auth + path_r + 2.5 * air.beta;
        let lag = |cur: f64, target: f64, tau: f64| cur + (target - cur) * (1.0 - libm::exp(-dt / tau));
        self.p = lag(self.p, p_target, 0.12);
        self.q = lag(self.q, q_target, 0.08);
        self.r = lag(self.r, r_target, 0.2);

        // integrate (semi-implicit Euler)
        self.vel += accel * dt;
        self.pos += self.vel * dt;
        self.att.roll_by(self.p * dt);
        self.att.pitch_by(self.q * dt);
        self.att.yaw_by(self.r * dt);
        self.att.orthonormalize();

        let event = self.ground(a, c, dt);
        if !(self.pos.is_finite() && self.vel.is_finite()) {
            return (air, Event::Crash);
        }
        (air, event)
    }

    /// The landing gear: the ground is the plane y = 0.
    fn ground(&mut self, a: &Airframe, c: &Controls, dt: f64) -> Event {
        let _ = a;
        if self.pos.y > GEAR_HEIGHT + 0.05 {
            self.on_ground = false;
            return Event::None;
        }
        if self.pos.y >= GEAR_HEIGHT && self.vel.y >= 0.0 {
            return Event::None;
        }
        let mut event = Event::None;
        if !self.on_ground {
            let hard = self.vel.y < -6.0;
            let attitude = self.att.bank().abs() > 0.45 || self.att.pitch() < -0.15 || self.att.u.y < 0.5;
            if hard || attitude {
                return Event::Crash;
            }
            event = Event::TouchDown;
            self.on_ground = true;
        }
        self.pos.y = GEAR_HEIGHT;
        self.vel.y = self.vel.y.max(0.0);
        // wheels: rolling friction or brakes along the ground track
        let horiz = v3(self.vel.x, 0.0, self.vel.z);
        let hs = horiz.len();
        if hs > 0.01 {
            let decel = if c.brake { 0.45 * G } else { 0.02 * G };
            let ns = (hs - decel * dt).max(0.0);
            self.vel.x *= ns / hs;
            self.vel.z *= ns / hs;
        }
        // the wheels keep the wings level and the nose off the ground
        let bank = self.att.bank();
        self.att.roll_by(-bank * (1.0 - libm::exp(-dt / 0.1)));
        // nose wheel below, tail bumper above
        let pitch = self.att.pitch();
        if pitch < 0.0 {
            self.att.pitch_by(-pitch);
        } else if pitch > 0.2 {
            self.att.pitch_by(0.2 - pitch);
            self.q = self.q.min(0.0);
        }
        self.att.orthonormalize();
        self.p = 0.0;
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fly(b: &mut Body, a: &Airframe, c: &Controls, secs: f64) -> AirData {
        let mut air = AirData::default();
        for _ in 0..(secs * 120.0) as usize {
            let (ad, ev) = b.step(a, c, 1.0 / 120.0);
            assert_ne!(ev, Event::Crash, "crashed at {:?}", b.pos);
            air = ad;
        }
        air
    }

    #[test]
    fn trimmed_level_flight_is_stable() {
        let a = airframe("F16");
        let mut b = Body::flying(v3(0.0, 1000.0, 0.0), Frame::default(), 170.0);
        let c = Controls {
            throttle: 0.55,
            ..Controls::default()
        };
        let air = fly(&mut b, &a, &c, 30.0);
        assert!(b.pos.y > 300.0, "did not dive into the ground: {:?}", b.pos);
        assert!(air.speed > 80.0 && air.speed < 400.0, "speed {}", air.speed);
        assert!(!air.stalled);
    }

    #[test]
    fn full_aft_stick_loops_within_the_g_limit() {
        let a = airframe("F16");
        let mut b = Body::flying(v3(0.0, 600.0, 0.0), Frame::default(), 200.0);
        let c = Controls {
            pitch: 1.0,
            throttle: 1.0,
            ..Controls::default()
        };
        let mut max_g: f64 = 0.0;
        let mut turned = 0.0;
        for _ in 0..(25.0 * 120.0) as usize {
            let (air, ev) = b.step(&a, &c, 1.0 / 120.0);
            assert_ne!(ev, Event::Crash);
            max_g = max_g.max(air.nz);
            turned += b.q / 120.0;
            if turned > 2.0 * std::f64::consts::PI {
                break;
            }
        }
        assert!(turned > 2.0 * std::f64::consts::PI, "completed a loop");
        assert!(max_g > 5.0 && max_g < a.g_limit + 0.8, "max g {max_g}");
        assert!((b.att.bank()).abs() < 0.1 || b.att.u.y > 0.9);
    }

    #[test]
    fn full_roll_rate() {
        let a = airframe("F16");
        let mut b = Body::flying(v3(0.0, 1500.0, 0.0), Frame::default(), 180.0);
        let c = Controls {
            roll: 1.0,
            throttle: 0.8,
            ..Controls::default()
        };
        fly(&mut b, &a, &c, 0.6);
        assert!(b.p > 3.5, "roll rate {}", b.p);
    }

    #[test]
    fn takes_off_from_the_runway() {
        let a = airframe("F16");
        let mut b = Body {
            pos: v3(0.0, GEAR_HEIGHT, 0.0),
            on_ground: true,
            ..Body::default()
        };
        let c = Controls {
            throttle: 1.0,
            pitch: 0.4,
            ..Controls::default()
        };
        fly(&mut b, &a, &c, 40.0);
        assert!(b.pos.y > 100.0, "airborne: {:?}", b.pos);
    }

    #[test]
    fn hard_landing_crashes() {
        let a = airframe("F16");
        let mut fr = Frame::default();
        fr.pitch_by(-0.5);
        let mut b = Body::flying(v3(0.0, 30.0, 0.0), fr, 150.0);
        let mut crashed = false;
        for _ in 0..600 {
            if b.step(&a, &Controls::default(), 1.0 / 120.0).1 == Event::Crash {
                crashed = true;
                break;
            }
        }
        assert!(crashed);
    }
}
