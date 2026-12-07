//! Core Blue Impulse types and inline macros from `impulse.h`.
//!
//! `real` is `double` in the original; `BIANGLEF` stores `float` angles while
//! `BIANGLE` stores `long` (32-bit on Win32) angles where 0x10000 is a full
//! turn.  Those storage widths are preserved because the library round-trips
//! angles through them and the rounding is observable.

pub const YSPI: f64 = 3.14159265;
pub const YSEPS: f64 = 0.0001;

/// A C `float` literal (`0.3F`) promoted to `double`, as happens when the
/// original assigns `...F` constants to `real` variables.
#[inline]
pub fn flt(v: f32) -> f64 {
    v as f64
}

/// `(long)x` as compiled by MSVC for Win32: truncation toward zero, and the
/// "integer indefinite" value 0x80000000 for NaN or out-of-range input.
#[inline]
pub fn c_long(x: f64) -> i32 {
    if x.is_nan() || x >= 2147483648.0 || x <= -2147483649.0 {
        i32::MIN
    } else {
        x as i32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub type Vector = Point;

impl Point {
    #[inline]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Point { x, y, z }
    }
}

#[inline]
pub fn add(a: &Point, b: &Point) -> Point {
    Point::new(a.x + b.x, a.y + b.y, a.z + b.z)
}
#[inline]
pub fn sub(a: &Point, b: &Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y, a.z - b.z)
}
#[inline]
pub fn mul(a: &Point, m: f64) -> Point {
    Point::new(a.x * m, a.y * m, a.z * m)
}
#[inline]
pub fn div(a: &Point, d: f64) -> Point {
    Point::new(a.x / d, a.y / d, a.z / d)
}
#[inline]
pub fn inner(a: &Point, b: &Point) -> f64 {
    (a.x * b.x) + (a.y * b.y) + (a.z * b.z)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

impl Point2 {
    #[inline]
    pub const fn new(x: f64, y: f64) -> Self {
        Point2 { x, y }
    }
}

/// `BIANGLE` (long h,p,b).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Angle {
    pub h: i32,
    pub p: i32,
    pub b: i32,
}

impl Angle {
    pub const fn new(h: i32, p: i32, b: i32) -> Self {
        Angle { h, p, b }
    }
}

/// `BIANGLEF` (float h,p,b).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AngleF {
    pub h: f32,
    pub p: f32,
    pub b: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trigon {
    pub sinh: f64,
    pub cosh: f64,
    pub sinp: f64,
    pub cosp: f64,
    pub sinb: f64,
    pub cosb: f64,
}

/// `BiSin(a)`: `sin(((real)(a))*YSPI/32768.0F)`.
///
/// All transcendental functions go through the `libm` crate so every target
/// (wasm, macOS, Linux, Windows) rounds identically.
#[inline]
pub fn bi_sin(a: f64) -> f64 {
    libm::sin(a * YSPI / 32768.0)
}
#[inline]
pub fn bi_cos(a: f64) -> f64 {
    libm::cos(a * YSPI / 32768.0)
}
#[inline]
pub fn bi_tan(a: f64) -> f64 {
    libm::tan(a * YSPI / 32768.0)
}

impl Trigon {
    /// `BiMakeTrigonomy` from a `BIANGLE`.
    pub fn from_angle(a: &Angle) -> Self {
        Self::from_hpb(a.h as f64, a.p as f64, a.b as f64)
    }
    /// `BiMakeTrigonomy` from a `BIANGLEF`.
    pub fn from_anglef(a: &AngleF) -> Self {
        Self::from_hpb(a.h as f64, a.p as f64, a.b as f64)
    }
    #[inline]
    fn from_hpb(h: f64, p: f64, b: f64) -> Self {
        Trigon {
            sinh: bi_sin(h),
            cosh: bi_cos(h),
            sinp: bi_sin(p),
            cosp: bi_cos(p),
            sinb: bi_sin(b),
            cosb: bi_cos(b),
        }
    }
}

/// `BIPOSATT`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PosAtt {
    pub p: Point,
    pub a: Angle,
}

/// `BIAXIS`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Axis {
    pub p: Point,
    pub a: Angle,
    pub t: Trigon,
}

/// `BIAXISF`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AxisF {
    pub p: Point,
    pub a: AngleF,
    pub t: Trigon,
}

/// Anything with a position and a trigonometry table, so `BiConvLtoG` and
/// friends work on both `BIAXIS` and `BIAXISF`.
pub trait HasAxis {
    fn pos(&self) -> &Point;
    fn trg(&self) -> &Trigon;
}
impl HasAxis for Axis {
    fn pos(&self) -> &Point {
        &self.p
    }
    fn trg(&self) -> &Trigon {
        &self.t
    }
}
impl HasAxis for AxisF {
    fn pos(&self) -> &Point {
        &self.p
    }
    fn trg(&self) -> &Trigon {
        &self.t
    }
}

