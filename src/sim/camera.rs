//! Cameras: the original's tower view, chase, cockpit, orbit, a free
//! camera, and a director that cuts between shots like an air-show film
//! crew (tower telephoto, chase, fly-by, wing camera, orbit, ground).

use super::math::{v3, Frame, UP, V3};
use super::world::Rng;

pub const MODES: &[&str] = &["tower", "chase", "cockpit", "orbit", "free", "director"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Tower,
    Chase,
    Cockpit,
    Orbit,
    Free,
    Director,
}

impl Mode {
    pub fn from_index(i: usize) -> Mode {
        match i {
            1 => Mode::Chase,
            2 => Mode::Cockpit,
            3 => Mode::Orbit,
            4 => Mode::Free,
            5 => Mode::Director,
            _ => Mode::Tower,
        }
    }
}

/// What the camera looks at.
#[derive(Clone, Copy, Debug, Default)]
pub struct Target {
    pub pos: V3,
    pub vel: V3,
    pub att: Frame,
    /// Rough half-length of the aircraft (m).
    pub size: f64,
}

/// A camera pose for the renderers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub pos: V3,
    pub att: Frame,
    /// Horizontal field of view (degrees).
    pub fov: f64,
    /// Inside the aircraft: do not draw it.
    pub hide_target: bool,
}

/// Camera controls for one frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    /// Mouse-look (radians, right and up).
    pub look: (f64, f64),
    /// Zoom steps (wheel lines; positive = out).
    pub zoom: f64,
    /// Free-camera movement in camera axes (-1..1 each).
    pub travel: V3,
    /// Anything above was used this frame.
    pub active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shot {
    Tower,
    Chase,
    FlyBy,
    Wing,
    Orbit,
    Ground,
}

pub struct Rig {
    chase: Option<Frame>,
    pub orbit_yaw: f64,
    pub orbit_pitch: f64,
    pub orbit_dist: f64,
    idle: f64,
    free: Option<(V3, f64, f64)>,
    shot: Shot,
    shot_t: f64,
    shot_len: f64,
    fixed: V3,
    side: f64,
    rng: Rng,
    pub last: Option<View>,
    /// Extra zoom factor for the tower camera (wheel).
    pub tower_zoom: f64,
}

impl Default for Rig {
    fn default() -> Self {
        Rig::new(1)
    }
}

fn look_at(from: V3, to: V3, up: V3, fov: f64) -> View {
    View {
        pos: from,
        att: Frame::look(to - from, up),
        fov,
        hide_target: false,
    }
}

/// A telephoto field of view that keeps the aircraft a similar size.
fn auto_zoom(dist: f64, size: f64, zoom: f64) -> f64 {
    let half = (size * 4.0 * zoom) / dist.max(1.0);
    (2.0 * libm::atan(half)).to_degrees().clamp(3.0, 65.0)
}

impl Rig {
    pub fn new(seed: u64) -> Rig {
        Rig {
            chase: None,
            orbit_yaw: 0.6,
            orbit_pitch: 0.25,
            orbit_dist: 0.0,
            idle: 10.0,
            free: None,
            shot: Shot::Chase,
            shot_t: 0.0,
            shot_len: 0.0,
            fixed: V3::default(),
            side: 1.0,
            rng: Rng::new(seed ^ 0xC0FFEE),
            last: None,
            tower_zoom: 1.0,
        }
    }

