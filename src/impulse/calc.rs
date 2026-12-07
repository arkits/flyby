//! Port of `impulse/src/icalc.c` (only the routines FLYBY2 reaches) plus
//! `itwist.c`.

use super::tables::{BI_POW60_TAB, BI_UNIT_TAB};
use super::types::*;

/// `BiAbs(a)`: `((a)>=0 ? (a) : -(a))`.
#[inline]
pub fn bi_abs(a: f64) -> f64 {
    if a >= 0.0 {
        a
    } else {
        -a
    }
}

/// `BiLength2`
#[inline]
pub fn length2(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}

/// `BiLength3(x,y,z)` = `BiLength2(x,BiLength2(y,z))`
#[inline]
pub fn length3(x: f64, y: f64, z: f64) -> f64 {
    length2(x, length2(y, z))
}

#[inline]
pub fn length_point3(p: &Point) -> f64 {
    length3(p.x, p.y, p.z)
}

/// `BiAtan` (returns long)
#[inline]
pub fn atan_l(s: f64) -> i32 {
    let t = libm::atan(s);
    c_long(t * 32768.0 / YSPI)
}

/// `BiAtanF`
#[inline]
pub fn atan_f(s: f64) -> f64 {
    let t = libm::atan(s);
    t * 32768.0 / YSPI
}

/// `BiQuickNormalize`: table-driven normalisation used by the shader.
#[allow(clippy::redundant_comparisons)] // `abz>0.0 && abz>=YSEPS` is verbatim
pub fn quick_normalize(src: &Point) -> (Point, bool) {
    let abx = bi_abs(src.x);
    let aby = bi_abs(src.y);
    let abz = bi_abs(src.z);
    let lookup = |tx: f64, ty: f64| -> Point {
        let tabx = c_long(tx * 31.0).wrapping_add(31);
        let taby = c_long(ty * 31.0).wrapping_add(31);
        let idx = taby.wrapping_mul(64).wrapping_add(tabx);
        // Out-of-table indices are undefined behaviour in C; they can only
        // occur for non-finite input.  Clamp to keep the port memory safe.
        let idx = idx.clamp(0, 4095) as usize;
        let v = BI_UNIT_TAB[idx];
        Point::new(v[0] as f64, v[1] as f64, v[2] as f64)
    };
    if abx > aby && abx > abz && abx >= YSEPS {
        let tmp = div(src, src.x);
        let t = lookup(tmp.z, tmp.y);
        if src.x > 0.0 {
            (Point::new(t.z, t.y, t.x), true)
        } else {
            (Point::new(-t.z, -t.y, -t.x), true)
        }
    } else if aby > abz && aby >= YSEPS {
        let tmp = div(src, src.y);
        let t = lookup(tmp.x, tmp.z);
        if src.y > 0.0 {
            (Point::new(t.x, t.z, t.y), true)
        } else {
            (Point::new(-t.x, -t.z, -t.y), true)
        }
    } else if abz > 0.0 && abz >= YSEPS {
        let tmp = div(src, src.z);
        let t = lookup(tmp.x, tmp.y);
        if src.z > 0.0 {
            (Point::new(t.x, t.y, t.z), true)
        } else {
            (Point::new(-t.x, -t.y, -t.z), true)
        }
    } else {
        (Point::new(0.0, 0.0, 0.0), false)
    }
}

/// `BiPow60`
pub fn pow60(t: f64) -> f64 {
    if 1.0 <= t {
        1.0
    } else if t < 0.0 {
        0.0
    } else {
        BI_POW60_TAB[(t * 1024.0) as usize] as f64
    }
}

/// `BiNearClipLine`
pub fn near_clip_line(p: &[Point; 2], z: f64) -> [Point; 2] {
    if p[0].z > z && p[1].z > z {
        *p
    } else if p[0].z <= z && p[1].z <= z {
        let mut c = *p;
        c[0].z = z;
        c[1].z = z;
        c
    } else if p[0].z <= z {
        let vec = sub(&p[1], &p[0]);
        let vec = mul(&vec, (z - p[0].z) / vec.z);
        [add(&p[0], &vec), p[1]]
    } else {
        let vec = sub(&p[0], &p[1]);
        let vec = mul(&vec, (z - p[1].z) / vec.z);
        [p[0], add(&p[1], &vec)]
    }
}