/// `BiPntAngToAxis` / `BiMakeAxis`
pub fn make_axis(src: &PosAtt) -> Axis {
    Axis {
        p: src.p,
        a: src.a,
        t: Trigon::from_angle(&src.a),
    }
}

/// `BiMakeAxisF`: angles are stored as float, trigonometry comes from the
/// original long angles.
pub fn make_axisf(src: &PosAtt) -> AxisF {
    AxisF {
        p: src.p,
        a: AngleF {
            h: src.a.h as f32,
            p: src.a.p as f32,
            b: src.a.b as f32,
        },
        t: Trigon::from_angle(&src.a),
    }
}

/// `BiRotFastLtoG`
#[inline]
pub fn rot_fast_l2g(src: &Point, trg: &Trigon) -> Point {
    let tx = trg.cosb * src.x - trg.sinb * src.y;
    let ty = trg.sinb * src.x + trg.cosb * src.y;
    let tz = trg.cosp * src.z - trg.sinp * ty;
    let dy = trg.sinp * src.z + trg.cosp * ty;
    let dx = trg.cosh * tx - trg.sinh * tz;
    let dz = trg.sinh * tx + trg.cosh * tz;
    Point::new(dx, dy, dz)
}

/// `BiRotFastGtoL`
#[inline]
pub fn rot_fast_g2l(src: &Point, trg: &Trigon) -> Point {
    let tx = trg.cosh * src.x + trg.sinh * src.z;
    let tz = -trg.sinh * src.x + trg.cosh * src.z;
    let dz = trg.cosp * tz + trg.sinp * src.y;
    let ty = -trg.sinp * tz + trg.cosp * src.y;
    let dx = trg.cosb * tx + trg.sinb * ty;
    let dy = -trg.sinb * tx + trg.cosb * ty;
    Point::new(dx, dy, dz)
}

/// `BiRotLtoG(dst,src,ang)` for a `BIANGLE`.
#[inline]
pub fn rot_l2g(src: &Point, a: &Angle) -> Point {
    rot_fast_l2g(src, &Trigon::from_angle(a))
}

/// `BiRotGtoL(dst,src,ang)` for a `BIANGLE`.
#[inline]
pub fn rot_g2l(src: &Point, a: &Angle) -> Point {
    rot_fast_g2l(src, &Trigon::from_angle(a))
}

/// `BiConvLtoG`
#[inline]
pub fn conv_l2g<A: HasAxis>(src: &Point, axs: &A) -> Point {
    let r = rot_fast_l2g(src, axs.trg());
    add(&r, axs.pos())
}

/// `BiConvGtoL`
#[inline]
pub fn conv_g2l<A: HasAxis>(src: &Point, axs: &A) -> Point {
    let d = sub(src, axs.pos());
    rot_fast_g2l(&d, axs.trg())
}

/// `BICOLOR` (stored in g,r,b order, unsigned).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color {
    pub g: u32,
    pub r: u32,
    pub b: u32,
}

impl Color {
    /// `BiSetColorRGB(col,r,g,b)` – the arguments come from `atoi`, so they
    /// are stored as the two's-complement bit pattern of an int.
    pub fn rgb(r: i32, g: i32, b: i32) -> Self {
        Color {
            g: g as u32,
            r: r as u32,
            b: b as u32,
        }
    }
}

pub const BI_BLACK: Color = Color { g: 0, r: 0, b: 0 };
pub const BI_BLUE: Color = Color { g: 0, r: 0, b: 255 };
pub const BI_WHITE: Color = Color { g: 255, r: 255, b: 255 };

/// `BIPOINTS` (long x,y).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointS {
    pub x: i32,
    pub y: i32,
}

impl PointS {
    pub const fn new(x: i32, y: i32) -> Self {
        PointS { x, y }
    }
}

/// `BIPROJ`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Proj {
    pub lx: i32,
    pub ly: i32,
    pub cx: i32,
    pub cy: i32,
    pub magx: f64,
    pub magy: f64,
    pub nearz: f64,
    pub farz: f64,
}

/// `BiProject`
#[inline]
pub fn project(src: &Point, prj: &Proj) -> PointS {
    PointS {
        x: prj.cx.wrapping_add(c_long(src.x * prj.magx / src.z)),
        y: prj.cy.wrapping_sub(c_long(src.y * prj.magy / src.z)),
    }
}

pub const BI_ORG_P: Point = Point { x: 0.0, y: 0.0, z: 0.0 };
pub const BI_ORG_PA: PosAtt = PosAtt {
    p: BI_ORG_P,
    a: Angle { h: 0, p: 0, b: 0 },
};
pub const BI_VEC_X: Point = Point { x: 1.0, y: 0.0, z: 0.0 };
pub const BI_VEC_Y: Point = Point { x: 0.0, y: 1.0, z: 0.0 };

/// `BiSame`
#[inline]
pub fn same(x: f64, y: f64) -> bool {
    (x - y).abs() <= YSEPS
}
