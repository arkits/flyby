//! A crash: the flash and fireball, burning debris thrown out along the
//! impact, a fire on the ground and a column of black smoke drifting
//! downwind.  Built on the CPU as additive glow sprites (`fs_glow`) and
//! translucent smoke puffs (`fs_smoke`), from the wreck's age alone, so a
//! frame at any time is the same and nothing is stored between frames.

use super::scene::SmokeVertex;
use crate::impulse::types::Point;

/// Seconds the smoke keeps rising after the impact.
pub const SMOKE_SECONDS: f64 = 90.0;

/// A deterministic value in 0..1 from a seed.
fn hash(n: u32) -> f64 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0xFF_FFFF) as f64 / 16_777_216.0
}

fn add(a: Point, b: Point) -> Point {
    Point::new(a.x + b.x, a.y + b.y, a.z + b.z)
}
fn sub(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y, a.z - b.z)
}
fn scale(a: Point, k: f64) -> Point {
    Point::new(a.x * k, a.y * k, a.z * k)
}
fn dot(a: Point, b: Point) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}
fn cross(a: Point, b: Point) -> Point {
    Point::new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}
fn unit(a: Point) -> Point {
    let l = libm::sqrt(dot(a, a));
    if l > 1e-9 {
        scale(a, 1.0 / l)
    } else {
        Point::new(0.0, 1.0, 0.0)
    }
}

/// A camera-facing square of half-size `r` at `p`, uv -1..1 both ways.
fn billboard(out: &mut Vec<SmokeVertex>, eye: Point, p: Point, r: f64, color: [f32; 4]) {
    let view = unit(sub(p, eye));
    let mut side = cross(view, Point::new(0.0, 1.0, 0.0));
    if dot(side, side) < 1e-6 {
        side = Point::new(1.0, 0.0, 0.0);
    }
    let side = scale(unit(side), r);
    let up = scale(unit(cross(side, view)), r);
    let c = [
        sub(sub(p, side), up),
        sub(add(p, side), up),
        add(add(p, side), up),
        add(sub(p, side), up),
    ];
    let uv = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
    for i in [0, 1, 2, 0, 2, 3] {
        out.push(SmokeVertex {
            pos: [c[i].x as f32, c[i].y as f32, c[i].z as f32],
            color,
            uv: uv[i],
        });
    }
}

/// A round additive light (`fs_glow`, colour.a 0).
pub(crate) fn light(out: &mut Vec<SmokeVertex>, eye: Point, p: Point, r: f64, rgb: [f64; 3], k: f64) {
    if k > 0.003 && r > 0.0 {
        let c = [(rgb[0] * k) as f32, (rgb[1] * k) as f32, (rgb[2] * k) as f32, 0.0];
        billboard(out, eye, p, r, c);
    }
}

/// A random direction in the upper hemisphere (`up` 0 flat .. 1 straight up).
fn spray(seed: u32, up: f64) -> Point {
    let a = hash(seed) * std::f64::consts::TAU;
    let y = up * (0.15 + 0.85 * hash(seed + 1));
    let h = libm::sqrt((1.0 - y * y).max(0.0));
    Point::new(h * libm::cos(a), y, h * libm::sin(a))
}