/// `BiNearClipPolyg`
pub fn near_clip_polyg(p: &[Point], z: f64) -> Vec<Point> {
    let np = p.len();
    let mut c = Vec::with_capacity(np * 2);
    if np == 0 {
        return c;
    }
    for i in 0..np - 1 {
        if p[i].z > z {
            c.push(p[i]);
            if p[i + 1].z <= z {
                let vec = sub(&p[i + 1], &p[i]);
                let vec = mul(&vec, (z - p[i].z) / vec.z);
                c.push(add(&p[i], &vec));
            }
        } else if p[i + 1].z > z {
            let vec = sub(&p[i + 1], &p[i]);
            let vec = mul(&vec, (z - p[i].z) / vec.z);
            c.push(add(&p[i], &vec));
        }
    }
    if p[np - 1].z > z {
        c.push(p[np - 1]);
        if p[0].z <= z {
            let vec = sub(&p[0], &p[np - 1]);
            let vec = mul(&vec, (z - p[np - 1].z) / vec.z);
            c.push(add(&p[np - 1], &vec));
        }
    } else if p[0].z > z {
        let vec = sub(&p[0], &p[np - 1]);
        let vec = mul(&vec, (z - p[np - 1].z) / vec.z);
        c.push(add(&p[np - 1], &vec));
    }
    c
}

/// `BiNormalize`: leaves `src` unchanged when it is shorter than YSEPS.
pub fn normalize(src: &Point) -> Point {
    let l = length_point3(src);
    if l >= YSEPS {
        div(src, l)
    } else {
        *src
    }
}

/// `BiOuterProduct`
#[inline]
pub fn outer_product(v1: &Point, v2: &Point) -> Point {
    Point::new(
        v1.y * v2.z - v1.z * v2.y,
        v1.z * v2.x - v1.x * v2.z,
        v1.x * v2.y - v1.y * v2.x,
    )
}

/// `BiFindKeenEdge`
fn find_keen_edge(p: &[Point]) -> ([Point; 3], bool) {
    let np = p.len() as isize;
    let mut v_cos = 1.0f64;
    let mut id_top = 0usize;
    let mut i = 0isize;
    while i < np - 2 {
        let iu = i as usize;
        let v0 = normalize(&sub(&p[iu + 1], &p[iu]));
        let v1 = normalize(&sub(&p[iu + 2], &p[iu + 1]));
        let inr = bi_abs(inner(&v0, &v1));
        if inr < v_cos {
            v_cos = inr;
            id_top = iu;
        }
        i += 1;
    }
    let o = [p[id_top], p[id_top + 1], p[id_top + 2]];
    (o, v_cos != 1.0)
}

/// `BiAverageNormalVector`.  Returns `None` where the C version returns
/// `BI_FALSE` without writing `*nom`.
pub fn average_normal_vector(p: &[Point]) -> Option<Point> {
    if p.len() < 3 {
        return None;
    }
    let (k, ok) = find_keen_edge(p);
    if ok {
        let v0 = sub(&k[1], &k[0]);
        let v1 = sub(&k[2], &k[1]);
        Some(outer_product(&v0, &v1))
    } else {
        None
    }
}

/// `BiRightAngleVector`
pub fn right_angle_vector(src: &Point) -> Point {
    if bi_abs(src.x) <= YSEPS {
        Point::new(1.0, 0.0, 0.0)
    } else if bi_abs(src.y) <= YSEPS {
        Point::new(0.0, 1.0, 0.0)
    } else if bi_abs(src.z) <= YSEPS {
        Point::new(0.0, 0.0, 1.0)
    } else {
        let (a, b, c) = (src.x, src.y, src.z);
        normalize(&Point::new(2.0 * b * c, -a * c, -a * b))
    }
}

