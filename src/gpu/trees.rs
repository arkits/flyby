//! Trees standing on the aerial photographs' forests.
//!
//! When the photographs arrive their tree-coloured texels (dark green, not
//! water or rock shadow) become bitmaps.  Around the camera the ground is
//! split into chunks; each chunk scatters candidate trees on a jittered
//! grid (finer near the camera) and keeps those that land on forest.  The
//! GPU draws each as a camera-facing card shaped and lit in `fs_tree`,
//! coloured from the photograph under it.
//!
//! No pop-in: every tree has a fixed random `rank`, and the distant (coarse)
//! chunks hold exactly the near chunks' trees of rank below `COARSE`, so a
//! chunk changing its level of detail changes nothing on screen.  The
//! shader thins the forest by distance from the eye (`tree_density` in
//! `scene.wgsl`, which must stay at or below `COARSE` wherever a coarse
//! chunk can be, and reach 0 inside `RADIUS`), fading each tree in or out
//! as the density passes its rank.

use std::collections::HashMap;

/// One tree: where its foot is and how tall it is.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Tree {
    pub pos: [f32; 3],
    pub height: f32,
    /// 0..1: the tree is drawn where the forest's density exceeds this.
    pub rank: f32,
}

/// Forest bitmap of one photograph (north-up square, `half` metres either
/// side of the origin).
struct Map {
    side: usize,
    half: f64,
    bits: Vec<u64>,
}

impl Map {
    fn from_rgba(rgba: &[u8], side: usize, half: f64) -> Map {
        let mut bits = vec![0u64; (side * side).div_ceil(64)];
        for (i, p) in rgba.chunks_exact(4).enumerate() {
            let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
            let lum = 0.3 * r + 0.59 * g + 0.11 * b;
            if (28.0..82.0).contains(&lum) && g >= r * 0.98 && g >= b * 0.95 && g > b + 2.0 {
                bits[i / 64] |= 1 << (i % 64);
            }
        }
        Map { side, half, bits }
    }

    /// Forest at world (x, z)?  None outside the photograph.
    fn at(&self, x: f64, z: f64) -> Option<bool> {
        let k = self.side as f64 / (2.0 * self.half);
        let (u, v) = ((x + self.half) * k, (self.half - z) * k);
        if u < 0.0 || v < 0.0 || u >= self.side as f64 || v >= self.side as f64 {
            return None;
        }
        let i = v as usize * self.side + u as usize;
        Some(self.bits[i / 64] >> (i % 64) & 1 == 1)
    }
}

const CHUNK: f64 = 250.0;
/// Chunks within this of the camera have trees (metres).
const RADIUS: f64 = 2600.0;
/// Chunks whose centre is within this hold every tree; farther ones only
/// those ranked below `COARSE` (so a coarse tree is at least
/// NEAR - CHUNK/sqrt 2 = 923 m away, where the shader's density is
/// already down to `COARSE`).
const NEAR: f64 = 1100.0;
/// The share of the trees kept far away.
const COARSE: f64 = 0.25;
/// Spacing of the tree grid (metres).
const STEP: f64 = 7.0;
// a coarse tree is never nearer than the shader's thinning to COARSE
const _: () = assert!(NEAR - CHUNK * std::f64::consts::FRAC_1_SQRT_2 >= 900.0);

fn hash(x: i64, z: i64, salt: u32) -> f64 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= salt as u64;
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

pub struct Forest {
    maps: Vec<Map>,
    chunks: HashMap<(i64, i64, bool), Vec<Tree>>,
    /// The chunks in `trees` and the instance list built from them, for
    /// the terrain mesh `mesh`.
    shown: Vec<(i64, i64, bool)>,
    mesh: (i64, i64),
    pub trees: Vec<Tree>,
}

impl Forest {
    /// From the close (±`close_half`) and near photographs, finest first.
    pub fn new(photos: &[(&[u8], usize, f64)]) -> Forest {
        Forest {
            maps: photos
                .iter()
                .map(|(px, side, half)| Map::from_rgba(px, *side, *half))
                .collect(),
            chunks: HashMap::new(),
            shown: Vec::new(),
            mesh: (i64::MIN, 0),
            trees: Vec::new(),
        }
    }

    fn forest(&self, x: f64, z: f64) -> bool {
        for m in &self.maps {
            // (not right at a photograph's edge, where it blends out)
            if x.abs() < m.half * 0.95 && z.abs() < m.half * 0.95 {
                return m.at(x, z).unwrap_or(false);
            }
        }
        false
    }

