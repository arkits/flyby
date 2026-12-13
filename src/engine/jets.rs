//! Original simulator aircraft, lofted from elliptical stations in local metres.
//! Keep these meshes separate from the port's model table and imported glTFs.
use crate::impulse::srf::{Srf, SrfPolygon, SrfVertex};
use crate::impulse::types::Color;
use crate::sim::math::{v3, V3};
use std::rc::Rc;

pub struct Jet {
    pub name: &'static str,
    pub model: Rc<Srf>,
    ground: Rc<Srf>,
    pub trainer: &'static str,
}

impl Jet {
    pub fn mesh(&self, on_ground: bool) -> &Rc<Srf> {
        if on_ground {
            &self.ground
        } else {
            &self.model
        }
    }
}

pub(super) type Paint = [i32; 3];
const PEARL: Paint = [226, 231, 234];
const INK: Paint = [21, 40, 62];
const GLASS: Paint = [7, 22, 199];
const ALLOY: Paint = [117, 129, 136];

// Each section has a centre and two perpendicular semi-axis vectors.
pub(super) type Section = (V3, V3, V3);

/// Catmull-Rom between sections (ends repeated), `sub` steps per span.
fn smooth(sections: &[Section], sub: usize) -> Vec<(Section, usize)> {
    let n = sections.len();
    let at = |i: isize| sections[i.clamp(0, n as isize - 1) as usize];
    let cr = |p0: V3, p1: V3, p2: V3, p3: V3, t: f64| {
        let (t2, t3) = (t * t, t * t * t);
        (p1 * 2.0 + (p2 - p0) * t + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2 + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t3)
            * 0.5
    };
    let mut out = Vec::new();
    for i in 0..n - 1 {
        let (a, b, c, d) = (
            at(i as isize - 1),
            at(i as isize),
            at(i as isize + 1),
            at(i as isize + 2),
        );
        for k in 0..sub {
            let t = k as f64 / sub as f64;
            out.push((
                (
                    cr(a.0, b.0, c.0, d.0, t),
                    cr(a.1, b.1, c.1, d.1, t),
                    cr(a.2, b.2, c.2, d.2, t),
                ),
                i,
            ));
        }
    }
    out.push((sections[n - 1], n - 1));
    out
}

/// A lofted skin: sections smoothed `sub` times along, `count` × `around`
/// facets around.  `paint` sees the original section and facet indices.
fn loft_fine(
    s: &mut Srf,
    sections: &[Section],
    count: usize,
    sub: usize,
    around: usize,
    paint: impl Fn(usize, usize) -> Paint,
) {
    let fine = smooth(sections, sub);
    let rings: Vec<Section> = fine.iter().map(|(sec, _)| *sec).collect();
    let first = s.p.len();
    loft(s, &rings, count * around, |_, _| [0, 0, 0]);
    for (k, p) in s.p[first..].iter_mut().enumerate() {
        let (i, j) = (k / (count * around), k % (count * around));
        let [r, g, b] = paint(fine[i].1, j / around);
        p.col = Color::rgb(r, g, b);
    }
}

pub(super) fn loft(s: &mut Srf, sections: &[Section], count: usize, paint: impl Fn(usize, usize) -> Paint) {
    let base = s.v.len();
    let at = |i: usize, j: usize| {
        let (c, u, v) = sections[i];
        let a = std::f64::consts::TAU * j as f64 / count as f64;
        c + u * libm::cos(a) + v * libm::sin(a)
    };
    for (i, (c, _, _)) in sections.iter().enumerate() {
        for j in 0..count {
            let p = at(i, j);
            let along = at((i + 1).min(sections.len() - 1), j) - at(i.saturating_sub(1), j);
            let tangent = at(i, (j + 1) % count) - at(i, (j + count - 1) % count);
            let mut n = tangent.cross(along).norm();
            if n.dot(p - *c) < 0.0 {
                n = -n;
            }
            s.v.push(SrfVertex {
                p: p.pt(),
                n: n.pt(),
                r: true,
            });
        }
    }
    for i in 0..sections.len() - 1 {
        for j in 0..count {
            let a = base + i * count + j;
            let b = base + i * count + (j + 1) % count;
            let ids = [a, b, b + count, a + count];
            let sum = |f: fn(&SrfVertex) -> V3| ids.iter().fold(V3::default(), |acc, k| acc + f(&s.v[*k]));
            let center = sum(|v| V3::from_pt(&v.p)) * 0.25;
            let normal = sum(|v| V3::from_pt(&v.n)).norm();
            let [r, g, b] = paint(i, j);
            s.p.push(SrfPolygon {
                center: center.pt(),
                normal: normal.pt(),
                vt: ids.to_vec(),
                col: Color::rgb(r, g, b),
                ..Default::default()
            });
        }
    }
}