/// `BiAngle2` (returns long)
pub fn angle2(vec: &Point2) -> i32 {
    let ax = bi_abs(vec.x);
    let ay = bi_abs(vec.y);
    if ax < YSEPS && ay < YSEPS {
        0
    } else if ax >= ay {
        let a = atan_l(vec.y / ax);
        if vec.x > 0.0 {
            a
        } else if vec.y > 0.0 {
            0x8000i32.wrapping_sub(a)
        } else {
            (-0x8000i32).wrapping_sub(a)
        }
    } else if ax < ay {
        let a = atan_l(vec.x / ay);
        if vec.y > 0.0 {
            0x4000i32.wrapping_sub(a)
        } else {
            (-0x4000i32).wrapping_add(a)
        }
    } else {
        // Falls off the end of a non-void function in C (NaN input only).
        0
    }
}

/// `BiAngle2F`
pub fn angle2f(vec: &Point2) -> f64 {
    let ax = bi_abs(vec.x);
    let ay = bi_abs(vec.y);
    if ax < YSEPS && ay < YSEPS {
        0.0
    } else if ax >= ay {
        let a = atan_f(vec.y / ax);
        if vec.x > 0.0 {
            a
        } else if vec.y > 0.0 {
            32768.0 - a
        } else {
            -32768.0 - a
        }
    } else if ax < ay {
        let a = atan_f(vec.x / ay);
        if vec.y > 0.0 {
            16384.0 - a
        } else {
            -16384.0 + a
        }
    } else {
        0.0
    }
}

/// `BiRot2`
pub fn rot2(src: &Point2, ang: i32) -> Point2 {
    let s = bi_sin(ang as f64);
    let c = bi_cos(ang as f64);
    Point2::new(c * src.x - s * src.y, s * src.x + c * src.y)
}

/// `BiRot2F`
pub fn rot2f(src: &Point2, ang: f64) -> Point2 {
    let s = bi_sin(ang);
    let c = bi_cos(ang);
    Point2::new(c * src.x - s * src.y, s * src.x + c * src.y)
}

/// `BiAngleToVector`
pub fn angle_to_vector(an: &Angle) -> (Point, Point) {
    let trg = Trigon::from_angle(an);
    (
        rot_fast_l2g(&Point::new(0.0, 0.0, 1.0), &trg),
        rot_fast_l2g(&Point::new(0.0, 1.0, 0.0), &trg),
    )
}

/// `BiAngleToVectorF`
pub fn angle_to_vector_f(an: &AngleF) -> (Point, Point) {
    let trg = Trigon::from_anglef(an);
    (
        rot_fast_l2g(&Point::new(0.0, 0.0, 1.0), &trg),
        rot_fast_l2g(&Point::new(0.0, 1.0, 0.0), &trg),
    )
}

/// `BiVectorToHeadPitch`.  Leaves `an.b` untouched in the vertical branch,
/// exactly like `BiSetAngleDeg(an,0,±90,0)` (which does set b to 0).
pub fn vector_to_head_pitch(an: &mut Angle, eye: &Point) {
    if bi_abs(eye.x) <= YSEPS && bi_abs(eye.z) <= YSEPS {
        // BiSetAngleDeg(an,0,(eye->y>=0 ? 90 : -90),0)
        let p: i32 = if eye.y >= 0.0 { 90 } else { -90 };
        an.h = 0;
        an.p = p * 0x10000 / 360;
        an.b = 0;
    } else {
        let v2 = Point2::new(eye.z, -eye.x);
        an.h = angle2(&v2);
        let hor = if bi_abs(eye.z) > bi_abs(eye.x) {
            eye.z / bi_cos(an.h as f64)
        } else {
            -eye.x / bi_sin(an.h as f64)
        };
        let v2 = Point2::new(hor, eye.y);
        an.p = angle2(&v2);
        an.b = 0;
    }
}

