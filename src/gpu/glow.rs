//! Additive glows on the aircraft: engine flames (afterburner with shock
//! diamonds, a faint core at military power) and navigation lights
//! (red / green wing tips, white tail, white strobes, red beacons) that
//! show most at dusk and night.  Positions come from each model's shape,
//! so every aircraft (the original models, imported ones and the
//! simulator's jets) gets them.  CPU-built camera-facing quads; the shader
//! (`fs_glow`) shapes them.

use crate::impulse::srf::Srf;
use crate::impulse::types::*;

use super::scene::SmokeVertex;

/// `SmokeVertex::color.a` of a round glow; flames use [`FLAME`].
const SPRITE: f32 = 0.0;
const FLAME: f32 = 1.0;

/// Where a model's lights and nozzles are (model axes: +x right wing, +y
/// up, +z nose).
#[derive(Clone, Debug, PartialEq)]
pub struct Features {
    pub left_tip: Point,
    pub right_tip: Point,
    pub fin_top: Point,
    pub belly: Point,
    pub back: Point,
    /// Nozzle centres and their radius.
    pub nozzles: Vec<Point>,
    pub nozzle_r: f64,
}

pub fn features(srf: &Srf) -> Option<Features> {
    let pts: Vec<Point> = srf.v.iter().map(|v| v.p).collect();
    if pts.len() < 4 {
        return None;
    }
    let ext = |f: &dyn Fn(&Point) -> f64| pts.iter().copied().max_by(|a, b| f(a).total_cmp(&f(b))).unwrap();
    let right_tip = ext(&|p| p.x);
    let left_tip = ext(&|p| -p.x);
    let (zmin, zmax) = pts
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.z), hi.max(p.z)));
    let len = (zmax - zmin).max(1e-3);
    let span = (right_tip.x - left_tip.x).max(1e-3);
    let fin_top = ext(&|p| p.y - 0.2 * p.x.abs());
    let mid = |p: &Point| p.x.abs() < 0.08 * span && (p.z - (zmin + zmax) * 0.5).abs() < 0.2 * len;
    let belly = pts
        .iter()
        .filter(|p| mid(p))
        .copied()
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap_or(Point::new(0.0, 0.0, 0.0));
    let back = pts
        .iter()
        .filter(|p| p.x.abs() < 0.1 * span)
        .copied()
        .min_by(|a, b| a.z.total_cmp(&b.z))
        .unwrap_or(Point::new(0.0, 0.0, zmin));

    // the nozzles: rings of vertices at the back of the fuselage (or of
    // engine pods), else the fuselage's rearmost slice
    let (nozzles, r) = match rings(&pts, zmin, len, span) {
        Some(found) => found,
        None => {
            let body: Vec<&Point> = pts.iter().filter(|p| p.x.abs() < 0.2 * span).collect();
            let bz = body.iter().fold(f64::MAX, |m, p| m.min(p.z));
            let rear: Vec<&Point> = body.iter().copied().filter(|p| p.z < bz + 0.05 * len).collect();
            let (y0, y1) = rear
                .iter()
                .fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
            let half_h = ((y1 - y0) * 0.5).max(0.012 * len);
            let xmax = rear.iter().fold(0.0f64, |m, p| m.max(p.x.abs()));
            (
                vec![Point::new(0.0, (y0 + y1) * 0.5, bz + 0.01 * len)],
                xmax.min(half_h).max(0.012 * len),
            )
        }
    };
    Some(Features {
        left_tip,
        right_tip,
        fin_top,
        belly,
        back,
        nozzles,
        // (a rim drawn where the pipe tapers still has a full-size flame)
        nozzle_r: r.max(0.024 * len),
    })
}