/// A small glowing light (unlit, so it reads at night and blooms).
fn lamp(s: &mut Srf, at: V3, r: f64, paint: Paint) {
    let first = s.p.len();
    let rings = [(-1.0, 0.05), (-0.6, 0.8), (0.0, 1.0), (0.6, 0.8), (1.0, 0.05)]
        .map(|(dz, k)| (at + v3(0., 0., dz * r), v3(r * k, 0., 0.), v3(0., r * k, 0.)));
    loft(s, &rings, 8, |_, _| paint);
    for p in &mut s.p[first..] {
        p.bright = true;
    }
}

fn body(x: f64, y: f64, z: f64, w: f64, h: f64) -> Section {
    (v3(x, y, z), v3(w, 0., 0.), v3(0., h, 0.))
}

pub fn build(name: &str) -> Option<Jet> {
    let (name, trainer, accent, twin) = match name {
        "Swift" => ("Swift", "T4BLUE", [213, 42, 18], false),
        "Meridian" => ("Meridian", "T400", [0, 124, 145], true),
        _ => return None,
    };
    let mut s = Srf::default();
    let width = if twin { 0.87 } else { 0.64 };
    let sections = [
        (-6.3, 0.41, 0.04),
        (-5.8, 0.37, 0.24),
        (-4.2, 0.21, 0.54),
        (-2.5, 0.07, 0.86),
        (-1.2, 0., 1.),
        (0., 0., 1.),
        (1.8, 0., 1.),
        (2.7, 0., 0.98),
        (3.55, -0.03, 0.87),
        (4.4, -0.1, 0.72),
        (5.2, -0.15, 0.5),
        (5.9, -0.19, 0.27),
        (6.35, -0.2, 0.09),
        (6.47, -0.2, 0.01),
    ]
    .map(|(z, y, r)| body(0., y, z, r * width, r * width * 1.15));
    loft_fine(&mut s, &sections, 32, 3, 2, |i, j| match j {
        16 | 31 => accent,
        18..=29 => INK,
        _ if i == 11 => ALLOY,
        _ => PEARL,
    });
    // Bubble canopy with painted transverse bows, or a short cabin windshield.
    let aft = if twin { 2.15 } else { -1.35 };
    let top = if twin { 1.0 } else { 1.13 };
    let front = if twin { 4.3 } else { 4.15 };
    let mut hood = Vec::new();
    // a long teardrop: blunt behind, raked windshield in front
    for t in [0., 0.08, 0.2, 0.34, 0.5, 0.52, 0.66, 0.8, 0.9, 0.97, 1.] {
        let u: f64 = 2.0 * t - 1.0;
        let scale = libm::sqrt(1.0 - u * u * if u > 0.0 { 1.0 } else { 0.92 }).max(0.03);
        hood.push(body(
            0.,
            0.5,
            aft + (front - aft) * t,
            width * 0.66 * scale,
            (top - 0.5) * scale,
        ));
    }
    loft_fine(&mut s, &hood, 24, 2, 2, |i, _| if i == 4 { INK } else { GLASS });
    for side in [-1., 1.] {
        let span = if twin { 7.15 } else { 5.35 };
        // Tapered wing with dihedral, a swept leading edge and coloured tips.
        let wing = [
            (0.06, 1.51),
            (0.20, 1.35),
            (0.62, 0.86),
            (0.84, 0.61),
            (0.87, 0.56),
            (0.99, 0.39),
            (1., 0.06),
        ]
        .map(|(t, chord)| {
            (
                v3(
                    side * span * t,
                    -0.28 + 0.46 * t,
                    -0.25 - t * if twin { 1.3 } else { 2.05 },
                ),
                v3(0., 0., chord),
                v3(0., chord * 0.115, 0.),
            )
        });
        loft_fine(&mut s, &wing, 20, 3, 1, |i, j| match (i, j) {
            (3, _) => INK,
            (4.., _) => accent,
            (_, 0 | 19) => ALLOY,
            (_, 9 | 10) => INK,
            _ => PEARL,
        });
        let tail_y = if twin { 2.41 } else { 0.52 };
        let tail = [(0., 0.89), (0.78, 0.42), (0.97, 0.34), (1., 0.02)].map(|(t, c)| {
            (
                v3(side * t * 2.42, tail_y + t * 0.12, -4.84 - t * 0.98),
                v3(0., 0., c),
                v3(0., c * 0.11, 0.),
            )
        });
        loft_fine(&mut s, &tail, 12, 2, 1, |i, _| if i == 0 { PEARL } else { accent });
        // Rolled intake lips and a recessed dark exhaust surrounded by metal.
        let (x, y, z, r) = if twin {
            (1.25 * side, 0.48, -2.7, 0.46)
        } else {
            (0.68 * side, -0.18, -0.92, 0.36)
        };
        let pod = [
            (-1.85, 0.04),
            (-1.88, 0.55),
            (-1.84, 0.63),
            (-1.59, 0.73),
            (-1.55, 0.76),
            (-0.91, 0.95),
            (0., 1.),
            (1.1, 1.),
            (1.25, 0.96),
            (1.32, 0.84),
            (1.24, 0.77),
            (1.06, 0.02),
        ]
        .map(|(dz, k)| body(x, y, z + dz, r * k, r * k));
        loft_fine(&mut s, &pod, 20, 1, 1, |i, _| match i {
            0 | 10 => [13, 18, 23],
            1..=3 | 8 | 9 => ALLOY,
            6 => accent,
            _ => PEARL,
        });
        if twin {
            let mount = [0.42, 1.22].map(|dx| (v3(side * dx, 0.38, -2.6), v3(0., 0., 0.68), v3(0., 0.085, 0.)));
            loft(&mut s, &mount, 10, |_, _| PEARL);
            for i in 0..6 {
                let z = 1.88 - 0.51 * i as f64;
                let rings = [(-0.13, 0.06), (-0.10, 0.82), (0., 1.), (0.10, 0.82), (0.13, 0.06)]
                    .map(|(dz, k)| body(side * 0.836, 0.22, z + dz, 0.046 * k, 0.155 * k));
                loft(&mut s, &rings, 10, |_, _| INK);
            }
        }
    }
    let fin = [
        (0.18, 1.28),
        (0.74, 1.04),
        (1.57, 0.78),
        (1.72, 0.73),
        (2.36, 0.56),
        (2.49, 0.49),
        (2.51, 0.025),
    ]
    .map(|(y, c)| (v3(0., y, -4.17 - y * 0.60), v3(c * 0.11, 0., 0.), v3(0., 0., c)));
    loft_fine(&mut s, &fin, 16, 3, 1, |i, _| match i {
        2 => PEARL,
        3 | 4 => accent,
        _ => INK,
    });
    // Navigation lights: red on the left wing tip, green on the right,
    // white strobes on the tail and under the belly.
    let span = if twin { 7.15 } else { 5.35 };
    let sweep = if twin { 1.3 } else { 2.05 };
    for (side, paint) in [(-1.0, [255, 30, 20]), (1.0, [40, 255, 90])] {
        lamp(&mut s, v3(side * (span + 0.05), 0.2, -0.25 - sweep + 0.1), 0.07, paint);
    }
    lamp(&mut s, v3(0., 2.53, -5.72), 0.06, [255, 255, 255]);
    lamp(&mut s, v3(0., -0.62 * width / 0.64, 0.6), 0.06, [255, 40, 30]);
    let mut extent = V3::default();
    for v in &s.v {
        extent.x = extent.x.max(v.p.x.abs());
        extent.y = extent.y.max(v.p.y.abs());
        extent.z = extent.z.max(v.p.z.abs());
    }
    s.bbox = std::array::from_fn(|i| {
        let sign = |bit| if i & bit == 0 { 1. } else { -1. };
        v3(sign(1) * extent.x, sign(2) * extent.y, sign(4) * extent.z).pt()
    });
    let mut ground = s.clone();
    let axle = 0.29 - crate::sim::fdm::GEAR_HEIGHT;
    for (x, z) in [(0., 3.35), (-1.44, -0.89), (1.44, -0.89)] {
        let leg = [(-0.19, 0.09), (-0.99, 0.09), (-1.02, 0.058), (axle, 0.058)]
            .map(|(y, r)| (v3(x, y, z), v3(r, 0., 0.), v3(0., 0., r)));
        loft(&mut ground, &leg, 8, |i, _| if i == 0 { ALLOY } else { PEARL });
        let wheel = [
            (-0.12, 0.01),
            (-0.12, 0.14),
            (-0.10, 0.26),
            (-0.065, 0.29),
            (0.065, 0.29),
            (0.10, 0.26),
            (0.12, 0.14),
            (0.12, 0.01),
        ]
        .map(|(dx, r)| (v3(x + dx, axle, z), v3(0., r, 0.), v3(0., 0., r)));
        loft(&mut ground, &wheel, 16, |i, _| {
            if i == 0 || i == 6 {
                ALLOY
            } else {
                [25, 26, 28]
            }
        });
    }
    Some(Jet {
        ground: Rc::new(ground),
        name,
        trainer,
        model: Rc::new(s),
    })
}
#[cfg(test)]
mod tests {
    #[test]
    fn detailed_but_bounded() {
        for n in ["Swift", "Meridian"] {
            let j = super::build(n).unwrap();
            let p = j.model.p.len();
            assert!((3000..6000).contains(&p), "{n}: {p} polygons");
            assert!(
                j.model.p.iter().filter(|p| p.bright).count() >= 4 * 32,
                "{n} has its lights"
            );
        }
    }
}
