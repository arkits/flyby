//! The showroom behind the free-flight briefing: a hangar built here from
//! boxes and arches (an engine addition, nothing from the original), the
//! chosen aircraft parked in it, and a camera slowly circling the jet.
//!
//! The hangar is a `FieldMesh` for the GPU renderer, so it is shaded,
//! casts shadows and has emissive lamps like the airfield's buildings.  The
//! sun comes in low through the open door and the window bands, laying
//! bright window shapes across the floor.

use crate::gpu::scene::{FieldMesh, Vertex, MAT_BUILDING, MAT_LAMP, MAT_MATTE};
use crate::sim::math::{v3, Frame, V3};

/// Half the hangar's width (x) and its back and front walls (z).
const HALF_W: f64 = 36.0;
const BACK: f64 = -42.0;
const FRONT: f64 = 30.0;
/// Wall height, and the arched roof's rise above it.
const WALL_H: f64 = 16.0;
const RISE: f64 = 8.0;
/// The door opening in the front wall.
const DOOR_HALF: f64 = 29.0;
const DOOR_H: f64 = 14.0;
/// The window band in the side walls.
const WIN_LO: f64 = 7.5;
const WIN_HI: f64 = 13.0;
/// Floor height (above the world's ground plane, which it hides).
pub const FLOOR: f64 = 0.04;
/// Lamp height.
const LAMP_Y: f64 = 12.6;

/// The FieldMesh id the renderer caches the hangar under.
pub const MESH_ID: u64 = u64::MAX - 7;

/// The sun for the hangar: low through the door (under its lintel, onto
/// the jet) and from the right, through the window band.
pub const SUN: [f32; 3] = [0.34, 0.36, 0.87];

fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

struct Mesh {
    v: Vec<Vertex>,
}

impl Mesh {
    fn tri(&mut self, a: V3, b: V3, c: V3, col: [f32; 3], mat: f32) {
        let n = (b - a).cross(c - a).norm();
        for p in [a, b, c] {
            self.v.push(Vertex {
                pos: [p.x as f32, p.y as f32, p.z as f32],
                normal: [n.x as f32, n.y as f32, n.z as f32],
                color: [col[0], col[1], col[2], mat],
                local: [0.0; 4],
            });
        }
    }

    fn quad(&mut self, a: V3, b: V3, c: V3, d: V3, col: [f32; 3], mat: f32) {
        self.tri(a, b, c, col, mat);
        self.tri(a, c, d, col, mat);
    }

    /// An axis-aligned box.
    fn cuboid(&mut self, lo: V3, hi: V3, col: [f32; 3], mat: f32) {
        let p = |x: bool, y: bool, z: bool| {
            v3(
                if x { hi.x } else { lo.x },
                if y { hi.y } else { lo.y },
                if z { hi.z } else { lo.z },
            )
        };
        let (f, t) = (false, true);
        self.quad(p(f, t, f), p(t, t, f), p(t, t, t), p(f, t, t), col, mat); // top
        self.quad(p(f, f, f), p(f, f, t), p(t, f, t), p(t, f, f), col, mat); // bottom
        self.quad(p(f, f, f), p(t, f, f), p(t, t, f), p(f, t, f), col, mat); // -z
        self.quad(p(f, f, t), p(f, t, t), p(t, t, t), p(t, f, t), col, mat); // +z
        self.quad(p(f, f, f), p(f, t, f), p(f, t, t), p(f, f, t), col, mat); // -x
        self.quad(p(t, f, f), p(t, f, t), p(t, t, t), p(t, t, f), col, mat); // +x
    }

    /// A beam of square section `w` from `a` to `b`.
    fn beam(&mut self, a: V3, b: V3, w: f64, col: [f32; 3], mat: f32) {
        let f = (b - a).norm();
        let side = if f.y.abs() > 0.9 {
            v3(1.0, 0.0, 0.0)
        } else {
            f.cross(v3(0.0, 1.0, 0.0)).norm()
        };
        let up = side.cross(f).norm();
        let (s, u) = (side * (w * 0.5), up * (w * 0.5));
        let ring = |c: V3| [c - s - u, c + s - u, c + s + u, c - s + u];
        let (ra, rb) = (ring(a), ring(b));
        for i in 0..4 {
            let j = (i + 1) % 4;
            self.quad(ra[i], ra[j], rb[j], rb[i], col, mat);
        }
    }