/// Circles of vertices (nozzle rims) in the rear third: the rearmost ones,
/// mirrored so both sides have them.
fn rings(pts: &[Point], zmin: f64, len: f64, span: f64) -> Option<(Vec<Point>, f64)> {
    let mut by_z: Vec<(i64, Vec<Point>)> = Vec::new();
    for p in pts
        .iter()
        .filter(|p| p.z < zmin + 0.35 * len && p.x.abs() < 0.36 * span)
    {
        let k = libm::round(p.z * 50.0) as i64;
        match by_z.iter_mut().find(|(z, _)| *z == k) {
            Some((_, v)) => v.push(*p),
            None => by_z.push((k, vec![*p])),
        }
    }
    let mut found: Vec<(Point, f64)> = Vec::new();
    for (_, v) in by_z {
        // single-link clusters in the cross-section, at two scales (rims
        // close together, or coarse ones)
        let mut groups: Vec<Vec<Point>> = Vec::new();
        for link in [0.02 * len, 0.035 * len] {
            let mut group: Vec<usize> = (0..v.len()).collect();
            for i in 0..v.len() {
                for j in 0..i {
                    if libm::hypot(v[i].x - v[j].x, v[i].y - v[j].y) < link {
                        let (gi, gj) = (group[i], group[j]);
                        if gi != gj {
                            for g in group.iter_mut() {
                                if *g == gi {
                                    *g = gj;
                                }
                            }
                        }
                    }
                }
            }
            let mut ids: Vec<usize> = group.clone();
            ids.sort_unstable();
            ids.dedup();
            groups.extend(ids.iter().map(|id| {
                v.iter()
                    .zip(&group)
                    .filter(|(_, g)| *g == id)
                    .map(|(p, _)| *p)
                    .collect::<Vec<_>>()
            }));
        }
        for g in groups.into_iter().filter(|g| g.len() >= 6) {
            let (x0, x1, y0, y1) = g.iter().fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |b, p| {
                (b.0.min(p.x), b.1.max(p.x), b.2.min(p.y), b.3.max(p.y))
            });
            let (w, h) = (x1 - x0, y1 - y0);
            if h <= 0.0 || !(0.6..1.7).contains(&(w / h)) {
                continue;
            }
            let c = Point::new((x0 + x1) * 0.5, (y0 + y1) * 0.5, g[0].z);
            let d: Vec<f64> = g.iter().map(|p| libm::hypot(p.x - c.x, p.y - c.y)).collect();
            let r = d.iter().sum::<f64>() / d.len() as f64;
            let spread = d.iter().map(|x| (x - r).abs()).fold(0.0, f64::max);
            let known = found
                .iter()
                .any(|(o, _)| libm::hypot(o.x - c.x, o.y - c.y) < 0.5 * r && o.z == c.z);
            if r > 0.012 * len && r < 0.07 * len && spread < 0.3 * r && !known {
                found.push((c, r));
            }
        }
    }
    // a left / right pair of nozzles wins over a single ring (a tail cone)
    let paired = |c: &Point| {
        found
            .iter()
            .any(|(o, _)| (o.x + c.x).abs() < 0.02 * len && (o.z - c.z).abs() < 0.02 * len && c.x.abs() > 0.02 * len)
    };
    let pairs: Vec<(Point, f64)> = found.iter().filter(|(c, _)| paired(c)).cloned().collect();
    let pool = if pairs.is_empty() { found } else { pairs };
    let back = pool.iter().map(|(c, _)| c.z).fold(f64::MAX, f64::min);
    let mut keep: Vec<(Point, f64)> = Vec::new();
    for (c, r) in pool.into_iter().filter(|(c, _)| c.z < back + 0.03 * len) {
        // (one ring per nozzle: the rearmost)
        match keep.iter_mut().find(|(o, _)| (o.x - c.x).abs() < 0.02 * len) {
            Some(k) if c.z < k.0.z => *k = (c, r),
            Some(_) => {}
            None => keep.push((c, r)),
        }
    }
    if keep.is_empty() {
        return None;
    }
    // one side only (a model drawn half-symmetric): mirror it
    let mirrored: Vec<(Point, f64)> = keep
        .iter()
        .filter(|(c, _)| c.x.abs() > 0.05 * len)
        .filter(|(c, _)| !keep.iter().any(|(o, _)| (o.x + c.x).abs() < 0.02 * len))
        .map(|(c, r)| (Point::new(-c.x, c.y, c.z), *r))
        .collect();
    keep.extend(mirrored);
    let r = keep.iter().map(|k| k.1).sum::<f64>() / keep.len() as f64;
    Some((keep.into_iter().map(|(c, _)| c).collect(), r))
}

/// One aircraft's glows.
pub struct Glowing<'a> {
    pub srf: &'a Srf,
    pub pose: PosAtt,
    /// Engine output 0..1 (afterburner above 0.85).
    pub thrust: f64,
}

fn quad(out: &mut Vec<SmokeVertex>, c: [Point; 4], color: [f32; 4], uv: [[f32; 2]; 4]) {
    let v = |i: usize| SmokeVertex {
        pos: [c[i].x as f32, c[i].y as f32, c[i].z as f32],
        color,
        uv: uv[i],
    };
    out.extend([v(0), v(1), v(2), v(0), v(2), v(3)]);
}

