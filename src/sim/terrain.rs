//! Mountains around the airfield: a height field shared by the flight model
//! (flying into a slope is a crash) and the GPU renderer, which meshes it
//! around the camera (`gpu::terrain`) and drapes the matching aerial
//! photographs over it.
//!
//! The heights are real: USGS 3DEP elevation of Jackson Hole, Wyoming
//! (`assets/terrain/`), with the origin on the valley floor south-west of
//! the town's airport, +x east and +z north.  The ground is exactly flat
//! (height 0) within [`FLAT`] metres of the field, where the original show
//! and the air shows fly, and follows the real terrain from [`FULL`] on;
//! nothing dips below the valley floor (the ground plane is there).  Integer
//! samples and plain arithmetic only, so every target computes the same
//! heights.

/// Flat ground out to here (metres from the field's origin) ...
pub const FLAT: f64 = 5000.0;
/// ... and the full real relief from here on.
pub const FULL: f64 = 8500.0;
/// Height of the tallest peak above the field (the Grand Teton).
pub const PEAK: f64 = 2300.0;

/// The elevation grid: `DEM_SIZE`² little-endian `u16` decimetres above
/// 1600 m, rows north to south, cells `DEM_CELL` metres, centred on the
/// origin.
static DEM: &[u8] = include_bytes!("../../assets/terrain/jackson_dem.bin");
pub const DEM_SIZE: usize = 1280;
pub const DEM_CELL: f64 = 62.5;
/// Half the side of the elevation grid and the far photograph (metres).
pub const DEM_HALF: f64 = DEM_SIZE as f64 * DEM_CELL * 0.5;
/// Half the side of the near (high-resolution) photograph.
pub const NEAR_HALF: f64 = 8000.0;
/// The valley floor at the origin, in the grid's decimetres.
const FLOOR_DM: f64 = (1937.0 - 1600.0) * 10.0;

fn sample(col: i64, row: i64) -> f64 {
    let n = DEM_SIZE as i64;
    let (c, r) = (col.clamp(0, n - 1) as usize, row.clamp(0, n - 1) as usize);
    let i = 2 * (r * DEM_SIZE + c);
    u16::from_le_bytes([DEM[i], DEM[i + 1]]) as f64
}

/// Real elevation above the field's valley floor (metres, may be negative),
/// bilinear between the grid's cell centres; the edge carries on beyond it.
pub fn elevation(x: f64, z: f64) -> f64 {
    let u = (x + DEM_HALF) / DEM_CELL - 0.5;
    let v = (DEM_HALF - z) / DEM_CELL - 0.5;
    let (fu, fv) = (libm::floor(u), libm::floor(v));
    let (c, r) = (fu as i64, fv as i64);
    let (tu, tv) = (u - fu, v - fv);
    let top = sample(c, r) + (sample(c + 1, r) - sample(c, r)) * tu;
    let bottom = sample(c, r + 1) + (sample(c + 1, r + 1) - sample(c, r + 1)) * tu;
    (top + (bottom - top) * tv - FLOOR_DM) * 0.1
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of the real relief shows at a distance `r` from the field (0..1).
pub fn mask(r: f64) -> f64 {
    smoothstep(FLAT, FULL, r)
}

/// Ground height (metres) at world `x`, `z`.
pub fn height(x: f64, z: f64) -> f64 {
    let m = mask(libm::sqrt(x * x + z * z));
    if m <= 0.0 {
        return 0.0;
    }
    m * elevation(x, z).max(0.0)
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
        for &(x, z) in &[(0.0, 0.0), (3000.0, -2000.0), (-3400.0, 3400.0)] {
            assert_eq!(height(x, z), 0.0);
        }
        // the valley floor at the origin is the grid's zero
        assert!(elevation(0.0, 0.0).abs() < 15.0, "{}", elevation(0.0, 0.0));
        // the Teton Range rises to the west, highest about 2.2 km above the field
        let (mut max, mut at) = (0.0f64, (0.0, 0.0));
        for i in -40..=40 {
            for j in -40..=40 {
                let (x, z) = (i as f64 * 500.0, j as f64 * 500.0);
                let h = height(x, z);
                if h > max {
                    (max, at) = (h, (x, z));
                }
            }
        }
        assert!(max > 1900.0 && max <= PEAK, "peak {max} at {at:?}");
        // (the Grand Teton: 17.5 km north, 3 km west of the field)
        assert!(at.1 > 15000.0 && at.0 < 0.0, "the Grand Teton is north: {at:?}");
        // a ring out in the mountains has peaks and valleys
        let ring: Vec<f64> = (0..360)
            .map(|i| {
                let a = i as f64 * core::f64::consts::PI / 180.0;
                height(16000.0 * libm::cos(a), 16000.0 * libm::sin(a))
            })
            .collect();
        let max = ring.iter().cloned().fold(0.0, f64::max);
        let min = ring.iter().cloned().fold(f64::MAX, f64::min);
        assert!(max > 700.0, "peaks {max}");
        assert!(min < max * 0.5, "valleys {min} vs {max}");
        // continuous: interpolation has no steps between grid cells
        for k in 0..200 {
            let x = -9000.0 + k as f64 * 0.7;
            assert!((height(x, 7000.0) - height(x + 0.7, 7000.0)).abs() < 2.0);
        }
        let n = normal(16000.0, 0.0, 10.0);
        assert!(n[1] > 0.0 && (n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0).abs() < 1e-9);
        // beyond the data the edge carries on
        assert_eq!(elevation(DEM_HALF + 5000.0, 0.0), elevation(DEM_HALF + 9000.0, 0.0));
    }
}