/// `BiVectorToHeadPitchF`
pub fn vector_to_head_pitch_f(an: &mut AngleF, eye: &Point) {
    if bi_abs(eye.x) <= YSEPS && bi_abs(eye.z) <= YSEPS {
        an.h = 0.0;
        an.p = if eye.y >= 0.0 { 16384.0 } else { -16384.0 };
        an.b = 0.0;
    } else {
        let v2 = Point2::new(eye.z, -eye.x);
        an.h = angle2f(&v2) as f32;
        let hor = if bi_abs(eye.z) > bi_abs(eye.x) {
            eye.z / bi_cos(an.h as f64)
        } else {
            -eye.x / bi_sin(an.h as f64)
        };
        let v2 = Point2::new(hor, eye.y);
        an.p = angle2f(&v2) as f32;
        an.b = 0.0;
    }
}

/// `BiVectorToAngle`
pub fn vector_to_angle(eye: &Point, up: &Point) -> Angle {
    let mut an = Angle::default();
    vector_to_head_pitch(&mut an, eye);
    let tmp = rot_g2l(up, &an);
    let v2 = Point2::new(tmp.y, -tmp.x);
    an.b = angle2(&v2);
    an
}

/// `BiVectorToAngleF`
pub fn vector_to_angle_f(eye: &Point, up: &Point) -> AngleF {
    let mut an = AngleF::default();
    vector_to_head_pitch_f(&mut an, eye);
    // BiRotGtoL(&tmp,up,an) with a float angle.
    let tmp = rot_fast_g2l(up, &Trigon::from_anglef(&an));
    let v2 = Point2::new(tmp.y, -tmp.x);
    an.b = angle2f(&v2) as f32;
    an
}

/// `BiPitchUp`
pub fn pitch_up(src: &Angle, pit: i32, yaw: i32) -> Angle {
    let tmp = rot2(&Point2::new(0.0, bi_cos(pit as f64)), yaw);
    let eye = Point::new(tmp.x, bi_sin(pit as f64), tmp.y);
    let tmp = rot2(&Point2::new(0.0, -bi_sin(pit as f64)), yaw);
    let up = Point::new(tmp.x, bi_cos(pit as f64), tmp.y);
    let eye = rot_l2g(&eye, src);
    let up = rot_l2g(&up, src);
    vector_to_angle(&eye, &up)
}

/// `BiConvAxisGtoLF`
pub fn conv_axis_g2l_f(src: &AxisF, bas: &AxisF) -> AxisF {
    let p = conv_g2l(&src.p, bas);
    let (ev, uv) = angle_to_vector_f(&src.a);
    let ev = rot_fast_g2l(&ev, &bas.t);
    let uv = rot_fast_g2l(&uv, &bas.t);
    let a = vector_to_angle_f(&ev, &uv);
    AxisF {
        p,
        a,
        t: Trigon::from_anglef(&a),
    }
}

/// `BiConvAxisLtoGF`
pub fn conv_axis_l2g_f(src: &AxisF, bas: &AxisF) -> AxisF {
    let p = conv_l2g(&src.p, bas);
    let (ev, uv) = angle_to_vector_f(&src.a);
    let ev = rot_fast_l2g(&ev, &bas.t);
    let uv = rot_fast_l2g(&uv, &bas.t);
    let a = vector_to_angle_f(&ev, &uv);
    AxisF {
        p,
        a,
        t: Trigon::from_anglef(&a),
    }
}

/// `BiConvPosLtoG` from `ifield.c`
pub fn conv_pos_l2g(org: &PosAtt, axs: &Axis) -> PosAtt {
    let (ev, uv) = angle_to_vector(&org.a);
    let ev = rot_fast_l2g(&ev, &axs.t);
    let uv = rot_fast_l2g(&uv, &axs.t);
    let a = vector_to_angle(&ev, &uv);
    let p = conv_l2g(&org.p, axs);
    PosAtt { p, a }
}

/* ---------------------------------------------------------------- itwist.c */

pub const BITWIST_UNKNOWN: i32 = 0;
pub const BITWIST_RIGHT: i32 = 1;
pub const BITWIST_LEFT: i32 = 2;