fn add(a: &Point, b: &Point) -> Point {
    Point::new(a.x + b.x, a.y + b.y, a.z + b.z)
}
fn sub(a: &Point, b: &Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y, a.z - b.z)
}
fn scale(a: &Point, k: f64) -> Point {
    Point::new(a.x * k, a.y * k, a.z * k)
}
fn dot(a: &Point, b: &Point) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}
fn cross(a: &Point, b: &Point) -> Point {
    Point::new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}
fn unit(a: &Point) -> Point {
    let l = libm::sqrt(dot(a, a));
    if l > 1e-9 {
        scale(a, 1.0 / l)
    } else {
        Point::new(0.0, 1.0, 0.0)
    }
}

/// A camera-facing round glow of radius `r` at `p`.
fn sprite(out: &mut Vec<SmokeVertex>, eye: &Point, p: &Point, r: f64, rgb: [f32; 3]) {
    let view = unit(&sub(p, eye));
    let side = unit(&cross(&view, &Point::new(0.0, 1.0, 0.0)));
    let side = if dot(&side, &side) < 0.5 {
        Point::new(1.0, 0.0, 0.0)
    } else {
        side
    };
    let up = unit(&cross(&side, &view));
    let (s, u) = (scale(&side, r), scale(&up, r));
    quad(
        out,
        [
            sub(&sub(p, &s), &u),
            sub(&add(p, &s), &u),
            add(&add(p, &s), &u),
            add(&sub(p, &s), &u),
        ],
        [rgb[0], rgb[1], rgb[2], SPRITE],
        [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]],
    );
}