    /// An upright cylinder (drums), `n` sides, capped.
    fn drum(&mut self, c: V3, r: f64, h: f64, col: [f32; 3]) {
        let n = 12;
        let at = |i: usize, y: f64| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            c + v3(r * libm::cos(a), y, r * libm::sin(a))
        };
        for i in 0..n {
            let j = (i + 1) % n;
            self.quad(at(i, 0.0), at(j, 0.0), at(j, h), at(i, h), col, MAT_MATTE);
            self.tri(c + v3(0.0, h, 0.0), at(j, h), at(i, h), col, MAT_MATTE);
        }
    }
}

/// The roof's height at `x` across the hangar.
fn roof_y(x: f64) -> f64 {
    let u = x / HALF_W;
    WALL_H + RISE * (1.0 - u * u)
}

/// Where the hanging lamps are (for their glow).
pub fn lamps() -> Vec<V3> {
    let mut v = Vec::new();
    for x in [-18.0, 0.0, 18.0] {
        for z in [-30.0, -16.0, -2.0, 12.0] {
            v.push(v3(x, LAMP_Y - 0.55, z));
        }
    }
    v
}

/// The hangar's geometry.
pub fn build() -> FieldMesh {
    let mut m = Mesh { v: Vec::new() };
    let steel = rgb(96, 104, 112);
    let steel_dark = rgb(58, 63, 70);
    let beam = rgb(70, 74, 80);
    let concrete = rgb(150, 148, 142);
    let floor = rgb(122, 121, 117);
    let yellow = rgb(222, 170, 40);
    let orange = rgb(232, 118, 28);

    // the floor and the apron outside the door
    m.cuboid(v3(-HALF_W, -0.3, BACK), v3(HALF_W, FLOOR, FRONT), floor, MAT_BUILDING);
    m.cuboid(
        v3(-HALF_W - 8.0, -0.3, FRONT),
        v3(HALF_W + 8.0, FLOOR - 0.01, FRONT + 40.0),
        concrete,
        MAT_BUILDING,
    );

    // floor paint: a ring around the jet, a lead-in line to the door,
    // hazard edges along the walls
    let paint_y = FLOOR + 0.012;
    let ring = |m: &mut Mesh, r0: f64, r1: f64, col: [f32; 3]| {
        let n = 72;
        for i in 0..n {
            let a0 = i as f64 / n as f64 * std::f64::consts::TAU;
            let a1 = (i + 1) as f64 / n as f64 * std::f64::consts::TAU;
            let p = |r: f64, a: f64| v3(r * libm::cos(a), paint_y, r * libm::sin(a));
            m.quad(p(r0, a0), p(r1, a0), p(r1, a1), p(r0, a1), col, MAT_MATTE);
        }
    };
    ring(&mut m, 15.0, 15.35, yellow);
    ring(&mut m, 16.0, 16.12, yellow);
    m.cuboid(
        v3(-0.18, FLOOR, 16.0),
        v3(0.18, paint_y, FRONT + 30.0),
        yellow,
        MAT_MATTE,
    );
    let mut z = BACK + 1.0;
    let mut k = 0;
    while z < FRONT - 1.0 {
        let c = if k % 2 == 0 { yellow } else { rgb(30, 30, 30) };
        for x in [-HALF_W + 1.2, HALF_W - 2.2] {
            m.cuboid(v3(x, FLOOR, z), v3(x + 1.0, paint_y, z + 1.0), c, MAT_MATTE);
        }
        z += 1.0;
        k += 1;
    }

    // side walls: concrete base, corrugated steel, the window band
    for side in [-1.0, 1.0] {
        let x = side * HALF_W;
        let t = side * 0.4;
        let (x0, x1) = if side < 0.0 { (x - 0.4, x) } else { (x, x + 0.4) };
        m.cuboid(v3(x0, 0.0, BACK), v3(x1, 2.5, FRONT), concrete, MAT_BUILDING);
        // corrugation: narrow strips of two shades
        let mut z = BACK;
        let mut i = 0;
        while z < FRONT - 0.01 {
            let c = if i % 2 == 0 { steel } else { steel_dark };
            m.cuboid(
                v3(x0 + t * 0.2, 2.5, z),
                v3(x1 + t * 0.2, WIN_LO, z + 0.5),
                c,
                MAT_MATTE,
            );
            m.cuboid(
                v3(x0 + t * 0.2, WIN_HI, z),
                v3(x1 + t * 0.2, WALL_H, z + 0.5),
                c,
                MAT_MATTE,
            );
            z += 0.5;
            i += 1;
        }
        // window frames: mullions and a transom (open to the sky)
        let mut z = BACK;
        while z <= FRONT + 0.01 {
            m.cuboid(
                v3(x0, WIN_LO, z - 0.18),
                v3(x1, WIN_HI, z + 0.18),
                steel_dark,
                MAT_MATTE,
            );
            z += 3.0;
        }
        m.cuboid(
            v3(x0, (WIN_LO + WIN_HI) * 0.5 - 0.1, BACK),
            v3(x1, (WIN_LO + WIN_HI) * 0.5 + 0.1, FRONT),
            steel_dark,
            MAT_MATTE,
        );
        m.cuboid(
            v3(x0 - t, WIN_LO - 0.25, BACK),
            v3(x1 - t, WIN_LO, FRONT),
            steel_dark,
            MAT_MATTE,
        );
    }

    // the back wall: concrete base, an orange band, steel up to the arch
    let back_hi = |x: f64| roof_y(x);
    m.cuboid(
        v3(-HALF_W, 0.0, BACK - 0.4),
        v3(HALF_W, 3.0, BACK),
        concrete,
        MAT_BUILDING,
    );
    m.cuboid(v3(-HALF_W, 3.0, BACK - 0.35), v3(HALF_W, 3.6, BACK), orange, MAT_MATTE);
    let mut x = -HALF_W;
    let mut i = 0;
    while x < HALF_W - 0.01 {
        let c = if i % 2 == 0 { steel } else { steel_dark };
        let top = back_hi(x).min(back_hi(x + 0.75));
        m.cuboid(v3(x, 3.6, BACK - 0.3), v3(x + 0.75, top, BACK - 0.1), c, MAT_MATTE);
        x += 0.75;
        i += 1;
    }

    // the front wall around the door, and the parked door leaves
    let front_steel = |m: &mut Mesh, x0: f64, x1: f64, y0: f64| {
        let mut x = x0;
        let mut i = 0;
        while x < x1 - 0.01 {
            let c = if i % 2 == 0 { steel } else { steel_dark };
            let top = roof_y(x).min(roof_y(x + 0.75));
            m.cuboid(v3(x, y0, FRONT), v3(x + 0.75, top, FRONT + 0.3), c, MAT_MATTE);
            x += 0.75;
            i += 1;
        }
    };
    front_steel(&mut m, -HALF_W, -DOOR_HALF, 0.0);
    front_steel(&mut m, DOOR_HALF, HALF_W, 0.0);
    front_steel(&mut m, -DOOR_HALF, DOOR_HALF, DOOR_H);
    m.cuboid(
        v3(-DOOR_HALF, DOOR_H - 0.8, FRONT - 0.3),
        v3(DOOR_HALF, DOOR_H, FRONT + 0.4),
        orange,
        MAT_MATTE,
    );
    for side in [-1.0, 1.0] {
        let x = side * (HALF_W + 0.2);
        let (x0, x1) = if side < 0.0 { (x - 15.0, x) } else { (x, x + 15.0) };
        m.cuboid(v3(x0, 0.0, FRONT + 0.4), v3(x1, DOOR_H, FRONT + 1.0), steel, MAT_MATTE);
        m.cuboid(
            v3(x0, DOOR_H * 0.45, FRONT + 1.0),
            v3(x1, DOOR_H * 0.45 + 0.6, FRONT + 1.05),
            orange,
            MAT_MATTE,
        );
    }

    // the roof: an arch of steel panels, ribs under it and tie beams
    let n = 24;
    let mut z = BACK;
    while z < FRONT - 0.01 {
        let z1 = (z + 6.0).min(FRONT + 0.3);
        for i in 0..n {
            let xa = -HALF_W + 2.0 * HALF_W * i as f64 / n as f64;
            let xb = -HALF_W + 2.0 * HALF_W * (i + 1) as f64 / n as f64;
            let c = if i % 2 == 0 { steel_dark } else { rgb(66, 71, 78) };
            m.quad(
                v3(xa, roof_y(xa) + 0.3, z),
                v3(xb, roof_y(xb) + 0.3, z),
                v3(xb, roof_y(xb) + 0.3, z1),
                v3(xa, roof_y(xa) + 0.3, z1),
                c,
                MAT_MATTE,
            );
        }
        z = z1;
    }
    let mut z = BACK + 3.0;
    while z < FRONT {
        for i in 0..n {
            let xa = -HALF_W + 2.0 * HALF_W * i as f64 / n as f64;
            let xb = -HALF_W + 2.0 * HALF_W * (i + 1) as f64 / n as f64;
            m.beam(v3(xa, roof_y(xa), z), v3(xb, roof_y(xb), z), 0.45, beam, MAT_MATTE);
        }
        // a tie beam and struts up to the arch
        m.beam(
            v3(-HALF_W, WALL_H - 1.5, z),
            v3(HALF_W, WALL_H - 1.5, z),
            0.35,
            beam,
            MAT_MATTE,
        );
        for x in [-24.0, -12.0, 0.0, 12.0, 24.0] {
            m.beam(v3(x, WALL_H - 1.5, z), v3(x, roof_y(x), z), 0.22, beam, MAT_MATTE);
        }
        z += 6.0;
    }

    // hanging lamps: a shade and an emissive lens
    for p in lamps() {
        let top = WALL_H - 1.5;
        m.beam(v3(p.x, top, p.z), v3(p.x, LAMP_Y + 0.3, p.z), 0.06, beam, MAT_MATTE);
        m.cuboid(
            p + v3(-0.9, 0.3, -0.9),
            p + v3(0.9, 0.85, 0.9),
            rgb(40, 44, 48),
            MAT_MATTE,
        );
        m.quad(
            p + v3(-0.7, 0.29, -0.7),
            p + v3(0.7, 0.29, -0.7),
            p + v3(0.7, 0.29, 0.7),
            p + v3(-0.7, 0.29, 0.7),
            rgb(255, 236, 200),
            MAT_LAMP,
        );
    }

    // props along the walls: tool chests, drums, crates, a work stand
    for (z, c) in [
        (-34.0, rgb(170, 28, 24)),
        (-8.0, rgb(170, 28, 24)),
        (14.0, rgb(30, 60, 140)),
    ] {
        m.cuboid(v3(-HALF_W + 1.0, 0.0, z), v3(-HALF_W + 2.0, 1.2, z + 2.2), c, MAT_MATTE);
        m.cuboid(
            v3(-HALF_W + 0.95, 1.2, z - 0.05),
            v3(-HALF_W + 2.05, 1.3, z + 2.25),
            rgb(30, 30, 30),
            MAT_MATTE,
        );
    }
    for (i, (x, z)) in [
        (30.0, -36.0),
        (31.4, -36.2),
        (30.6, -34.7),
        (31.9, -34.9),
        (-31.0, 22.0),
        (-29.6, 22.4),
    ]
    .into_iter()
    .enumerate()
    {
        let c = if i % 3 == 0 {
            rgb(28, 70, 150)
        } else {
            rgb(214, 150, 30)
        };
        m.drum(v3(x, FLOOR, z), 0.6, 1.0, c);
    }
    for (x, z, h) in [
        (26.0, -38.0, 1.6),
        (27.8, -38.2, 1.2),
        (26.6, -36.2, 1.0),
        (-27.0, -38.5, 2.0),
    ] {
        m.cuboid(
            v3(x, FLOOR, z),
            v3(x + 1.6, FLOOR + h, z + 1.5),
            rgb(120, 96, 62),
            MAT_MATTE,
        );
    }
    // a maintenance stand: two posts, a deck, steps
    let (sx, sz) = (-22.0, -14.0);
    for dz in [0.0, 2.4] {
        m.cuboid(
            v3(sx, 0.0, sz + dz),
            v3(sx + 0.15, 2.6, sz + dz + 0.15),
            yellow,
            MAT_MATTE,
        );
        m.cuboid(
            v3(sx + 1.8, 0.0, sz + dz),
            v3(sx + 1.95, 2.6, sz + dz + 0.15),
            yellow,
            MAT_MATTE,
        );
    }
    m.cuboid(
        v3(sx, 2.0, sz),
        v3(sx + 1.95, 2.12, sz + 2.55),
        rgb(60, 60, 60),
        MAT_MATTE,
    );
    for s in 0..6 {
        let y = 0.33 * (s + 1) as f64;
        let x = sx + 2.0 + (5 - s) as f64 * 0.35;
        m.cuboid(
            v3(x, y - 0.06, sz + 0.3),
            v3(x + 0.35, y, sz + 2.2),
            rgb(60, 60, 60),
            MAT_MATTE,
        );
    }

    FieldMesh {
        simulator: true,
        id: MESH_ID,
        opaque: m.v,
        decals: Vec::new(),
        decal_lines: Vec::new(),
    }
}

