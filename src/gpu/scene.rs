//! Building the GPU scene from the simulation: world-space vertex lists for
//! the field, aircraft, ground pictures, grid, smoke and shadow, plus the
//! camera.  Pure CPU code (no wgpu), so it is shared by every target and
//! unit-testable.
//!
//! Coordinates are Blue Impulse's (left-handed: x right, y up, z forward);
//! all transforms go through the port's own `conv_l2g` / `rot_g2l` so the
//! GPU sees exactly the poses the software renderer uses.

mod airport;

use std::rc::Rc;

use crate::aurora::smoke::{
    SmokeAttr, SmokeClass, SmokeInst, ARS_RIBBONSMOKE, ARS_SOLIDSMOKE, ARS_TRAILSMOKE, ARS_WIRESMOKE,
};
use crate::flyby::SceneParts;
use crate::impulse::calc::{conv_pos_l2g, pitch_up};
use crate::impulse::field::Field;
use crate::impulse::pc2::{Pc2, BIP2_LINESEQ, BIP2_POLYG, BIP2_POLYLINE, BIP2_PSET};
use crate::impulse::srf::Srf;
use crate::impulse::types::*;

/// Material in `Vertex::color[3]`.
pub const MAT_UNLIT: f32 = 0.0;
pub const MAT_MATTE: f32 = 1.0;
pub const MAT_METAL: f32 = 2.0;
/// Ground markings (runway): asphalt grain, worn paint.
pub const MAT_MARKING: f32 = 3.0;
/// Field buildings: concrete grain and panel seams.
pub const MAT_BUILDING: f32 = 4.0;
/// Terrain: the ground's noise.
pub const MAT_TERRAIN: f32 = 5.0;
pub const MAT_LAMP: f32 = 6.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// sRGB colour 0..1 and the material (`MAT_*`).
    pub color: [f32; 4],
    /// Aircraft only: the point in the model's own frame (metres) and the
    /// model's length, for skin detail that stays put; zero elsewhere.
    pub local: [f32; 4],
}

/// Translucent smoke vertex.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SmokeVertex {
    pub pos: [f32; 3],
    /// Premultiplied-later colour and alpha.
    pub color: [f32; 4],
    /// x: -1..1 across the band (soft edges), y: unused.
    pub uv: [f32; 2],
}

/// Field geometry, built once per field.
#[derive(Default)]
pub struct FieldMesh {
    pub simulator: bool,
    pub id: u64,
    /// Buildings, terrain, upright pictures (depth tested).
    pub opaque: Vec<Vertex>,
    /// Pictures laid on the ground (runway markings), drawn in order over
    /// the ground plane.
    pub decals: Vec<Vertex>,
    pub decal_lines: Vec<Vertex>,
}

#[derive(Clone, Copy, Default)]
pub struct Weather {
    pub seconds: f32,
    pub light: [f32; 3],
    pub day: f32,
    pub dusk: f32,
    pub cover: f32,
    pub rain: f32,
    pub mist: f32,
}

pub struct Scene {
    pub weather: Weather,
    /// Shared only while an unchanged menu background is on screen.
    pub frozen: Option<Rc<()>>,
    pub field: Option<Rc<FieldMesh>>,
    pub aircraft: Vec<Vertex>,
    pub shadow: Vec<Vertex>,
    pub grid: Vec<Vertex>,
    pub smoke: Vec<SmokeVertex>,
    /// Additive engine flames and navigation lights (`glow`).
    pub glow: Vec<SmokeVertex>,
    /// Clip-from-world (column-major) and its inverse.
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub eye: [f32; 3],
    pub sky: [f32; 3],
    pub ground: [f32; 3],
    pub draw_sky: bool,
    /// Draw the mountains around the field (`sim::terrain`).
    pub terrain: bool,
    /// Trees on the photographs' forests (`trees`).
    pub trees: bool,
    pub simulator: bool,
    /// Distance at which fog is ~63% (0 = no fog).
    pub fog_dist: f32,
    pub time: f32,
}

pub const NEAR: f64 = 2.5;
pub const FAR: f64 = 60000.0;

fn col(c: &Color) -> [f32; 3] {
    let f = |v: u32| (v.min(255) as f32) / 255.0;
    [f(c.r), f(c.g), f(c.b)]
}

fn p3(p: &Point) -> [f32; 3] {
    [p.x as f32, p.y as f32, p.z as f32]
}

fn normalize(p: &Point) -> Point {
    let l = libm::sqrt(p.x * p.x + p.y * p.y + p.z * p.z);
    if l > 1e-12 {
        Point::new(p.x / l, p.y / l, p.z / l)
    } else {
        Point::new(0.0, 1.0, 0.0)
    }
}

fn cross(a: &Point, b: &Point) -> Point {
    Point::new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}

/// Append an SRF model at `pos` as world-space triangles.
pub fn push_srf(out: &mut Vec<Vertex>, srf: &Srf, pos: &PosAtt, material: f32) {
    mesh_srf(out, srf, pos, material, false);
}

