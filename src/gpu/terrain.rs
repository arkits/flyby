//! A mesh of the mountains (`sim::terrain`) around the camera.
//!
//! Nested square rings of grid cells, each ring twice as coarse as the one
//! inside it (100 m cells next to the camera, 3.2 km cells at the horizon):
//! a CPU clipmap.  Each ring is centred on the eye snapped to its own cell
//! pairs, so a ring's hole lines up with the finer ring's edge; the finer
//! ring's edge vertices between two coarse ones take the coarse edge's
//! height, so no cracks open between them.  Cells that are flat ground
//! everywhere are left out: the ground plane (and the airfield's markings)
//! show through there.

use super::scene::{Vertex, MAT_TERRAIN};
use crate::sim::terrain;

/// Cell size of the finest ring (metres).
const CELL: f64 = 100.0;
/// Half-width of every ring in its own cells (even).
const HALF: i64 = 16;
const LEVELS: usize = 6;

/// What the mesh depends on: the snapped eye of the finest ring (the
/// coarser rings snap to multiples of it) and the ground colour.
pub fn key(eye: [f32; 3], ground: [f32; 3]) -> (i64, i64, [u32; 3]) {
    let s = 2.0 * CELL;
    (
        libm::round(eye[0] as f64 / s) as i64,
        libm::round(eye[2] as f64 / s) as i64,
        ground.map(f32::to_bits),
    )
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Grass in the valleys (the ground's own colour, so the plain meets the
/// mountains without a seam), rock on steep or high slopes, snow on top.
fn colour(ground: [f32; 3], h: f64, n: [f64; 3]) -> [f32; 4] {
    let grass = ground.map(|c| c as f64);
    let rock = [0.43, 0.41, 0.38];
    let snow = [0.93, 0.94, 0.97];
    let slope = 1.0 - n[1];
    let rocky = (smoothstep(0.18, 0.42, slope) + smoothstep(500.0, 1300.0, h) * 0.7).min(1.0);
    let mut c = mix(grass, rock, rocky * smoothstep(5.0, 120.0, h));
    let snowy = smoothstep(1450.0, 1850.0, h) * (1.0 - smoothstep(0.35, 0.65, slope));
    c = mix(c, snow, snowy);
    [c[0] as f32, c[1] as f32, c[2] as f32, MAT_TERRAIN]
}

/// The terrain triangles around `eye` (world x, z of the camera).
pub fn build(eye: [f32; 3], ground: [f32; 3]) -> Vec<Vertex> {
    let mut out = Vec::new();
    let mut inner: Option<(i64, i64, i64)> = None; // previous ring: centre (cells of this ring's size... in metres) and half-extent
    for level in 0..LEVELS {
        let cell = CELL * (1u64 << level) as f64;
        let snap = 2.0 * cell;
        // centre in units of `cell` (even)
        let cx = 2 * libm::round(eye[0] as f64 / snap) as i64;
        let cz = 2 * libm::round(eye[2] as f64 / snap) as i64;
        let n = (2 * HALF + 1) as usize;
        // heights on the ring's lattice; edge vertices between two coarser
        // ones follow the coarse edge (no cracks to the next ring)
        let mut hs = vec![0.0f64; n * n];
        for j in 0..n {
            for i in 0..n {
                let (gx, gz) = (cx + i as i64 - HALF, cz + j as i64 - HALF);
                hs[j * n + i] = terrain::height(gx as f64 * cell, gz as f64 * cell);
            }
        }
        let last = n - 1;
        for j in 0..n {
            for i in 0..n {
                let (gx, gz) = (cx + i as i64 - HALF, cz + j as i64 - HALF);
                let edge_x = i == 0 || i == last;
                let edge_z = j == 0 || j == last;
                if edge_x && gz.rem_euclid(2) == 1 {
                    hs[j * n + i] = 0.5 * (hs[(j - 1) * n + i] + hs[(j + 1) * n + i]);
                } else if edge_z && gx.rem_euclid(2) == 1 {
                    hs[j * n + i] = 0.5 * (hs[j * n + i - 1] + hs[j * n + i + 1]);
                }
            }
        }
        let vert = |i: usize, j: usize| -> Vertex {
            let (gx, gz) = (
                (cx + i as i64 - HALF) as f64 * cell,
                (cz + j as i64 - HALF) as f64 * cell,
            );
            let h = hs[j * n + i];
            let nrm = terrain::normal(gx, gz, cell * 0.5);
            Vertex {
                pos: [gx as f32, h as f32, gz as f32],
                normal: nrm.map(|v| v as f32),
                color: colour(ground, h, nrm),
            }
        };
        for j in 0..last {
            for i in 0..last {
                // leave out the cells the finer ring covers
                if let Some((ix, iz, ih)) = inner {
                    let (x0, z0) = (cx + i as i64 - HALF, cz + j as i64 - HALF);
                    if x0 >= ix - ih && x0 < ix + ih && z0 >= iz - ih && z0 < iz + ih {
                        continue;
                    }
                }
                let q = [
                    hs[j * n + i],
                    hs[j * n + i + 1],
                    hs[(j + 1) * n + i],
                    hs[(j + 1) * n + i + 1],
                ];
                if q.iter().all(|&h| h == 0.0) {
                    continue;
                }
                let (a, b, c, d) = (vert(i, j), vert(i + 1, j), vert(i, j + 1), vert(i + 1, j + 1));
                out.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        // this ring, in the next ring's cells (twice the size)
        inner = Some((cx / 2, cz / 2, HALF / 2));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_meet_without_gaps() {
        let eye = [9100.0, 300.0, -4700.0];
        let tris = build(eye, [0.5, 0.55, 0.2]);
        assert!(!tris.is_empty());
        assert_eq!(tris.len() % 3, 0);
        // every vertex lies on the height field, except finer-ring edge
        // vertices pulled onto the coarse edge
        let mut on = 0;
        for v in &tris {
            let h = terrain::height(v.pos[0] as f64, v.pos[2] as f64) as f32;
            if (v.pos[1] - h).abs() < 0.01 {
                on += 1;
            }
        }
        assert!(on as f64 > tris.len() as f64 * 0.95, "{on} of {}", tris.len());
        // cells of a ring do not overlap the finer ring inside it: the
        // total area is that of the outermost ring's square, at most
        let area: f64 = tris
            .chunks(3)
            .map(|t| {
                let (a, b, c) = (t[0].pos, t[1].pos, t[2].pos);
                0.5 * (((b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2])) as f64).abs()
            })
            .sum();
        let side = 2.0 * HALF as f64 * CELL * (1u64 << (LEVELS - 1)) as f64;
        assert!(area <= side * side * 1.0001, "{area} > {}", side * side);
        // nothing at all over the airfield
        assert!(build([0.0, 100.0, 0.0], [0.5, 0.55, 0.2])
            .iter()
            .all(|v| (v.pos[0] as f64).hypot(v.pos[2] as f64) > terrain::FLAT - 4000.0));
    }
}