/// The showroom camera at `t` seconds: a slow circle around a jet of
/// half-length `size`, low and high by turns, looking a little above the
/// jet's middle.  Returns (eye, attitude, horizontal fov in degrees).
pub fn camera(t: f64, size: f64) -> (V3, Frame, f64) {
    let yaw = 0.75 + t * 0.11;
    let want = size * 2.1 + 9.0;
    let dir = v3(libm::sin(yaw), 0.0, libm::cos(yaw));
    // stay inside, short of the walls (and of the door)
    let room = |d: f64, lim: f64| {
        if d.abs() > 1e-6 {
            (lim / d.abs()).max(0.0)
        } else {
            f64::MAX
        }
    };
    let mut dist = want.min(room(dir.x, HALF_W - 3.0));
    dist = dist.min(if dir.z < 0.0 {
        room(dir.z, -BACK - 3.0)
    } else {
        room(dir.z, FRONT - 1.5)
    });
    let height = 1.6 + (size * 0.35 + 1.5) * (0.5 + 0.5 * libm::sin(t * 0.07 + 1.0));
    let pos = v3(dir.x * dist, height, dir.z * dist);
    let aim = v3(0.0, (size * 0.18).max(1.4), 0.0);
    let att = Frame::look((aim - pos).norm(), v3(0.0, 1.0, 0.0));
    // a wider lens when the walls bring the camera in
    let fov = (48.0 * want / dist).clamp(48.0, 84.0);
    (pos, att, fov)
}