    /// The shot the director is on (for the HUD).
    pub fn shot_name(&self) -> &'static str {
        match self.shot {
            Shot::Tower => "Tower",
            Shot::Chase => "Chase",
            Shot::FlyBy => "Fly-by",
            Shot::Wing => "Wing camera",
            Shot::Orbit => "Orbit",
            Shot::Ground => "Ground",
        }
    }

    /// Restart smoothing (a new flight, a jump of the target).
    pub fn reset(&mut self) {
        self.chase = None;
        self.shot_t = self.shot_len;
    }

    /// The camera for this frame.  `tower` is the fixed observer position
    /// and its field of view (`None` = auto telephoto).  `dt` is wall time,
    /// used only for moves the user makes; `sim_dt` (zero while paused)
    /// drives everything automatic, so a pause freezes the shot: the
    /// director does not cut, the chase lag and orbit drift stop.
    pub fn update(
        &mut self,
        mode: Mode,
        t: &Target,
        tower: (V3, Option<f64>),
        dt: f64,
        sim_dt: f64,
        inp: &Input,
    ) -> View {
        let dt = dt.clamp(0.0, 0.25);
        let sim_dt = sim_dt.clamp(0.0, 0.25);
        if mode != Mode::Free {
            self.free = None;
        }
        let v = match mode {
            Mode::Tower => self.tower(t, tower, inp),
            Mode::Chase => self.chase(t, sim_dt),
            Mode::Cockpit => View {
                pos: t.pos + t.att.to_world(v3(0.0, t.size * 0.12, t.size * 0.42)),
                att: t.att,
                fov: 75.0,
                hide_target: true,
            },
            Mode::Orbit => self.orbit(t, dt, sim_dt, inp, true),
            Mode::Free => self.free_cam(t, dt, inp),
            Mode::Director => self.director(t, tower, sim_dt, inp),
        };
        self.last = Some(v);
        v
    }

    fn tower(&mut self, t: &Target, tower: (V3, Option<f64>), inp: &Input) -> View {
        if inp.zoom != 0.0 {
            self.tower_zoom = (self.tower_zoom * libm::pow(1.15, inp.zoom)).clamp(0.2, 5.0);
        }
        let d = (t.pos - tower.0).len();
        let fov = tower.1.unwrap_or_else(|| auto_zoom(d, t.size, self.tower_zoom));
        look_at(tower.0, t.pos, UP, fov)
    }

    fn chase(&mut self, t: &Target, dt: f64) -> View {
        // the camera's frame lags the aircraft's a little, so turns and
        // rolls show
        let k = 1.0 - libm::exp(-dt * 6.0);
        let fr = match self.chase {
            Some(c) => c.lerp(&t.att, k),
            None => t.att,
        };
        self.chase = Some(fr);
        let off = v3(0.0, t.size * 0.9 + 2.0, -(t.size * 3.6 + 12.0));
        let mut pos = t.pos + fr.to_world(off);
        pos.y = pos.y.max(1.0);
        let aim = t.pos + fr.f * (t.size * 3.0);
        let up = fr.u.lerp(UP, 0.25);
        look_at(pos, aim, up, 62.0)
    }

    fn orbit(&mut self, t: &Target, dt: f64, sim_dt: f64, inp: &Input, auto: bool) -> View {
        if self.orbit_dist <= 0.0 {
            self.orbit_dist = t.size * 4.5 + 18.0;
        }
        if inp.active {
            self.idle = 0.0;
        } else {
            self.idle += dt;
        }
        self.orbit_yaw += inp.look.0;
        self.orbit_pitch = (self.orbit_pitch - inp.look.1).clamp(-1.45, 1.45);
        if inp.zoom != 0.0 {
            self.orbit_dist = (self.orbit_dist * libm::pow(1.12, inp.zoom)).clamp(t.size * 1.2 + 2.0, 3000.0);
        }
        if auto && self.idle > 3.0 {
            self.orbit_yaw += 0.18 * sim_dt;
        }
        let (cy, sy) = (libm::cos(self.orbit_yaw), libm::sin(self.orbit_yaw));
        let (cp, sp) = (libm::cos(self.orbit_pitch), libm::sin(self.orbit_pitch));
        let mut pos = t.pos + v3(sy * cp, sp, cy * cp) * self.orbit_dist;
        pos.y = pos.y.max(1.0);
        look_at(pos, t.pos, UP, 50.0)
    }

    fn free_cam(&mut self, t: &Target, dt: f64, inp: &Input) -> View {
        let (mut pos, mut yaw, mut pitch) = self.free.unwrap_or_else(|| {
            let from = self
                .last
                .unwrap_or_else(|| look_at(t.pos - t.att.f * 40.0, t.pos, UP, 60.0));
            let f = from.att.f;
            (from.pos, libm::atan2(f.x, f.z), libm::asin(f.y.clamp(-1.0, 1.0)))
        });
        yaw += inp.look.0;
        pitch = (pitch + inp.look.1).clamp(-1.5, 1.5);
        let f = v3(
            libm::sin(yaw) * libm::cos(pitch),
            libm::sin(pitch),
            libm::cos(yaw) * libm::cos(pitch),
        );
        let att = Frame::look(f, UP);
        let speed = 80.0 * libm::pow(1.6, -inp.zoom.clamp(-6.0, 6.0));
        pos += att.to_world(inp.travel) * (speed * dt);
        pos.y = pos.y.max(0.5);
        self.free = Some((pos, yaw, pitch));
        View {
            pos,
            att,
            fov: 60.0,
            hide_target: false,
        }
    }

    fn director(&mut self, t: &Target, tower: (V3, Option<f64>), dt: f64, inp: &Input) -> View {
        self.shot_t += dt;
        let d = |p: V3| (t.pos - p).len();
        let receding = |p: V3| (t.pos - p).dot(t.vel) > 0.0;
        let over = match self.shot {
            Shot::FlyBy | Shot::Ground => {
                self.shot_t > self.shot_len || (receding(self.fixed) && d(self.fixed) > t.size * 40.0 + 250.0)
            }
            _ => self.shot_t > self.shot_len,
        };
        if over {
            self.cut(t);
        }
        match self.shot {
            Shot::Tower => self.tower(t, (tower.0, None), inp),
            Shot::Chase => self.chase(t, dt),
            Shot::Orbit => self.orbit(t, dt, dt, &Input::default(), true),
            Shot::Wing => {
                let off = v3(self.side * (t.size * 2.6 + 4.0), t.size * 0.35, t.size * 0.9);
                let pos = t.pos + t.att.to_world(off);
                let aim = t.pos + t.att.f * (t.size * 0.3);
                look_at(pos, aim, t.att.u, 55.0)
            }
            Shot::FlyBy | Shot::Ground => {
                let dist = d(self.fixed);
                let fov = auto_zoom(dist, t.size, 1.6).max(18.0);
                look_at(self.fixed, t.pos, UP, fov)
            }
        }
    }

    fn cut(&mut self, t: &Target) {
        let shots = [
            Shot::Chase,
            Shot::FlyBy,
            Shot::Wing,
            Shot::Tower,
            Shot::Orbit,
            Shot::Ground,
        ];
        let mut s = shots[self.rng.below(shots.len())];
        if s == self.shot {
            s = shots
                [(self.rng.below(shots.len() - 1) + 1 + shots.iter().position(|x| *x == s).unwrap()) % shots.len()];
        }
        self.shot = s;
        self.shot_t = 0.0;
        self.shot_len = 5.0 + self.rng.below(5) as f64;
        self.side = if self.rng.below(2) == 0 { -1.0 } else { 1.0 };
        self.chase = None;
        let speed = t.vel.len().max(30.0);
        let ahead = t.vel * (1.0 / speed);
        match s {
            Shot::FlyBy => {
                // ahead of the aircraft, off to one side: it passes the lens
                let side = t.att.r * self.side;
                let mut p = t.pos + ahead * (speed * 2.8) + side * (t.size * 5.0 + 25.0) + UP * 6.0;
                p.y = p.y.max(3.0);
                self.fixed = p;
                self.shot_len = 9.0;
            }
            Shot::Ground => {
                let side = v3(ahead.z, 0.0, -ahead.x).norm() * self.side;
                let mut p = t.pos + ahead * (speed * 3.5) + side * (t.size * 10.0 + 80.0);
                p.y = 1.6;
                self.fixed = p;
                self.shot_len = 10.0;
            }
            Shot::Orbit => {
                self.orbit_yaw = libm::atan2(-t.att.f.x, -t.att.f.z) + self.side * 0.8;
                self.orbit_pitch = 0.15;
                self.orbit_dist = t.size * 5.0 + 20.0;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Target {
        Target {
            pos: v3(0.0, 300.0, 0.0),
            vel: v3(0.0, 0.0, 150.0),
            att: Frame::default(),
            size: 8.0,
        }
    }

    #[test]
    fn every_mode_looks_at_the_target() {
        let mut rig = Rig::new(3);
        let t = target();
        for m in 0..MODES.len() {
            let mode = Mode::from_index(m);
            for _ in 0..200 {
                let v = rig.update(
                    mode,
                    &t,
                    (v3(300.0, 3.0, 0.0), None),
                    1.0 / 60.0,
                    1.0 / 60.0,
                    &Input::default(),
                );
                assert!(v.pos.is_finite() && v.fov > 1.0 && v.fov < 120.0);
                if mode != Mode::Free && mode != Mode::Cockpit {
                    let to = (t.pos - v.pos).norm();
                    assert!(to.dot(v.att.f) > 0.9, "{:?} looks away", mode);
                }
            }
        }
    }

    #[test]
    fn director_cuts_between_shots() {
        let mut rig = Rig::new(5);
        let mut t = target();
        let mut names = std::collections::BTreeSet::new();
        for _ in 0..(120.0 * 60.0) as usize {
            t.pos += t.vel * (1.0 / 60.0);
            rig.update(
                Mode::Director,
                &t,
                (v3(300.0, 3.0, 0.0), None),
                1.0 / 60.0,
                1.0 / 60.0,
                &Input::default(),
            );
            names.insert(rig.shot_name());
        }
        assert!(names.len() >= 4, "{names:?}");
    }

    #[test]
    fn a_paused_director_holds_its_shot() {
        for m in ["director", "orbit", "chase"] {
            let mode = Mode::from_index(MODES.iter().position(|x| *x == m).unwrap());
            let mut rig = Rig::new(5);
            let t = target();
            let first = rig.update(
                mode,
                &t,
                (v3(300.0, 3.0, 0.0), None),
                1.0 / 60.0,
                1.0 / 60.0,
                &Input::default(),
            );
            let shot = rig.shot_name();
            // a minute of wall time with the simulation clock stopped
            for _ in 0..3600 {
                let v = rig.update(
                    mode,
                    &t,
                    (v3(300.0, 3.0, 0.0), None),
                    1.0 / 60.0,
                    0.0,
                    &Input::default(),
                );
                assert_eq!(rig.shot_name(), shot, "{m}");
                assert!((v.pos - first.pos).len() < 1e-6, "{m} camera moved while paused");
            }
        }
    }
}