// Project an edge midpoint onto both endpoint tangent planes. Use the
// same displacement from either face so the silhouette stays watertight.
fn rounded_midpoint(a: Vertex, b: Vertex, round: bool) -> Vertex {
    let mut m = a;
    let edge: [f32; 3] = std::array::from_fn(|i| b.pos[i] - a.pos[i]);
    let dot = |x: [f32; 3], y: [f32; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let bend = round && dot(a.normal, b.normal) > 0.25 && dot(edge, edge) < 6.25;
    let da = dot(edge, a.normal);
    let db = dot(edge, b.normal);
    for i in 0..3 {
        m.pos[i] = (a.pos[i] + b.pos[i]) * 0.5;
        if bend {
            m.pos[i] += (db * b.normal[i] - da * a.normal[i]) * 0.125;
        }
        m.normal[i] = (a.normal[i] + b.normal[i]) * 0.5;
        m.local[i] = (a.local[i] + b.local[i]) * 0.5;
    }
    m
}

/// What the GPU needs to know about an aircraft model beyond its polygons
/// (worked out once per model):
/// - `lift`: how far each polygon sits out along its normal.  The original
///   paints markings as polygons lying on top of others and relies on draw
///   order; with a depth buffer they fight, so each one that overlaps an
///   earlier coplanar polygon is raised a hair above it.
/// - `paint`: polygons in the canopy blue that are livery rather than
///   glazing (long stripes, the Blue Angels' whole airframe, marks on the
///   fin), so the shader does not turn them into dark glass.
struct Fixups {
    lift: Vec<f64>,
    paint: Vec<bool>,
}

thread_local! {
    static FIXUPS: std::cell::RefCell<std::collections::HashMap<(usize, usize, usize), Rc<Fixups>>> =
        Default::default();
}

fn fixups(srf: &Srf) -> Rc<Fixups> {
    let key = (srf as *const Srf as usize, srf.v.len(), srf.p.len());
    if let Some(f) = FIXUPS.with(|m| m.borrow().get(&key).cloned()) {
        return f;
    }
    let f = Rc::new(work_out_fixups(srf));
    FIXUPS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 256 {
            m.clear();
        }
        m.insert(key, f.clone());
    });
    f
}

/// The colour test the shader uses for canopy glazing.
pub fn glass_colour(c: &Color) -> bool {
    let [r, g, b] = col(c);
    b > 0.7 && r.max(g) < 0.12
}