/* ---------- the showroom in the engine ---------- */

use super::game::AIRCRAFT_CHOICES;
use super::Engine;
use crate::flyby::{DrawFlags, FlyBy, SceneParts};
use crate::impulse::types::PosAtt;

/// Seconds each aircraft is shown while "random" is chosen.
const RANDOM_EVERY: f64 = 4.0;

/// This frame's showroom: the aircraft on show and the camera.
pub struct ShowView {
    /// Seconds since the showroom opened.
    pub time: f64,
    /// `sim_aircraft` choice on show (never "random").
    pub choice: usize,
    pub eye: V3,
    pub att: Frame,
    pub fov: f64,
}

/// The `assets::AIRCRAFT` model drawn for a `sim_aircraft` choice (None for
/// the engine's own jets).
pub fn model_of(choice: usize) -> Option<usize> {
    let name = AIRCRAFT_CHOICES.get(choice)?;
    crate::assets::AIRCRAFT.iter().position(|(n, _)| n == name)
}

/// The airframe figures of a choice (the built-in jets fly as trainers).
pub fn airframe_of(choice: usize) -> crate::sim::fdm::Airframe {
    let name = AIRCRAFT_CHOICES.get(choice).copied().unwrap_or("F16");
    let trainer = super::jets::build(name).map_or(name, |j| j.trainer);
    crate::sim::fdm::airframe(trainer)
}

