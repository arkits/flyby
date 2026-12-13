//! Landing gear for aircraft parked or rolling on the ground.  The
//! original models (and the detailed ones) are flown gear-up; this reads a
//! model's shape (length, span, where its belly and wings are) and adds a
//! nose gear and two main gears down to the runway, `GEAR_HEIGHT` below
//! the model's origin, where the flight model holds a jet on its wheels.
//! Engine addition: the GPU renderer draws it, the ported show never does.

use super::jets::{loft, Paint, Section};
use crate::impulse::srf::Srf;
use crate::sim::fdm::GEAR_HEIGHT;
use crate::sim::math::{v3, V3};
use std::rc::Rc;

const STRUT: Paint = [196, 199, 204];
const TYRE: Paint = [24, 25, 27];
const HUB: Paint = [150, 152, 156];

/// A round tube of radius `r` from `a` to `b`.
fn tube(s: &mut Srf, a: V3, b: V3, r: f64, paint: Paint) {
    let f = (b - a).norm();
    let side = if f.x.abs() > 0.9 {
        v3(0.0, 0.0, 1.0)
    } else {
        v3(1.0, 0.0, 0.0)
    };
    let u = f.cross(side).norm() * r;
    let w = f.cross(u).norm() * r;
    let sec: [Section; 2] = [(a, u, w), (b, u, w)];
    loft(s, &sec, 8, |_, _| paint);
}

/// A tyre of radius `r` and width `wd` on an axle along x at `c`.
fn tyre(s: &mut Srf, c: V3, r: f64, wd: f64) {
    let h = wd * 0.5;
    let profile = [
        (-h, 0.02),
        (-h, 0.45),
        (-h * 0.85, 0.88),
        (-h * 0.55, 1.0),
        (h * 0.55, 1.0),
        (h * 0.85, 0.88),
        (h, 0.45),
        (h, 0.02),
    ]
    .map(|(dx, k)| (c + v3(dx, 0.0, 0.0), v3(0.0, r * k, 0.0), v3(0.0, 0.0, r * k)));
    loft(s, &profile, 16, |i, _| if i == 0 || i == 6 { HUB } else { TYRE });
}

/// The lowest point of the model near (`x`, `z`), if any part is there.
fn underside(s: &Srf, x: f64, z: f64, rx: f64, rz: f64) -> Option<f64> {
    s.v.iter()
        .filter(|v| (v.p.x - x).abs() < rx && (v.p.z - z).abs() < rz)
        .map(|v| v.p.y)
        .fold(None, |m: Option<f64>, y| Some(m.map_or(y, |m| m.min(y))))
}

/// One gear leg: a strut from the model down to the axle, a drag brace,
/// and its wheels (`pairs` side by side, `rows` one behind the other).
fn leg(s: &mut Srf, x: f64, z: f64, top: f64, ground: f64, r: f64, pairs: usize, rows: usize) {
    let axle = ground + r;
    let sr = (r * 0.22).max(0.06);
    tube(s, v3(x, top + 0.1, z), v3(x, axle + r * 0.4, z), sr, STRUT);
    // a brace forward up into the body
    let mid = v3(x, top - (top - axle) * 0.45, z);
    tube(
        s,
        mid,
        v3(x, top + 0.1, z + (top - axle) * 0.55 + 0.2),
        sr * 0.55,
        STRUT,
    );
    let wd = r * 0.7;
    let spread = if pairs > 1 { wd * 0.62 + sr } else { 0.0 };
    for row in 0..rows {
        let dz = (row as f64 - (rows - 1) as f64 * 0.5) * r * 2.3;
        if rows > 1 {
            tube(s, v3(x, axle, z + dz), v3(x, axle + r * 0.4, z), sr * 0.8, STRUT);
        }
        for k in 0..pairs {
            let dx = if pairs > 1 {
                (k as f64 * 2.0 - 1.0) * spread
            } else {
                0.0
            };
            tyre(s, v3(x + dx, axle, z + dz), r, wd);
        }
    }
}

/// `srf` with its landing gear down.
pub fn with_gear(srf: &Srf) -> Srf {
    let mut s = srf.clone();
    if srf.v.is_empty() {
        return s;
    }
    let (mut x1, mut z0, mut z1, mut y0) = (0.0f64, f64::MAX, f64::MIN, f64::MAX);
    for v in &srf.v {
        x1 = x1.max(v.p.x.abs());
        z0 = z0.min(v.p.z);
        z1 = z1.max(v.p.z);
        y0 = y0.min(v.p.y);
    }
    let len = (z1 - z0).max(1.0);
    let span = (2.0 * x1).max(1.0);
    let ground = (-GEAR_HEIGHT).min(y0 - 0.35);
    let heavy = len > 28.0;
    let r = (len * 0.019).clamp(0.28, 0.62);
    // the nose gear a fifth of the way back, the mains just behind the middle
    let zn = z1 - 0.2 * len;
    let zm = z0 + 0.42 * len;
    let track = (0.12 * span).clamp(0.9, 0.22 * span.max(4.0));
    let near = |x: f64, z: f64| underside(srf, x, z, 0.06 * span + 0.35, 0.05 * len + 0.35).unwrap_or(y0);
    let nose_top = near(0.0, zn);
    leg(
        &mut s,
        0.0,
        zn,
        nose_top,
        ground,
        r * 0.72,
        if heavy { 2 } else { 1 },
        1,
    );
    for side in [-1.0, 1.0] {
        let x = side * track;
        let top = near(x, zm);
        leg(
            &mut s,
            x,
            zm,
            top,
            ground,
            r,
            if heavy { 2 } else { 1 },
            if heavy { 2 } else { 1 },
        );
    }
    s
}

/// Gear-down copies of the models on the ground, kept while their model
/// is (keyed by the source model, which the entry keeps alive).
#[derive(Default)]
pub struct GearCache {
    entries: Vec<(Rc<Srf>, Rc<Srf>)>,
}

impl GearCache {
    /// The gear-down copy of `srf`, made the first time it is asked for.
    pub fn get(&mut self, srf: &Rc<Srf>) -> Rc<Srf> {
        if let Some((_, g)) = self.entries.iter().find(|(m, _)| Rc::ptr_eq(m, srf)) {
            return g.clone();
        }
        let g = Rc::new(with_gear(srf));
        self.entries.push((srf.clone(), g.clone()));
        // models are replaced (detailed ones arrive, imports): drop old ones
        if self.entries.len() > 64 {
            self.entries.remove(0);
        }
        g
    }

    /// The copy already made for `srf`, if any.
    pub fn peek(&self, srf: &Srf) -> Option<&Rc<Srf>> {
        self.entries
            .iter()
            .find(|(m, _)| std::ptr::eq(&**m, srf))
            .map(|(_, g)| g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_aircraft_gets_wheels_on_the_ground() {
        for (name, text) in crate::assets::AIRCRAFT.iter().filter(|(n, _)| *n != "HANGER") {
            let srf = Srf::load_from_lines(&crate::assets::lines(text)).unwrap_or_else(|| panic!("{name}"));
            let g = with_gear(&srf);
            assert!(g.p.len() > srf.p.len() + 60, "{name}");
            let low = g.v.iter().map(|v| v.p.y).fold(f64::MAX, f64::min);
            let body = srf.v.iter().map(|v| v.p.y).fold(f64::MAX, f64::min);
            assert!(low < body - 0.3, "{name}: wheels below the belly");
            assert!(low >= -GEAR_HEIGHT - 0.5, "{name}: wheels near the runway ({low})");
        }
    }
}
