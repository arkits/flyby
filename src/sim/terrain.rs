//! Mountains around the airfield: a height field shared by the flight model
//! (flying into a slope is a crash) and the GPU renderer, which meshes it
//! around the camera (`gpu::terrain`).
//!
//! The ground is exactly flat (height 0) within [`FLAT`] metres of the
//! field, where the original show and the air shows fly, and rises into
//! ridged mountains by [`FULL`].  Plain integer hashing and arithmetic
//! only, so every target computes the same heights.

/// Flat ground out to here (metres from the field's origin) ...
pub const FLAT: f64 = 5000.0;
/// ... and full-height mountains from here on.
pub const FULL: f64 = 11000.0;
/// Height of the tallest peaks.
pub const PEAK: f64 = 2300.0;

fn hash(ix: i64, iz: i64) -> f64 {
    let mut h = (ix as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (iz as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Value noise in 0..1, smooth between integer lattice points.
fn vnoise(x: f64, z: f64) -> f64 {
    let (fx, fz) = (libm::floor(x), libm::floor(z));
    let (ix, iz) = (fx as i64, fz as i64);
    let (tx, tz) = (x - fx, z - fz);
    let (ux, uz) = (tx * tx * (3.0 - 2.0 * tx), tz * tz * (3.0 - 2.0 * tz));
    let a = hash(ix, iz);
    let b = hash(ix + 1, iz);
    let c = hash(ix, iz + 1);
    let d = hash(ix + 1, iz + 1);
    let top = a + (b - a) * ux;
    let bottom = c + (d - c) * ux;
    top + (bottom - top) * uz
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How mountainous the ground is at a distance `r` from the field (0..1).
pub fn mask(r: f64) -> f64 {
    smoothstep(FLAT, FULL, r)
}

/// Ground height (metres) at world `x`, `z`.
pub fn height(x: f64, z: f64) -> f64 {
    let m = mask(libm::sqrt(x * x + z * z));
    if m <= 0.0 {
        return 0.0;
    }
    // ridged fractal noise: sharp crests, rounded valleys
    let (mut px, mut pz) = (x / 7000.0 + 31.7, z / 7000.0 - 12.9);
    let (mut sum, mut amp, mut norm, mut weight) = (0.0, 1.0, 0.0, 1.0);
    for _ in 0..6 {
        let n = 1.0 - (2.0 * vnoise(px, pz) - 1.0).abs();
        let n = n * n * weight;
        weight = (n * 1.6).clamp(0.0, 1.0);
        sum += n * amp;
        norm += amp;
        amp *= 0.5;
        // rotate and scale (no axis-aligned artefacts)
        let (nx, nz) = (1.6 * px - 1.2 * pz, 1.2 * px + 1.6 * pz);
        px = nx + 5.3;
        pz = nz - 1.7;
    }
    // broad massifs and passes between them
    let broad = vnoise(x / 23000.0 + 4.1, z / 23000.0 + 9.4);
    let h = (sum / norm) * (0.35 + 0.65 * broad);
    m * h * PEAK
}

/// Unit surface normal at `x`, `z` (central differences over `step` m).
pub fn normal(x: f64, z: f64, step: f64) -> [f64; 3] {
    let dx = height(x + step, z) - height(x - step, z);
    let dz = height(x, z + step) - height(x, z - step);
    let n = [-dx, 2.0 * step, -dz];
    let l = libm::sqrt(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]);
    [n[0] / l, n[1] / l, n[2] / l]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_at_the_field_mountains_beyond() {
        for &(x, z) in &[(0.0, 0.0), (3000.0, -2000.0), (-4000.0, 2900.0)] {
            assert_eq!(height(x, z), 0.0);
        }
        // a ring far out has real peaks and valleys
        let ring: Vec<f64> = (0..360)
            .map(|i| {
                let a = i as f64 * core::f64::consts::PI / 180.0;
                height(16000.0 * libm::cos(a), 16000.0 * libm::sin(a))
            })
            .collect();
        let max = ring.iter().cloned().fold(0.0, f64::max);
        let min = ring.iter().cloned().fold(f64::MAX, f64::min);
        assert!(max > 700.0 && max <= PEAK, "peaks {max}");
        assert!(min < max * 0.5, "valleys {min} vs {max}");
        // continuous: neighbouring samples are close
        for w in ring.windows(2) {
            assert!((w[0] - w[1]).abs() < 400.0);
        }
        let n = normal(16000.0, 0.0, 10.0);
        assert!(n[1] > 0.0 && (n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0).abs() < 1e-9);
    }
}