impl Engine {
    /// The choice on show: the briefing's aircraft, or a new one every few
    /// seconds for "random".
    pub(super) fn showroom_choice(&self) -> Option<usize> {
        let choice = self.shell.briefing_aircraft()?;
        if choice != 0 {
            return Some(choice);
        }
        let n = AIRCRAFT_CHOICES.len() - 1;
        Some(1 + (self.showroom_t / RANDOM_EVERY) as usize % n)
    }

    /// The model the showroom needs imported (`sync_detail`).
    pub(super) fn showroom_model(&self) -> Option<usize> {
        self.showroom_since?;
        model_of(self.showroom_choice()?)
    }

    /// Start the showroom clock and build the jet on show if it is one of
    /// the engine's own.
    pub(super) fn prepare_showroom(&mut self) {
        let now = (self.now)();
        let since = *self.showroom_since.get_or_insert(now);
        self.showroom_t = (now - since) / 1000.0;
        let Some(choice) = self.showroom_choice() else { return };
        let name = AIRCRAFT_CHOICES[choice];
        if model_of(choice).is_none() && self.showroom_jet.as_ref().map(|j| j.0) != Some(name) {
            self.showroom_jet = super::jets::build(name).map(|j| (name, j));
        }
    }

    /// Make the gear-down models this frame draws: aircraft on the
    /// ground, and the one in the showroom.
    pub(super) fn prepare_gear(&mut self, show: Option<&ShowView>) {
        let (models, _) = self.fb.models();
        let mut need: Vec<std::rc::Rc<crate::impulse::srf::Srf>> = Vec::new();
        if let Some(m) = show.and_then(|s| model_of(s.choice)).and_then(|m| models.get(m)) {
            need.push(m.clone());
        }
        if let (Some(w), None) = (&self.game.world, &self.game.jet) {
            for p in w.planes.iter().filter(|p| p.body.on_ground) {
                if let Some(m) = models.get(p.model) {
                    need.push(m.clone());
                }
            }
        }
        for m in need {
            self.gear.get(&m);
        }
    }