/// `BiTwist3`
pub fn twist3(p: &[Point], nom: &Point) -> i32 {
    let mut np = p.len();
    if np == 0 {
        return BITWIST_UNKNOWN;
    }
    if p[0].x == p[np - 1].x && p[0].y == p[np - 1].y && p[0].z == p[np - 1].z {
        np -= 1;
    }
    let z_vec = right_angle_vector(nom);
    let loc = PosAtt {
        p: p[0],
        a: vector_to_angle(&z_vec, nom),
    };
    let axs = make_axis(&loc);
    let tmp: Vec<Point2> = p[..np]
        .iter()
        .map(|q| {
            let pp = conv_g2l(q, &axs);
            Point2::new(pp.x, pp.z)
        })
        .collect();
    twist2(&tmp)
}

/// `BiTwist2`
pub fn twist2(p: &[Point2]) -> i32 {
    let mut np = p.len();
    if np == 0 {
        return BITWIST_UNKNOWN;
    }
    if p[0].x == p[np - 1].x && p[0].y == p[np - 1].y {
        np -= 1;
    }
    for i in 0..np {
        let tw = twist2_one(&p[..np], i);
        if tw != BITWIST_UNKNOWN {
            return tw;
        }
    }
    BITWIST_UNKNOWN
}

const TWCRS_ONVTX: i32 = 0;
const TWCRS_INSIDE: i32 = 1;
const TWCRS_OUTSIDE: i32 = 2;
const TWCRS_NOCROSS: i32 = 3;

fn twist_vector2(p: &[Point2], n: usize) -> Point2 {
    let org = if n == p.len() - 1 { p[0] } else { p[n + 1] };
    Point2::new(org.x - p[n].x, org.y - p[n].y)
}

fn twist2_one(p: &[Point2], n: usize) -> i32 {
    let np = p.len();
    let vec = twist_vector2(p, n);
    if bi_abs(vec.x) + bi_abs(vec.y) <= YSEPS {
        return BITWIST_UNKNOWN;
    }
    let a1 = Point2::new(p[n].x + vec.x / 2.0, p[n].y + vec.y / 2.0);
    let avec = Point2::new(-vec.y, vec.x);
    let mut n_crs = 0;
    for i in 0..np {
        if i == n {
            continue;
        }
        let vec = twist_vector2(p, i);
        let b1 = p[i];
        let b2 = Point2::new(b1.x + vec.x, b1.y + vec.y);
        match two_line_cross(&a1, &avec, &b1, &b2) {
            TWCRS_INSIDE => n_crs += 1,
            TWCRS_ONVTX => return BITWIST_UNKNOWN,
            _ => {}
        }
    }
    if n_crs % 2 == 0 {
        BITWIST_RIGHT
    } else {
        BITWIST_LEFT
    }
}

fn two_line_cross(a1: &Point2, avec: &Point2, b1: &Point2, b2: &Point2) -> i32 {
    let c = Point2::new(b1.x - a1.x, b1.y - a1.y);
    let p = *avec;
    let q = Point2::new(b2.x - b1.x, b2.y - b1.y);
    let fra = c.x * p.y - c.y * p.x;
    let frb = q.y * p.x - q.x * p.y;
    if bi_abs(frb) <= YSEPS {
        return TWCRS_NOCROSS;
    }
    let t = fra / frb;
    let s = if bi_abs(p.x) > YSEPS {
        (c.x + q.x * t) / p.x
    } else if bi_abs(p.y) > YSEPS {
        (c.y + q.y * t) / p.y
    } else {
        return TWCRS_NOCROSS;
    };
    if s <= 0.0 {
        TWCRS_NOCROSS
    } else if bi_abs(t) <= YSEPS || bi_abs(1.0 - t) <= YSEPS {
        TWCRS_ONVTX
    } else if t < YSEPS || 1.0 - YSEPS < t {
        TWCRS_OUTSIDE
    } else {
        TWCRS_INSIDE
    }
}