fn work_out_fixups(srf: &Srf) -> Fixups {
    let n = srf.p.len();
    let pts = |i: usize| srf.p[i].vt.iter().map(|&k| srf.v[k].p).collect::<Vec<Point>>();
    let polys: Vec<Vec<Point>> = (0..n).map(pts).collect();
    let (lo, hi) = srf.v.iter().fold(
        (
            Point::new(f64::MAX, f64::MAX, f64::MAX),
            Point::new(f64::MIN, f64::MIN, f64::MIN),
        ),
        |(lo, hi), v| {
            (
                Point::new(lo.x.min(v.p.x), lo.y.min(v.p.y), lo.z.min(v.p.z)),
                Point::new(hi.x.max(v.p.x), hi.y.max(v.p.y), hi.z.max(v.p.z)),
            )
        },
    );
    let len = (hi.z - lo.z).max(hi.x - lo.x).max(1e-3);
    let centre = |p: &[Point]| {
        let k = 1.0 / p.len().max(1) as f64;
        p.iter().fold(Point::new(0.0, 0.0, 0.0), |a, q| {
            Point::new(a.x + q.x * k, a.y + q.y * k, a.z + q.z * k)
        })
    };
    let newell = |p: &[Point]| {
        let mut m = Point::new(0.0, 0.0, 0.0);
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            m.x += (a.y - b.y) * (a.z + b.z);
            m.y += (a.z - b.z) * (a.x + b.x);
            m.z += (a.x - b.x) * (a.y + b.y);
        }
        normalize(&m)
    };
    let dot = |a: &Point, b: &Point| a.x * b.x + a.y * b.y + a.z * b.z;
    let normals: Vec<Point> = (0..n)
        .map(|i| {
            let d = &srf.p[i].normal;
            if dot(d, d) > 1e-12 {
                normalize(d)
            } else {
                newell(&polys[i])
            }
        })
        .collect();
    let centres: Vec<Point> = polys.iter().map(|p| centre(p)).collect();

    // coplanar overlaps: is point q strictly inside polygon p (both in the
    // plane with normal nm)?
    let inside = |q: &Point, p: &[Point], nm: &Point| {
        let ax = if nm.x.abs() >= nm.y.abs() && nm.x.abs() >= nm.z.abs() {
            0
        } else if nm.y.abs() >= nm.z.abs() {
            1
        } else {
            2
        };
        let uv = |a: &Point| match ax {
            0 => (a.y, a.z),
            1 => (a.z, a.x),
            _ => (a.x, a.y),
        };
        let (qx, qy) = uv(q);
        let eps = 2e-3 * len;
        let mut sign = 0.0;
        for i in 0..p.len() {
            let (a, b) = (uv(&p[i]), uv(&p[(i + 1) % p.len()]));
            let (ex, ey) = (b.0 - a.0, b.1 - a.1);
            let el = libm::sqrt(ex * ex + ey * ey);
            if el < 1e-12 {
                continue;
            }
            let c = (ex * (qy - a.1) - ey * (qx - a.0)) / el;
            if c.abs() < eps {
                return false;
            }
            if sign == 0.0 {
                sign = c.signum();
            } else if c.signum() != sign {
                return false;
            }
        }
        sign != 0.0
    };
    let mut layer = vec![0u32; n];
    // (only the hand-made originals paint markings this way; a detailed
    // import has thousands of faces and none)
    for i in (0..n).filter(|_| n <= 1500) {
        if polys[i].len() < 3 {
            continue;
        }
        for j in 0..i {
            if polys[j].len() < 3 || dot(&normals[i], &normals[j]).abs() < 0.999 {
                continue;
            }
            if dot(&normals[j], &sub(&centres[i], &centres[j])).abs() > 1e-3 * len {
                continue;
            }
            let nm = &normals[j];
            let overlaps = inside(&centres[i], &polys[j], nm)
                || inside(&centres[j], &polys[i], nm)
                || polys[i].iter().any(|q| inside(q, &polys[j], nm));
            if overlaps {
                layer[i] = layer[i].max(layer[j] + 1);
            }
        }
    }
    let lift = layer.iter().map(|&l| l as f64 * 1.5e-3 * len).collect();

    // canopy-blue polygons: glazing is a compact group on the forward body
    let blue: Vec<usize> = (0..n)
        .filter(|&i| glass_colour(&srf.p[i].col) && polys[i].len() >= 3)
        .collect();
    let mut group: Vec<usize> = (0..blue.len()).collect();
    let near = |a: &Point, b: &Point| (a.x - b.x).abs() + (a.y - b.y).abs() + (a.z - b.z).abs() < 1e-3 * len;
    for a in 0..blue.len() {
        for b in 0..a {
            if polys[blue[a]].iter().any(|p| polys[blue[b]].iter().any(|q| near(p, q))) {
                let (ga, gb) = (group[a], group[b]);
                for g in group.iter_mut() {
                    if *g == ga {
                        *g = gb;
                    }
                }
            }
        }
    }
    let mut paint = vec![false; n];
    let mut ids = group.clone();
    ids.sort_unstable();
    ids.dedup();
    let span = (hi.x - lo.x).max(1e-3);
    for id in ids {
        let members: Vec<usize> = (0..blue.len()).filter(|&k| group[k] == id).map(|k| blue[k]).collect();
        let all: Vec<Point> = members.iter().flat_map(|&i| polys[i].iter().copied()).collect();
        let (z0, z1) = all
            .iter()
            .fold((f64::MAX, f64::MIN), |b, p| (b.0.min(p.z), b.1.max(p.z)));
        let c = centre(&all);
        let glazing = z1 - z0 < 0.4 * (hi.z - lo.z) && c.z > lo.z + 0.35 * (hi.z - lo.z) && c.x.abs() < 0.1 * span;
        if !glazing {
            for i in members {
                paint[i] = true;
            }
        }
    }
    Fixups { lift, paint }
}

fn mesh_srf(out: &mut Vec<Vertex>, srf: &Srf, pos: &PosAtt, material: f32, refine: bool) {
    let axs = make_axis(pos);
    let wp: Vec<Point> = srf.v.iter().map(|v| conv_l2g(&v.p, &axs)).collect();
    let fix = (material == MAT_METAL).then(|| fixups(srf));
    // (the axis's trigonometry once, not per vertex: same result)
    let wn: Vec<Point> = srf.v.iter().map(|v| rot_fast_l2g(&v.n, &axs.t)).collect();
    // skin detail (panel lines, grime) only on aircraft
    let length = if material == MAT_METAL {
        let (lo, hi) = srf
            .v
            .iter()
            .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v.p.z), hi.max(v.p.z)));
        (hi - lo).max(0.0) as f32
    } else {
        0.0
    };
    for (pi, plg) in srf.p.iter().enumerate() {
        if plg.vt.len() < 3 {
            continue;
        }
        let face_n = rot_fast_l2g(&plg.normal, &axs.t);
        let mut c = col(&plg.col);
        let (lift, paint) = fix.as_ref().map_or((0.0, false), |f| (f.lift[pi], f.paint[pi]));
        if paint {
            // (just out of the glazing test, the hue kept)
            c[0] = c[0].max(0.13);
            c[1] = c[1].max(0.13);
        }
        let up = if lift > 0.0 {
            let d = &plg.normal;
            let l = libm::sqrt(d.x * d.x + d.y * d.y + d.z * d.z);
            let wn = rot_fast_l2g(&normalize(d), &axs.t);
            if l > 1e-12 {
                Point::new(wn.x * lift, wn.y * lift, wn.z * lift)
            } else {
                Point::new(0.0, 0.0, 0.0)
            }
        } else {
            Point::new(0.0, 0.0, 0.0)
        };
        let mat = if plg.bright { MAT_UNLIT } else { material };
        let vert = |k: usize| {
            let i = plg.vt[k];
            // Vertices flagged round (`R`) are smooth-shaded with the
            // vertex normal; the rest keep the flat face normal.
            let n = if srf.v[i].r { wn[i] } else { face_n };
            let l = &srf.v[i].p;
            Vertex {
                pos: p3(&Point::new(wp[i].x + up.x, wp[i].y + up.y, wp[i].z + up.z)),
                normal: p3(&n),
                color: [c[0], c[1], c[2], mat],
                local: if length > 0.0 {
                    [l.x as f32, l.y as f32, l.z as f32, length]
                } else {
                    [0.0; 4]
                },
            }
        };
        for k in 1..plg.vt.len() - 1 {
            let [a, b, c] = [vert(0), vert(k), vert(k + 1)];
            let [ra, rb, rc] = [0, k, k + 1].map(|j| srf.v[plg.vt[j]].r);
            if refine && (ra as u8 + rb as u8 + rc as u8 >= 2) {
                let ab = rounded_midpoint(a, b, ra && rb);
                let bc = rounded_midpoint(b, c, rb && rc);
                let ca = rounded_midpoint(c, a, rc && ra);
                out.extend([a, ab, ca, ab, b, bc, ca, bc, c, ab, bc, ca]);
            } else {
                out.extend([a, b, c]);
            }
        }
    }
}

