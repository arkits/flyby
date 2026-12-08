//! Vectors and orientation frames for the simulator.  World axes are the
//! original's: x right (east), y up, z forward (north); a body frame is its
//! right, up and forward axes in world coordinates.  All transcendental
//! math goes through `libm`, so every target simulates identically.

use crate::impulse::calc::{angle_to_vector, vector_to_angle};
use crate::impulse::types::{Angle, Point};
use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub const fn v3(x: f64, y: f64, z: f64) -> V3 {
    V3 { x, y, z }
}

pub const UP: V3 = v3(0.0, 1.0, 0.0);

impl V3 {
    pub fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: V3) -> V3 {
        v3(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn len(self) -> f64 {
        libm::sqrt(self.dot(self))
    }

    /// Unit vector (zero stays zero).
    pub fn norm(self) -> V3 {
        let l = self.len();
        if l > 1e-12 {
            self * (1.0 / l)
        } else {
            V3::default()
        }
    }

    pub fn lerp(self, o: V3, t: f64) -> V3 {
        self + (o - self) * t
    }

    /// The component perpendicular to unit vector `n`.
    pub fn reject(self, n: V3) -> V3 {
        self - n * self.dot(n)
    }

    pub fn pt(self) -> Point {
        Point::new(self.x, self.y, self.z)
    }

    pub fn from_pt(p: &Point) -> V3 {
        v3(p.x, p.y, p.z)
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, k: f64) -> V3 {
        v3(self.x * k, self.y * k, self.z * k)
    }
}
impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        v3(-self.x, -self.y, -self.z)
    }
}
impl AddAssign for V3 {
    fn add_assign(&mut self, o: V3) {
        *self = *self + o;
    }
}
impl SubAssign for V3 {
    fn sub_assign(&mut self, o: V3) {
        *self = *self - o;
    }
}

/// An orientation: body right, up and forward axes in world coordinates
/// (`f = r x u`, `u = f x r`, `r = u x f`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub r: V3,
    pub u: V3,
    pub f: V3,
}

impl Default for Frame {
    fn default() -> Self {
        Frame {
            r: v3(1.0, 0.0, 0.0),
            u: v3(0.0, 1.0, 0.0),
            f: v3(0.0, 0.0, 1.0),
        }
    }
}

impl Frame {
    /// Facing `f` with `up` as close to `u` as possible.
    pub fn look(f: V3, u: V3) -> Frame {
        let f = f.norm();
        let mut r = u.cross(f).norm();
        if r.len() < 0.5 {
            // looking straight up or down: any right vector will do
            r = v3(0.0, 0.0, 1.0).cross(f).norm();
            if r.len() < 0.5 {
                r = v3(1.0, 0.0, 0.0);
            }
        }
        Frame { r, u: f.cross(r), f }
    }

    /// Compass heading (degrees, 0 = +z, 90 = +x).
    pub fn heading_deg(f: V3) -> f64 {
        let h = libm::atan2(f.x, f.z).to_degrees();
        if h < 0.0 {
            h + 360.0
        } else {
            h
        }
    }

    /// Pitch of the nose above the horizon (radians).
    pub fn pitch(&self) -> f64 {
        libm::asin(self.f.y.clamp(-1.0, 1.0))
    }

    /// Bank (radians, positive = right wing down).
    pub fn bank(&self) -> f64 {
        libm::atan2(-self.r.y, self.u.y)
    }

    /// Nose up by `a` radians.
    pub fn pitch_by(&mut self, a: f64) {
        let (s, c) = (libm::sin(a), libm::cos(a));
        let f = self.f * c + self.u * s;
        self.u = self.u * c - self.f * s;
        self.f = f;
    }

    /// Roll right (right wing down) by `a` radians.
    pub fn roll_by(&mut self, a: f64) {
        let (s, c) = (libm::sin(a), libm::cos(a));
        let r = self.r * c - self.u * s;
        self.u = self.u * c + self.r * s;
        self.r = r;
    }

    /// Nose right by `a` radians.
    pub fn yaw_by(&mut self, a: f64) {
        let (s, c) = (libm::sin(a), libm::cos(a));
        let f = self.f * c + self.r * s;
        self.r = self.r * c - self.f * s;
        self.f = f;
    }

    pub fn orthonormalize(&mut self) {
        *self = Frame::look(self.f, self.u);
    }

    pub fn lerp(&self, o: &Frame, t: f64) -> Frame {
        Frame::look(self.f.lerp(o.f, t), self.u.lerp(o.u, t))
    }

    /// Body to world.
    pub fn to_world(&self, v: V3) -> V3 {
        self.r * v.x + self.u * v.y + self.f * v.z
    }

    /// World to body.
    pub fn to_body(&self, v: V3) -> V3 {
        v3(v.dot(self.r), v.dot(self.u), v.dot(self.f))
    }

    /// The renderer's angle (`BiVectorToAngle`).
    pub fn angle(&self) -> Angle {
        vector_to_angle(&self.f.pt(), &self.u.pt())
    }

    /// From the renderer's angle (`BiAngleToVector`).
    pub fn from_angle(a: &Angle) -> Frame {
        let (f, u) = angle_to_vector(a);
        Frame::look(V3::from_pt(&f), V3::from_pt(&u))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V3, b: V3) -> bool {
        (a - b).len() < 1e-3
    }

    #[test]
    fn frame_matches_renderer_angles() {
        let mut fr = Frame::default();
        fr.yaw_by(0.4);
        fr.pitch_by(0.3);
        fr.roll_by(-0.7);
        let back = Frame::from_angle(&fr.angle());
        assert!(close(back.f, fr.f) && close(back.u, fr.u) && close(back.r, fr.r));
        // the renderer's local +x is the body's right
        let a = fr.angle();
        let r = crate::impulse::types::rot_l2g(&Point::new(1.0, 0.0, 0.0), &a);
        assert!(close(V3::from_pt(&r), fr.r));
    }

    #[test]
    fn rotation_senses() {
        let mut fr = Frame::default();
        fr.roll_by(0.5);
        assert!(fr.bank() > 0.49 && fr.r.y < 0.0, "roll right lowers the right wing");
        let mut fr = Frame::default();
        fr.pitch_by(0.3);
        assert!((fr.pitch() - 0.3).abs() < 1e-9);
        let mut fr = Frame::default();
        fr.yaw_by(0.5);
        assert!(fr.f.x > 0.0 && (Frame::heading_deg(fr.f) - 0.5f64.to_degrees()).abs() < 1e-6);
    }
}