    pub(super) fn showroom_view(&self) -> ShowView {
        let time = self.showroom_t;
        let choice = self.showroom_choice().unwrap_or(1);
        let size = airframe_of(choice).size;
        let (eye, att, fov) = camera(time, size);
        ShowView {
            time,
            choice,
            eye,
            att,
            fov,
        }
    }
}

/// The scene parts for the showroom: the jet on its wheels (or belly) at
/// the middle of the floor, nose to the door.
pub fn parts<'a>(
    s: &ShowView,
    fb: &'a FlyBy,
    jet: Option<&'a (&'static str, super::jets::Jet)>,
    gear: &'a super::gear::GearCache,
) -> SceneParts<'a> {
    let (models, _) = fb.models();
    let name = AIRCRAFT_CHOICES[s.choice];
    let srf: Option<&crate::impulse::srf::Srf> = match model_of(s.choice) {
        Some(m) => models.get(m).map(|r| gear.peek(r).unwrap_or(r).as_ref()),
        None => jet.filter(|j| j.0 == name).map(|j| j.1.mesh(true).as_ref()),
    };
    let mut aircraft = Vec::new();
    if let Some(srf) = srf {
        let low = srf.v.iter().map(|v| v.p.y).fold(f64::MAX, f64::min);
        let low = if low.is_finite() { low } else { 0.0 };
        let pose = PosAtt {
            p: v3(0.0, FLOOR - low, 0.0).pt(),
            a: Frame::default().angle(),
        };
        aircraft.push((srf, pose));
    }
    let view = crate::sim::camera::View {
        pos: s.eye,
        att: s.att,
        fov: s.fov,
        hide_target: false,
    };
    SceneParts {
        field: None,
        aircraft,
        eye: super::game::view_posatt(&view),
        fov_tan: Some(libm::tan((s.fov * 0.5).to_radians())),
        smokes: Vec::new(),
        time: s.time,
        draw: DrawFlags {
            sky: true,
            field: true,
            grid: false,
            aircraft: true,
            smoke: false,
            vapor: false,
        },
        focus: v3(0.0, 1.5, 0.0).pt(),
    }
}

/// Put the hangar, its light and the lamps' glow into a built scene.
pub fn dress(s: &mut crate::gpu::scene::Scene, mesh: &mut Option<std::rc::Rc<FieldMesh>>, time: f64) {
    let m = mesh.get_or_insert_with(|| std::rc::Rc::new(build())).clone();
    s.field = Some(m);
    s.weather = crate::gpu::scene::Weather {
        seconds: time as f32,
        light: SUN,
        day: 1.0,
        dusk: 0.15,
        cover: 0.0,
        rain: 0.0,
        mist: 0.0,
    };
    s.draw_sky = true;
    s.terrain = false;
    s.trees = false;
    s.fog_dist = 6000.0;
    s.frozen = None;
    let eye = crate::impulse::types::Point::new(s.eye[0] as f64, s.eye[1] as f64, s.eye[2] as f64);
    for p in lamps() {
        crate::gpu::explosion::light(&mut s.glow, eye, p.pt(), 2.2, [1.0, 0.9, 0.72], 0.5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn showroom_camera_stays_in_the_hangar() {
        for size in [5.0, 8.0, 12.0, 27.0] {
            for i in 0..200 {
                let (p, _, fov) = camera(i as f64 * 0.37, size);
                let inside = p.x.abs() < HALF_W - 1.0 && p.z > BACK + 1.0;
                let past_door = p.z > FRONT - 1.0;
                assert!(inside && (!past_door || p.x.abs() < DOOR_HALF), "size {size}: {p:?}");
                assert!((48.0..=84.0).contains(&fov));
            }
        }
        assert!(!build().opaque.is_empty());
    }
}