/// Ear-clipping triangulation of a simple polygon (returns index triples).
fn triangulate(pts: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    let area: f64 = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    let ccw = area > 0.0;
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::new();
    let cross2 = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            let cr = cross2(a, b, c);
            if (cr > 0.0) != ccw || cr.abs() < 1e-12 {
                continue;
            }
            let inside = idx.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let p = pts[j];
                let (d1, d2, d3) = (cross2(a, b, p), cross2(b, c, p), cross2(c, a, p));
                if ccw {
                    d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0
                } else {
                    d1 <= 0.0 && d2 <= 0.0 && d3 <= 0.0
                }
            });
            if !inside {
                out.push([ia, ib, ic]);
                idx.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            break;
        }
    }
    if idx.len() >= 3 {
        // what is left (degenerate or convex remainder): fan
        for k in 1..idx.len() - 1 {
            out.push([idx[0], idx[k], idx[k + 1]]);
        }
    }
    out
}

/// Append a PC2 picture placed by `pos` (picture x/y in the local x/y plane).
fn push_pc2(tris: &mut Vec<Vertex>, lines: &mut Vec<Vertex>, pic: &Pc2, pos: &PosAtt, lit: bool) {
    let axs = make_axis(pos);
    let normal = p3(&rot_l2g(&Point::new(0.0, 0.0, 1.0), &pos.a));
    let mat = if lit { MAT_MATTE } else { MAT_UNLIT };
    for ob in &pic.obj {
        let c = col(&ob.col);
        let v = |q: &Point2| Vertex {
            local: [0.0; 4],
            pos: p3(&conv_l2g(&Point::new(q.x, q.y, 0.0), &axs)),
            normal,
            color: [c[0], c[1], c[2], mat],
        };
        match ob.obj_type {
            BIP2_POLYG => {
                let pts: Vec<(f64, f64)> = ob.p.iter().map(|q| (q.x, q.y)).collect();
                for t in triangulate(&pts) {
                    for k in t {
                        tris.push(v(&ob.p[k]));
                    }
                }
            }
            BIP2_POLYLINE | BIP2_LINESEQ => {
                let step = if ob.obj_type == BIP2_POLYLINE { 1 } else { 2 };
                let mut i = 0;
                while i + 1 < ob.p.len() {
                    lines.push(v(&ob.p[i]));
                    lines.push(v(&ob.p[i + 1]));
                    i += step;
                }
            }
            BIP2_PSET => {
                for q in &ob.p {
                    // a short line stands in for a point
                    let a = v(q);
                    let mut b = a;
                    b.pos[0] += 0.5;
                    lines.push(a);
                    lines.push(b);
                }
            }
            _ => {}
        }
    }
}