/// Append every aircraft's glows.  `night` is 0 in daylight, 1 at night;
/// `px` is the world size of one pixel at unit distance.
pub fn push(out: &mut Vec<SmokeVertex>, planes: &[Glowing], eye: &Point, time: f64, night: f32, px: f64) {
    for (k, g) in planes.iter().enumerate() {
        let Some(f) = features(g.srf) else { continue };
        let axs = make_axis(&g.pose);
        let w = |p: &Point| conv_l2g(p, &axs);
        let dist = libm::sqrt(dot(&sub(&g.pose.p, eye), &sub(&g.pose.p, eye)));

        // engine flames along the tail pipe
        let back = unit(&sub(&w(&Point::new(0.0, 0.0, -1.0)), &w(&Point::new(0.0, 0.0, 0.0))));
        let ab = ((g.thrust - 0.85) / 0.15).clamp(0.0, 1.0);
        let power = g.thrust.clamp(0.0, 1.0);
        if power > 0.05 {
            let r = f.nozzle_r * 0.85;
            let flicker = 0.92 + 0.08 * libm::sin(time * 37.0 + k as f64 * 1.7) * libm::sin(time * 23.0);
            let len = r * (2.0 + 2.5 * power + 14.0 * ab) * flicker;
            let width = r * (1.0 + 0.25 * ab);
            let strength = (0.4 + 0.4 * power + 0.9 * ab) as f32;
            for n in &f.nozzles {
                let a = w(n);
                let b = add(&a, &scale(&back, len));
                let view = unit(&sub(&a, eye));
                let side = unit(&cross(&back, &view));
                let s = scale(&side, width);
                quad(
                    out,
                    [sub(&a, &s), add(&a, &s), add(&b, &s), sub(&b, &s)],
                    [strength, ab as f32, (k % 7) as f32, FLAME],
                    [[-1.0, 0.0], [1.0, 0.0], [1.0, 1.0], [-1.0, 1.0]],
                );
                // seen from behind the flame is end-on: the hot nozzle
                let end_on = dot(&back, &view).abs() as f32;
                let hot = [1.0, 0.55 + 0.25 * ab as f32, 0.25 + 0.4 * ab as f32];
                let i = (0.2 + 0.35 * ab as f32) * end_on * end_on * strength;
                sprite(out, eye, &add(&a, &scale(&back, r * 0.2)), r * 0.85, hot.map(|c| c * i));
            }
        }

        // navigation lights: tiny by day, bright haloes at night
        let size = |base: f64| (base * (0.3 + 0.7 * night as f64)).max(dist * px * 1.6);
        let day_i = 0.35 + 1.1 * night;
        let out_by = |p: &Point, dx: f64| Point::new(p.x + dx, p.y, p.z);
        let left = w(&out_by(&f.left_tip, -0.05));
        let right = w(&out_by(&f.right_tip, 0.05));
        sprite(out, eye, &left, size(0.45), [1.0 * day_i, 0.05 * day_i, 0.03 * day_i]);
        sprite(out, eye, &right, size(0.45), [0.05 * day_i, 1.0 * day_i, 0.35 * day_i]);
        sprite(
            out,
            eye,
            &w(&f.back),
            size(0.5),
            [0.8 * day_i, 0.8 * day_i, 0.75 * day_i],
        );
        // anti-collision lights, each aircraft on its own beat
        let t = time + k as f64 * 0.37;
        let strobe = {
            let ph = t.rem_euclid(1.3);
            if ph < 0.05 || (0.16..0.21).contains(&ph) {
                1.0
            } else {
                0.0
            }
        };
        if strobe > 0.0 {
            let i = 1.4 + 2.0 * night;
            for p in [&left, &right] {
                sprite(out, eye, p, size(1.4), [i, i, i * 1.05]);
            }
            sprite(out, eye, &w(&f.fin_top), size(1.0), [i, i, i * 1.05]);
        }
        let beacon = (t * 1.1).rem_euclid(1.0);
        if beacon < 0.14 {
            let fade = (1.0 - beacon / 0.14) as f32;
            let i = (0.6 + 1.6 * night) * fade;
            sprite(out, eye, &w(&f.belly), size(0.9), [i, 0.08 * i, 0.04 * i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(name: &str) -> Srf {
        let text = crate::assets::AIRCRAFT.iter().find(|(n, _)| *n == name).unwrap().1;
        Srf::load_from_lines(&crate::assets::lines(text)).unwrap()
    }

    #[test]
    fn lights_on_the_tips_and_nozzles_at_the_back() {
        for name in ["F16", "F15", "SU27", "T4BLUE", "F18", "MIG21", "TU160SPD"] {
            let f = features(&model(name)).unwrap();
            assert!(f.left_tip.x < 0.0 && f.right_tip.x > 0.0, "{name}");
            assert!(
                f.nozzles.iter().all(|n| n.z < f.left_tip.z.max(f.right_tip.z)),
                "{name}"
            );
            assert!(f.nozzle_r > 0.0, "{name}");
        }
        // twin-engined fighters get two flames
        for name in ["F15", "SU27", "F18", "F14SPRD"] {
            assert_eq!(features(&model(name)).unwrap().nozzles.len(), 2, "{name}");
        }
        assert_eq!(features(&model("F16")).unwrap().nozzles.len(), 1);
    }

    #[test]
    fn detailed_models_keep_their_lights_and_flames() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/models");
        for (name, nozzles) in [("F16", 1), ("F18", 2), ("SU27", 2)] {
            let bytes = std::fs::read(dir.join(format!("{name}.glb"))).unwrap();
            let srf = crate::engine::model::import(&bytes, &|_| None, Some(&model(name)))
                .unwrap()
                .srf;
            let f = features(&srf).unwrap();
            assert!(f.left_tip.x < 0.0 && f.right_tip.x > 0.0, "{name}");
            assert_eq!(f.nozzles.len(), nozzles, "{name}: {:?}", f.nozzles);
            // the nozzles are at the back, near the original's
            let o = features(&model(name)).unwrap();
            for a in &f.nozzles {
                let near = o
                    .nozzles
                    .iter()
                    .any(|b| (a.z - b.z).abs() < 1.5 && (a.x - b.x).abs() < 0.6);
                assert!(near, "{name}: {a:?} vs {:?}", o.nozzles);
            }
            eprintln!(
                "{name}: {} faces, nozzles {:?} r {}",
                srf.p.len(),
                f.nozzles,
                f.nozzle_r
            );
        }
    }

    #[test]
    fn strobes_blink() {
        let srf = model("F16");
        let plane = Glowing {
            srf: &srf,
            pose: PosAtt::default(),
            thrust: 1.0,
        };
        let eye = Point::new(0.0, 5.0, -60.0);
        let mut on = Vec::new();
        let mut off = Vec::new();
        push(&mut on, std::slice::from_ref(&plane), &eye, 0.01, 1.0, 0.002);
        push(&mut off, std::slice::from_ref(&plane), &eye, 0.5, 1.0, 0.002);
        assert!(on.len() > off.len());
        assert!(off.iter().any(|v| v.color[3] == FLAME));
    }
}