    fn plant(&self, cx: i64, cz: i64, fine: bool) -> Vec<Tree> {
        let step = STEP;
        let n = (CHUNK / step) as i64;
        let mut out = Vec::new();
        for j in 0..n {
            for i in 0..n {
                let gx = cx * n + i;
                let gz = cz * n + j;
                let x = (gx as f64 + hash(gx, gz, 1)) * step;
                let z = (gz as f64 + hash(gx, gz, 2)) * step;
                let rank = hash(gx, gz, 5);
                if !fine && rank >= COARSE {
                    continue;
                }
                // the airfield is kept clear
                if (x + 60.0).abs() < 560.0 && z.abs() < 1850.0 {
                    continue;
                }
                if !self.forest(x, z) {
                    continue;
                }
                let h = 9.0 + 14.0 * hash(gx, gz, 3) * hash(gx, gz, 4).sqrt();
                out.push(Tree {
                    // (the height is the drawn mesh's, set per view)
                    pos: [x as f32, 0.0, z as f32],
                    height: h as f32,
                    rank: rank as f32,
                });
            }
        }
        out
    }

    /// Update the trees around `eye`; true if `trees` changed.  At most
    /// `budget` new chunks are planted per call so moving fast never stalls
    /// a frame.
    pub fn update(&mut self, eye: [f32; 3], budget: usize) -> bool {
        let snap = super::terrain::key(eye, [0.0; 3]);
        let mesh = (snap.0, snap.1);
        let (ex, ez) = (eye[0] as f64, eye[2] as f64);
        // nothing to see from far above (the photograph shows the forest)
        let alt = eye[1] as f64 - crate::sim::terrain::height(ex, ez);
        let radius = if alt > 3500.0 { 0.0 } else { RADIUS };
        let r = (radius / CHUNK).ceil() as i64;
        let (ccx, ccz) = ((ex / CHUNK).floor() as i64, (ez / CHUNK).floor() as i64);
        let mut want = Vec::new();
        let mut planted = 0;
        // the first view is planted whole
        let budget = if self.shown.is_empty() { usize::MAX } else { budget };
        for cz in ccz - r..=ccz + r {
            for cx in ccx - r..=ccx + r {
                let (mx, mz) = ((cx as f64 + 0.5) * CHUNK - ex, (cz as f64 + 0.5) * CHUNK - ez);
                let d = (mx * mx + mz * mz).sqrt();
                if d > radius {
                    continue;
                }
                let key = (cx, cz, d < NEAR);
                if !self.chunks.contains_key(&key) {
                    if planted >= budget {
                        // keep the other level of detail until this one exists
                        let other = (cx, cz, !key.2);
                        if self.chunks.contains_key(&other) {
                            want.push(other);
                        }
                        continue;
                    }
                    let t = self.plant(cx, cz, key.2);
                    self.chunks.insert(key, t);
                    planted += 1;
                }
                want.push(key);
            }
        }
        // forget chunks far behind
        let keep = (r + 4) as f64 * CHUNK;
        self.chunks.retain(|(cx, cz, _), _| {
            let (mx, mz) = ((*cx as f64 + 0.5) * CHUNK - ex, (*cz as f64 + 0.5) * CHUNK - ez);
            mx.abs() < keep && mz.abs() < keep
        });
        if want == self.shown && mesh == self.mesh {
            return false;
        }
        self.trees.clear();
        for k in &want {
            self.trees.extend_from_slice(&self.chunks[k]);
        }
        // stand them on the mesh as drawn (sunk a little: slopes)
        for t in &mut self.trees {
            t.pos[1] = super::terrain::mesh_height(eye, t.pos[0] as f64, t.pos[2] as f64) as f32 - 0.6;
        }
        self.shown = want;
        self.mesh = mesh;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trees_grow_only_on_forest() {
        // a 64 px photograph, ±3200 m: forest in its west half
        let side = 64;
        let mut px = vec![0u8; side * side * 4];
        for (i, p) in px.chunks_exact_mut(4).enumerate() {
            let west = i % side < side / 2;
            p.copy_from_slice(&if west { [50, 70, 55, 255] } else { [170, 160, 140, 255] });
        }
        let mut f = Forest::new(&[(&px, side, 3200.0)]);
        // camera on the ground past the airfield's south end
        assert!(f.update([0.0, 50.0, -2400.0], 10_000));
        assert!(!f.trees.is_empty());
        assert!(f.trees.iter().all(|t| t.pos[0] < 0.0), "only the forest half");
        assert!(f
            .trees
            .iter()
            .all(|t| !((t.pos[0] + 60.0).abs() < 560.0 && t.pos[2].abs() < 1850.0)));
        // unchanged view: nothing to rebuild
        assert!(!f.update([0.0, 50.0, -2400.0], 10_000));
        // far above, none
        f.update([0.0, 9000.0, -2400.0], 10_000);
        assert!(f.trees.is_empty());
    }

    #[test]
    fn coarse_chunks_are_the_fine_ones_thinned() {
        let side = 64;
        let px = [50u8, 70, 55, 255].repeat(side * side); // all forest
        let f = Forest::new(&[(&px, side, 6400.0)]);
        let fine = f.plant(9, -12, true);
        let coarse = f.plant(9, -12, false);
        assert!(!coarse.is_empty() && coarse.len() < fine.len() / 3);
        let kept: Vec<&Tree> = fine.iter().filter(|t| (t.rank as f64) < COARSE).collect();
        assert_eq!(coarse.len(), kept.len());
        assert!(coarse.iter().zip(kept).all(|(a, b)| a == b));
    }
}