fn push_field(m: &mut FieldMesh, fld: &Field, pos: &PosAtt) {
    let axs = make_axis(pos);
    // BiOvwFld: pictures laid flat
    for e in &fld.pc2 {
        let mut obj = e.pos;
        obj.a = pitch_up(&obj.a, -16384, 0);
        let obj = conv_pos_l2g(&obj, &axs);
        push_pc2(&mut m.decals, &mut m.decal_lines, &e.pc2, &obj, false);
        for v in &mut m.decals {
            if v.color[3] == MAT_UNLIT {
                v.color[3] = MAT_MARKING;
            }
        }
    }
    if m.simulator {
        return;
    }
    // BiInsFld: models, terrain, upright pictures
    for e in &fld.srf {
        let obj = conv_pos_l2g(&e.pos, &axs);
        push_srf(&mut m.opaque, &e.srf, &obj, MAT_BUILDING);
    }
    for e in &fld.ter {
        let obj = conv_pos_l2g(&e.pos, &axs);
        let tax = make_axis(&obj);
        for b in &e.ter.blk {
            for (k, tr) in [&b.tr0, &b.tr1].into_iter().enumerate() {
                if !b.vis[k] {
                    continue;
                }
                let c = col(&b.col[k]);
                let n = p3(&rot_l2g(&b.n[k], &obj.a));
                for p in tr {
                    m.opaque.push(Vertex {
                        local: [0.0; 4],
                        pos: p3(&conv_l2g(p, &tax)),
                        normal: n,
                        color: [c[0], c[1], c[2], MAT_TERRAIN],
                    });
                }
            }
        }
        for s in 0..4 {
            if !e.ter.side[s] || e.ter.sd_plg[s].len() < 3 {
                continue;
            }
            let c = col(&e.ter.sd_col[s]);
            let w: Vec<Point> = e.ter.sd_plg[s].iter().map(|p| conv_l2g(p, &tax)).collect();
            let n = normalize(&cross(&sub(&w[1], &w[0]), &sub(&w[2], &w[0])));
            for k in 1..w.len() - 1 {
                for p in [&w[0], &w[k], &w[k + 1]] {
                    m.opaque.push(Vertex {
                        local: [0.0; 4],
                        pos: p3(p),
                        normal: p3(&n),
                        color: [c[0], c[1], c[2], MAT_TERRAIN],
                    });
                }
            }
        }
    }
    for e in &fld.plt {
        let obj = conv_pos_l2g(&e.pos, &axs);
        let mut lines = Vec::new();
        push_pc2(&mut m.opaque, &mut lines, &e.pc2, &obj, true);
        m.decal_lines.extend(lines);
    }
    for e in &fld.fld {
        let obj = conv_pos_l2g(&e.pos, &axs);
        push_field(m, &e.fld, &obj);
    }
}

/// Build the field mesh (once per field).
pub fn build_field(fld: &Field, id: u64, simulator: bool) -> FieldMesh {
    let mut m = FieldMesh {
        id,
        simulator,
        ..Default::default()
    };
    if simulator {
        airport::build(&mut m, fld);
    }
    push_field(&mut m, fld, &BI_ORG_PA);
    m
}

