//! Frames rendered by the original C code (see `tools/ref`) must be
//! reproduced bit-for-bit by the port with its default settings.

use flyby2::flyby::{window_size_for_screen, Clock, FlyBy};
use flyby2::present::to_0rgb;
use flyby2::vfs::Vfs;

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

fn hash_frame(fb: &FlyBy, w: usize, h: usize) -> u64 {
    let mut px = Vec::new();
    let r = &fb.gfx.r;
    to_0rgb(&r.fb, r.win_x as usize, w, h, &mut px);
    fnv1a64(px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]))
}

fn screensaver(seed: u32, frames: u64, w: usize, h: usize, step: i64) -> u64 {
    let (wx, wy) = window_size_for_screen(w as i32, h as i32);
    let mut fb = FlyBy::new(wx, wy, seed);
    let mut clock = StepClock { now: 0, step };
    for _ in 0..frames {
        fb.frame(&mut clock);
    }
    hash_frame(&fb, w, h)
}

#[allow(clippy::too_many_arguments)]
fn standalone(seed: u32, frames: u64, w: usize, h: usize, step: i64, smoke: &str, keys: &str, ts: &str) -> u64 {
    let (fb, _) = run_standalone(seed, frames, w, h, step, smoke, keys, ts);
    hash_frame(&fb, w, h)
}

/// The last TIFF the T key rendered.
fn standalone_tiff(seed: u32, frames: u64, w: usize, h: usize, step: i64, smoke: &str, keys: &str) -> u64 {
    let (_, mut rendered) = run_standalone(seed, frames, w, h, step, smoke, keys, "-");
    let (_, data) = rendered.pop().expect("a TIFF render");
    fnv1a64(data.into_iter())
}

#[allow(clippy::too_many_arguments)]
fn run_standalone(
    seed: u32,
    frames: u64,
    w: usize,
    h: usize,
    step: i64,
    smoke: &str,
    keys: &str,
    ts: &str,
) -> (FlyBy, Vec<(String, Vec<u8>)>) {
    let mut vfs = Vfs::standalone();
    let inf = vfs.read("flyby.inf").unwrap().to_string();
    let inf = match smoke {
        "RIBBONSMOKE" => inf,
        "DEFAULT" => inf
            .lines()
            .filter(|l| !l.contains("SMOKE"))
            .map(|l| format!("{l}\n"))
            .collect(),
        other => inf.replace("RIBBONSMOKE", other),
    };
    vfs.insert("FLYBY.INF", &inf);
    let ts = if ts == "-" { None } else { Some(ts) };
    let keys: Vec<(u64, u32)> = if keys == "-" {
        Vec::new()
    } else {
        keys.split(',')
            .map(|k| {
                let (f, v) = k.split_once(':').unwrap();
                (f.parse().unwrap(), v.parse().unwrap())
            })
            .collect()
    };
    let mut fb = FlyBy::new_standalone(w as i32, h as i32, seed, ts, &vfs);
    fb.save_dialog_answer = Some("flyby.tif".to_string());
    let mut rendered = Vec::new();
    let mut clock = StepClock { now: 0, step };
    for i in 0..frames {
        if fb.exited() {
            break;
        }
        for &(f, v) in &keys {
            if f == i {
                fb.key_down(v);
            }
        }
        fb.frame(&mut clock);
        rendered.extend(fb.take_rendered());
    }
    (fb, rendered)
}

#[test]
fn matches_original_c_frames() {
    let golden = include_str!("golden_frames.txt");
    let (mut ss, mut app) = (0, 0);
    for line in golden.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let seed: u32 = f[1].parse().unwrap();
        let frames: u64 = f[2].parse().unwrap();
        let (w, h) = f[3].split_once('x').unwrap();
        let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
        let step: i64 = f[4].parse().unwrap();
        let (got, want) = match f[0] {
            "ss" => {
                ss += 1;
                (screensaver(seed, frames, w, h, step), f[5])
            }
            "app" => {
                app += 1;
                (standalone(seed, frames, w, h, step, f[5], f[6], f[7]), f[8])
            }
            "tif" => {
                app += 1;
                (standalone_tiff(seed, frames, w, h, step, f[5], f[6]), f[7])
            }
            other => panic!("unknown program {other}"),
        };
        let want = u64::from_str_radix(want, 16).unwrap();
        assert_eq!(got, want, "frame mismatch for `{line}` (got {got:016x})");
    }
    assert!(ss >= 10 && app >= 10);
}