/// The explosion `age` seconds after an impact at `at` (velocity `vel`,
/// m/s), seen from `eye`; `ground` is the height of the ground there.
/// Additive lights go to `glow`, smoke puffs (sorted far to near) to `smoke`.
pub fn push(
    glow: &mut Vec<SmokeVertex>,
    smoke: &mut Vec<SmokeVertex>,
    at: Point,
    vel: Point,
    ground: f64,
    age: f64,
    eye: Point,
) {
    if !(0.0..SMOKE_SECONDS).contains(&age) {
        return;
    }
    let t = age;
    let speed = libm::sqrt(dot(vel, vel));
    // along the ground track, where the wreckage skids and burns
    let track = unit(Point::new(vel.x, 0.0, vel.z));
    let size = (0.6 + speed / 250.0).clamp(0.6, 1.8);

    // the flash
    if t < 0.35 {
        let k = 1.0 - t / 0.35;
        light(
            glow,
            eye,
            add(at, Point::new(0.0, 6.0, 0.0)),
            90.0 * size * (0.5 + 0.5 * k),
            [1.0, 0.92, 0.75],
            3.0 * k,
        );
    }

    // the fireball: lumps rolling up and out, orange turning dull red
    if t < 3.5 {
        let grow = 1.0 - libm::exp(-t * 3.0);
        let fade = libm::pow(1.0 - t / 3.5, 1.4);
        for i in 0..18u32 {
            let d = spray(i * 7 + 11, 0.9);
            let reach = 28.0 * size * grow * (0.4 + 0.6 * hash(i * 7 + 13));
            let p = add(
                add(at, scale(d, reach)),
                add(
                    Point::new(0.0, 4.0 + 14.0 * t, 0.0),
                    scale(track, 18.0 * grow * hash(i + 90)),
                ),
            );
            let r = size * (10.0 + 14.0 * grow) * (0.7 + 0.5 * hash(i * 7 + 17));
            let hot = (1.0 - t / 1.2).clamp(0.0, 1.0);
            let rgb = [1.0, 0.35 + 0.45 * hot, 0.08 + 0.3 * hot * hot];
            light(glow, eye, p, r, rgb, 0.9 * fade);
        }
    }

    // burning debris: thrown along the impact and up, falling back
    if t < 5.0 {
        for i in 0..34u32 {
            let d = spray(i * 5 + 300, 0.95);
            let v0 = add(
                scale(d, 25.0 + 55.0 * hash(i * 5 + 301)),
                scale(Point::new(vel.x, 0.0, vel.z), 0.25),
            );
            let life = 1.5 + 3.0 * hash(i * 5 + 302);
            if t > life {
                continue;
            }
            let drag = libm::exp(-t * 0.6);
            let mut p = add(at, scale(v0, (1.0 - drag) / 0.6));
            p.y -= 4.9 * t * t;
            p.y = p.y.max(ground + 0.5);
            let k = libm::pow(1.0 - t / life, 0.7);
            light(glow, eye, p, 1.6 + 1.2 * hash(i + 303), [1.0, 0.62, 0.22], 2.2 * k);
        }
    }

    // the fire on the ground: flickering flames that slowly die down
    if t > 0.2 {
        let burn = (1.0 - t / SMOKE_SECONDS).clamp(0.0, 1.0) * (t / 0.8).min(1.0);
        for i in 0..9u32 {
            let off = add(
                scale(track, (hash(i + 500) * 2.0 - 0.6) * 22.0 * size),
                Point::new((hash(i + 510) - 0.5) * 14.0, 0.0, (hash(i + 520) - 0.5) * 14.0),
            );
            let flicker = 0.75
                + 0.25
                    * libm::sin(t * (9.0 + 5.0 * hash(i + 530)) + 6.0 * hash(i + 540))
                    * libm::sin(t * 13.7 + i as f64);
            let base = add(at, off);
            let p = Point::new(base.x, ground.max(at.y - 2.0) + 3.0 + 2.0 * flicker, base.z);
            light(
                glow,
                eye,
                p,
                size * (7.0 + 5.0 * hash(i + 550)) * flicker,
                [1.0, 0.5, 0.14],
                2.2 * burn * flicker,
            );
        }
    }

    // the smoke column: puffs born every 0.4 s at the fire, rising,
    // spreading and drifting downwind
    const EVERY: f64 = 0.4;
    const LIFE: f64 = 22.0;
    let first = ((t - LIFE) / EVERY).ceil().max(0.0) as u32;
    let last = (t / EVERY).floor() as u32;
    let mut puffs: Vec<(f64, Point, f64, [f32; 4])> = Vec::new();
    let wind = Point::new(1.0, 0.0, 0.35);
    for j in first..=last {
        let born = j as f64 * EVERY;
        let a = t - born;
        if !(0.0..LIFE).contains(&a) {
            continue;
        }
        // the fire dies down: fewer, thinner puffs late on
        let strength = (1.0 - born / SMOKE_SECONDS).clamp(0.0, 1.0);
        if strength <= 0.0 {
            continue;
        }
        let rise = 9.0 * a - 0.12 * a * a;
        let jitter = Point::new((hash(j + 900) - 0.5) * 10.0, 0.0, (hash(j + 910) - 0.5) * 10.0);
        let p = add(
            add(Point::new(at.x, ground.max(at.y - 2.0) + 16.0 + rise, at.z), jitter),
            scale(wind, 1.6 * a + 0.04 * a * a),
        );
        let r = size * (7.0 + 2.6 * a) * (0.8 + 0.4 * hash(j + 920));
        let alpha = 0.62 * strength * (a / 0.8).min(1.0) * libm::pow(1.0 - a / LIFE, 1.3);
        // soot near the fire, greyer as it thins
        let g = (0.07 + 0.02 * a).min(0.3) as f32;
        let d = sub(p, eye);
        puffs.push((dot(d, d), p, r, [g, g * 0.97, g * 0.95, alpha as f32]));
    }
    puffs.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, p, r, c) in puffs {
        billboard(smoke, eye, p, r, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explosion_then_smoke_then_nothing() {
        let at = Point::new(0.0, 0.0, 0.0);
        let vel = Point::new(0.0, -40.0, 150.0);
        let eye = Point::new(0.0, 50.0, -300.0);
        let count = |age: f64| {
            let (mut g, mut s) = (Vec::new(), Vec::new());
            push(&mut g, &mut s, at, vel, 0.0, age, eye);
            (g.len(), s.len())
        };
        let (g0, _) = count(0.1);
        assert!(g0 > 6 * 40, "flash, fireball and debris");
        let (g1, s1) = count(10.0);
        assert!(g1 > 0 && g1 < g0 && s1 > 6 * 20, "fire and a smoke column");
        assert_eq!(count(SMOKE_SECONDS + 1.0), (0, 0));
        // the same age draws the same thing
        let (mut a, mut b) = (Vec::new(), Vec::new());
        push(&mut a, &mut b, at, vel, 0.0, 7.3, eye);
        let (mut c, mut d) = (Vec::new(), Vec::new());
        push(&mut c, &mut d, at, vel, 0.0, 7.3, eye);
        assert_eq!(bytemuck::cast_slice::<_, u8>(&a), bytemuck::cast_slice::<_, u8>(&c));
        assert_eq!(bytemuck::cast_slice::<_, u8>(&b), bytemuck::cast_slice::<_, u8>(&d));
    }
}