/// `current_smoke_color` without the original's wrap-around quirks.
fn smoke_color(att: &SmokeAttr, rt: f64) -> [f32; 3] {
    let (a, b) = (col(&att.inic), col(&att.endc));
    let t = if att.tc > 0.0 {
        (rt / att.tc).clamp(0.0, 1.0) as f32
    } else {
        1.0
    };
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// The smoke style's attributes (`ArInsSmoke` picks the same ones).
fn style_attr(cla: &SmokeClass) -> Option<(i32, &SmokeAttr)> {
    let sw = cla.sw;
    if sw & ARS_SOLIDSMOKE != 0 {
        Some((ARS_SOLIDSMOKE, &cla.sld))
    } else if sw & ARS_RIBBONSMOKE != 0 {
        Some((ARS_RIBBONSMOKE, &cla.rbn))
    } else if sw & ARS_TRAILSMOKE != 0 {
        Some((ARS_TRAILSMOKE, &cla.trl))
    } else if sw & ARS_WIRESMOKE != 0 {
        Some((ARS_WIRESMOKE, &cla.wir))
    } else {
        None
    }
}

/// Soft translucent smoke: ribbons follow the wing (`left`), solid smoke is
/// a camera-facing puff band, wire and trail smoke are thin streaks.
fn push_smoke(out: &mut Vec<SmokeVertex>, cla: &SmokeClass, inst: &SmokeInst, time: f64, eye: &Point, opacity: f32) {
    let Some((kind, att)) = style_attr(cla) else { return };
    let life = (att.t1 - att.t0).max(1e-6);
    let node = &inst.pth;
    for tip in 0..inst.n_tip.max(0) as usize {
        let (a, b) = (inst.tip[tip * 2], inst.tip[tip * 2 + 1]);
        if a < 0 || b <= a || b as usize >= node.len() || b >= inst.n_pth {
            continue;
        }
        for n in a as usize..b as usize {
            let (n0, n1) = (&node[n], &node[n + 1]);
            let (rt0, rt1) = (time - n0.t, time - n1.t);
            if !(att.t0 <= rt0 && rt1 <= att.t1 || att.t0 <= rt1 && rt0 <= att.t1) {
                continue;
            }
            let width = |rt: f64| (att.iniw + att.dw * rt).min(att.maxw).max(0.0);
            let fade = |rt: f64| {
                let x = ((rt - att.t0) / life).clamp(0.0, 1.0) as f32;
                let birth = ((rt - att.t0) / 0.15).clamp(0.0, 1.0) as f32;
                (1.0 - x).powf(1.4) * birth * opacity
            };
            let c0 = smoke_color(att, rt0);
            let c1 = smoke_color(att, rt1);
            let dir = normalize(&sub(&n1.axs.p, &n0.axs.p));
            let facing = |p: &Point| normalize(&cross(&dir, &sub(eye, p)));
            let bands: Vec<(Point, Point, f64, f64, f32)> = match kind {
                ARS_RIBBONSMOKE => vec![(n0.left, n1.left, width(rt0), width(rt1), 0.85)],
                ARS_SOLIDSMOKE => {
                    let s0 = facing(&n0.axs.p);
                    let s1 = facing(&n1.axs.p);
                    vec![(s0, s1, width(rt0) * 1.3, width(rt1) * 1.3, 0.75)]
                }
                ARS_TRAILSMOKE => {
                    // two thin streaks at the band edges
                    let s0 = facing(&n0.axs.p);
                    let s1 = facing(&n1.axs.p);
                    let (w0, w1) = (width(rt0) / 2.0, width(rt1) / 2.0);
                    let mut v = Vec::new();
                    for sgn in [1.0, -1.0] {
                        let o0 = mul(&n0.left, sgn * w0);
                        let o1 = mul(&n1.left, sgn * w1);
                        let q0 = add(&n0.axs.p, &o0);
                        let q1 = add(&n1.axs.p, &o1);
                        push_band(
                            out,
                            &q0,
                            &q1,
                            &s0,
                            &s1,
                            0.35,
                            0.35,
                            c0,
                            c1,
                            fade(rt0) * 0.8,
                            fade(rt1) * 0.8,
                        );
                    }
                    let _ = &mut v;
                    v
                }
                _ => {
                    let s0 = facing(&n0.axs.p);
                    let s1 = facing(&n1.axs.p);
                    vec![(s0, s1, 0.5, 0.5, 0.9)]
                }
            };
            for (s0, s1, w0, w1, alpha) in bands {
                push_band(
                    out,
                    &n0.axs.p,
                    &n1.axs.p,
                    &s0,
                    &s1,
                    w0 / 2.0,
                    w1 / 2.0,
                    c0,
                    c1,
                    fade(rt0) * alpha,
                    fade(rt1) * alpha,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_band(
    out: &mut Vec<SmokeVertex>,
    p0: &Point,
    p1: &Point,
    s0: &Point,
    s1: &Point,
    h0: f64,
    h1: f64,
    c0: [f32; 3],
    c1: [f32; 3],
    a0: f32,
    a1: f32,
) {
    if a0 <= 0.0 && a1 <= 0.0 {
        return;
    }
    let v = |p: &Point, s: &Point, h: f64, sgn: f64, c: [f32; 3], a: f32| SmokeVertex {
        pos: p3(&add(p, &mul(s, sgn * h))),
        color: [c[0], c[1], c[2], a],
        uv: [sgn as f32, 0.0],
    };
    let q = [
        v(p0, s0, h0, 1.0, c0, a0),
        v(p0, s0, h0, -1.0, c0, a0),
        v(p1, s1, h1, 1.0, c1, a1),
        v(p1, s1, h1, -1.0, c1, a1),
    ];
    out.extend_from_slice(&[q[0], q[1], q[2], q[2], q[1], q[3]]);
}

/// Clip-from-world for the screensaver's camera (`DrawScreen`'s projection:
/// `magx = 2 * wid / sqrt 2`, `magy = magx`) on a `w`x`h` view.
pub fn camera(eye: &PosAtt, w: f64, h: f64, fov_tan: Option<f64>) -> ([[f64; 4]; 4], [f64; 3]) {
    // the original's projection unless the engine camera sets a field of
    // view (`tan(horizontal fov / 2)`)
    let magx = match fov_tan {
        Some(t) => (w / 2.0) / t,
        None => 2.0 * w / 1.41421356,
    };
    let (sx, sy) = (2.0 * magx / w, 2.0 * magx / h);
    // rows of the world->eye rotation: eye coordinates of the world axes
    let ex = rot_g2l(&Point::new(1.0, 0.0, 0.0), &eye.a);
    let ey = rot_g2l(&Point::new(0.0, 1.0, 0.0), &eye.a);
    let ez = rot_g2l(&Point::new(0.0, 0.0, 1.0), &eye.a);
    // R[row][col]: eye.row = sum_col R[row][col] * world.col
    let r = [[ex.x, ey.x, ez.x], [ex.y, ey.y, ez.y], [ex.z, ey.z, ez.z]];
    let e = [eye.p.x, eye.p.y, eye.p.z];
    let t: Vec<f64> = (0..3)
        .map(|i| -(r[i][0] * e[0] + r[i][1] * e[1] + r[i][2] * e[2]))
        .collect();
    let a = FAR / (FAR - NEAR);
    let b = -FAR * NEAR / (FAR - NEAR);
    // clip rows: x = sx*ex, y = sy*ey, z = a*ez + b, w = ez
    let rows = [
        [sx * r[0][0], sx * r[0][1], sx * r[0][2], sx * t[0]],
        [sy * r[1][0], sy * r[1][1], sy * r[1][2], sy * t[1]],
        [a * r[2][0], a * r[2][1], a * r[2][2], a * t[2] + b],
        [r[2][0], r[2][1], r[2][2], t[2]],
    ];
    // column-major
    let mut m = [[0.0; 4]; 4];
    for c in 0..4 {
        for rr in 0..4 {
            m[c][rr] = rows[rr][c];
        }
    }
    (m, e)
}

pub(crate) fn invert(m: &[[f64; 4]; 4]) -> [[f64; 4]; 4] {
    // Gauss-Jordan on the row-major transpose
    let mut a = [[0.0; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            a[r][c] = m[c][r];
        }
        a[r][4 + r] = 1.0;
    }
    for i in 0..4 {
        let mut p = i;
        for r in i + 1..4 {
            if a[r][i].abs() > a[p][i].abs() {
                p = r;
            }
        }
        a.swap(i, p);
        let d = a[i][i];
        if d.abs() < 1e-30 {
            return [[0.0; 4]; 4];
        }
        for c in 0..8 {
            a[i][c] /= d;
        }
        for r in 0..4 {
            if r != i {
                let f = a[r][i];
                for c in 0..8 {
                    a[r][c] -= f * a[i][c];
                }
            }
        }
    }
    let mut out = [[0.0; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[c][r] = a[r][4 + c];
        }
    }
    out
}

pub(crate) fn f32m(m: &[[f64; 4]; 4]) -> [[f32; 4]; 4] {
    m.map(|c| c.map(|v| v as f32))
}

/// Build this frame's scene for a `w`x`h` view.
pub fn build(
    parts: &SceneParts,
    field: Option<Rc<FieldMesh>>,
    w: f64,
    h: f64,
    smoke_opacity: f32,
    simulator: bool,
) -> Scene {
    let draw = parts.draw;
    let mut aircraft = Vec::new();
    // shadow: each aircraft flattened onto the ground, fading with height
    let mut shadow = Vec::new();
    if draw.aircraft {
        for (srf, pa) in &parts.aircraft {
            let start = aircraft.len();
            let close = crate::impulse::types::sub(&pa.p, &parts.eye.p);
            let refine = simulator
                && srf.p.len() < 1000
                && close.x * close.x + close.y * close.y + close.z * close.z < 150.0 * 150.0;
            mesh_srf(&mut aircraft, srf, pa, MAT_METAL, refine);
            if draw.sky {
                let alt = pa.p.y.max(0.0);
                let a = (0.5 * (1.0 - alt / 600.0)).clamp(0.0, 0.5) as f32;
                if alt < 900.0 {
                    for v in &aircraft[start..] {
                        shadow.push(Vertex {
                            local: [0.0; 4],
                            pos: [v.pos[0], 0.05, v.pos[2]],
                            normal: [0.0, 1.0, 0.0],
                            color: [0.0, 0.0, 0.0, a.max(0.04)],
                        });
                    }
                }
            }
        }
    }
    let mut grid = Vec::new();
    if draw.grid {
        let c = [0.0, 0.0, 1.0, MAT_UNLIT];
        let mut x = -20000.0f32;
        while x <= 20000.0 {
            for (a, b) in [
                ([x, 0.0, -20000.0], [x, 0.0, 20000.0]),
                ([-20000.0, 0.0, x], [20000.0, 0.0, x]),
            ] {
                grid.push(Vertex {
                    local: [0.0; 4],
                    pos: a,
                    normal: [0.0, 1.0, 0.0],
                    color: c,
                });
                grid.push(Vertex {
                    local: [0.0; 4],
                    pos: b,
                    normal: [0.0, 1.0, 0.0],
                    color: c,
                });
            }
            x += 1000.0;
        }
    }
    let mut smoke = Vec::new();
    for (cla, inst, vapor) in &parts.smokes {
        if *vapor && draw.vapor {
            push_smoke(&mut smoke, cla, inst, parts.time, &parts.eye.p, 0.6);
        } else if !*vapor && draw.smoke {
            push_smoke(&mut smoke, cla, inst, parts.time, &parts.eye.p, smoke_opacity);
        }
    }
    let (vp, e) = camera(&parts.eye, w, h, parts.fov_tan);
    let (gnd, sky) = parts.field.map(|f| f.ground_sky()).unwrap_or((BI_BLACK, BI_BLACK));
    Scene {
        frozen: None,
        weather: Weather {
            seconds: parts.time as f32,
            day: 1.0,
            light: [0.74, 0.51, 0.44],
            cover: 1.0,
            ..Default::default()
        },
        field: if draw.field { field } else { None },
        aircraft,
        shadow,
        grid,
        smoke,
        glow: Vec::new(),
        view_proj: f32m(&vp),
        inv_view_proj: f32m(&invert(&vp)),
        eye: [e[0] as f32, e[1] as f32, e[2] as f32],
        simulator,
        sky: if simulator { [0.18, 0.42, 0.69] } else { col(&sky) },
        ground: if simulator { [0.34, 0.39, 0.22] } else { col(&gnd) },
        draw_sky: draw.sky && parts.field.is_some(),
        terrain: false,
        trees: false,
        fog_dist: 12000.0,
        time: parts.time as f32,
    }
}

/// Project a world point with a clip-from-world matrix to NDC.
pub fn project(m: &[[f32; 4]; 4], p: [f32; 3]) -> Option<[f32; 3]> {
    let c: Vec<f32> = (0..4)
        .map(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
        .collect();
    if c[3] <= 0.0 {
        return None;
    }
    Some([c[0] / c[3], c[1] / c[3], c[2] / c[3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curved_edges_match_across_faces() {
        let a = Vertex {
            pos: [1.0, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
            ..Default::default()
        };
        let b = Vertex {
            pos: [0.6, 0.8, 0.0],
            normal: [0.6, 0.8, 0.0],
            ..Default::default()
        };
        let mid = rounded_midpoint(a, b, true);
        assert_eq!(mid.pos, rounded_midpoint(b, a, true).pos);
        assert!(mid.pos[0] > 0.8);
        assert_eq!(rounded_midpoint(a, b, false).pos, [0.8, 0.4, 0.0]);
    }

    #[test]
    fn field_materials() {
        let fld = Field::load_from_lines(&crate::assets::lines(crate::assets::AIRPORT)).unwrap();
        let m = build_field(&fld, 1, false);
        let has = |v: &[Vertex], mat: f32| v.iter().any(|x| x.color[3] == mat);
        assert!(has(&m.opaque, MAT_BUILDING), "hangars and tower are buildings");
        assert!(has(&m.opaque, MAT_TERRAIN), "the terrain mesh is terrain");
        assert!(!m.decals.is_empty() && m.decals.iter().all(|x| x.color[3] == MAT_MARKING));
    }

    #[test]
    fn ear_clipping_handles_concave() {
        // an L shape
        let pts = [(0.0, 0.0), (2.0, 0.0), (2.0, 1.0), (1.0, 1.0), (1.0, 2.0), (0.0, 2.0)];
        let t = triangulate(&pts);
        assert_eq!(t.len(), 4);
        let area: f64 = t
            .iter()
            .map(|[a, b, c]| {
                let (a, b, c) = (pts[*a], pts[*b], pts[*c]);
                ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs() / 2.0
            })
            .sum();
        assert!((area - 3.0).abs() < 1e-9);
    }

    #[test]
    fn camera_matches_software_projection() {
        // The GPU camera must put a point where DrawScreen's projection does.
        let eye = PosAtt {
            p: Point::new(10.0, 130.0, -200.0),
            a: Angle { h: 1234, p: -567, b: 0 },
        };
        let (m, _) = camera(&eye, 640.0, 480.0, None);
        let m = f32m(&m);
        let world = Point::new(40.0, 120.0, 150.0);
        let local = conv_g2l(&world, &make_axis(&eye));
        let magx = 2.0 * 640.0 / 1.41421356;
        let sx = 320.0 + magx * local.x / local.z;
        let sy = 240.0 - magx * local.y / local.z;
        let ndc = project(&m, p3(&world)).unwrap();
        let gx = (ndc[0] as f64 + 1.0) * 320.0;
        let gy = (1.0 - ndc[1] as f64) * 240.0;
        assert!(
            (gx - sx).abs() < 0.01 && (gy - sy).abs() < 0.01,
            "{gx},{gy} vs {sx},{sy}"
        );
        assert!(ndc[2] > 0.0 && ndc[2] < 1.0);
    }

    #[test]
    fn blue_livery_is_paint_and_markings_sit_on_top() {
        let fix = |name: &str| {
            let text = crate::assets::AIRCRAFT.iter().find(|(n, _)| *n == name).unwrap().1;
            let s = Srf::load_from_lines(&crate::assets::lines(text)).unwrap();
            let f = work_out_fixups(&s);
            let glass = (0..s.p.len())
                .filter(|&i| glass_colour(&s.p[i].col) && !f.paint[i])
                .count();
            (
                glass,
                f.paint.iter().filter(|x| **x).count(),
                f.lift.iter().filter(|x| **x > 0.0).count(),
            )
        };
        // the F-86's blue stripes and the Blue Angels' airframe are paint
        assert_eq!(fix("F86BLUE").0, 0);
        assert!(fix("F86BLUE").1 > 40);
        assert!(fix("ANGELS").0 == 0 && fix("ANGELS").1 > 150);
        // canopies stay glass
        for name in ["F16", "F15", "A6", "MRG2000", "T4BLUE", "THUNDER"] {
            assert!(fix(name).0 >= 6, "{name}");
        }
        // the F-86's fin flash and wing bands lie on other polygons
        assert!(fix("F86BLUE").2 >= 8);
        assert_eq!(fix("SU27").2, 0);
    }
}
