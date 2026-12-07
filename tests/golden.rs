//! Frames rendered by the original C code (see `tools/ref`) must be
//! reproduced bit-for-bit.  The reference build has 64-bit pointers, so these
//! runs use the LP64 scratch-memory layout; everything else is identical to
//! what the shipped port runs.

use flyby2::flyby::{window_size_for_screen, Clock, FlyBy};
use flyby2::impulse::raster::Layout;
use flyby2::present::to_0rgb;

struct StepClock {
    now: i64,
    step: i64,
}

impl Clock for StepClock {
    fn clock_ms(&mut self) -> i64 {
        self.now += self.step;
        self.now
    }
}

fn fnv1a64(bytes: impl Iterator<Item = u8>) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn render(seed: u32, frames: u64, w: usize, h: usize, step: i64) -> u64 {
    let (wx, wy) = window_size_for_screen(w as i32, h as i32);
    let mut fb = FlyBy::new(wx, wy, seed);
    fb.set_layout(Layout::LP64);
    let mut clock = StepClock { now: 0, step };
    for _ in 0..frames {
        fb.frame(&mut clock);
    }
    let mut px = Vec::new();
    let r = &fb.gfx.r;
    to_0rgb(&r.fb, r.win_x as usize, w, h, &mut px);
    fnv1a64(px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]))
}

#[test]
fn matches_original_c_frames() {
    let golden = include_str!("golden_frames.txt");
    let mut checked = 0;
    for line in golden.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let seed: u32 = f[0].parse().unwrap();
        let frames: u64 = f[1].parse().unwrap();
        let (w, h) = f[2].split_once('x').unwrap();
        let step: i64 = f[3].parse().unwrap();
        let want = u64::from_str_radix(f[4], 16).unwrap();
        let got = render(seed, frames, w.parse().unwrap(), h.parse().unwrap(), step);
        assert_eq!(got, want, "frame mismatch for `{line}` (got {got:016x})");
        checked += 1;
    }
    assert!(checked >= 10);
}
