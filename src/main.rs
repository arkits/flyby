//! Native desktop entry point (macOS, Linux, Windows) using `minifb`.
//!
//! Usage: `flyby2 [--size WxH] [--seed N|time] [--frames N --dump out.ppm]`
//!
//! As a screensaver would, the window closes on any key press.  The default
//! seed is 1, which is what the shipped screensaver effectively uses.

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    native::run();
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    use flyby2::flyby::{window_size_for_screen, Clock, FlyBy};
    use flyby2::present::to_0rgb;
    use minifb::{Key, Window, WindowOptions};

    struct SysClock(Instant);

    impl Clock for SysClock {
        fn clock_ms(&mut self) -> i64 {
            self.0.elapsed().as_millis() as i64
        }
    }

    /// A clock that advances a fixed number of milliseconds per call, for
    /// deterministic captures.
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

    struct Args {
        width: usize,
        height: usize,
        seed: u32,
        frames: Option<u64>,
        dump: Option<String>,
        step_ms: i64,
        x86: bool,
    }

    fn parse_args() -> Args {
        let mut a = Args {
            width: 640,
            height: 480,
            // The shipped x64 UCRT build keeps rand() state per thread: srand()
            // runs on the GUI thread, rand() on the worker thread, whose state
            // starts at 1.  `--seed time` gives srand((long)time(NULL)).
            seed: 1,
            frames: None,
            dump: None,
            step_ms: 16,
            x86: false,
        };
        let argv: Vec<String> = std::env::args().skip(1).collect();
        let mut i = 0;
        while i < argv.len() {
            let v = argv.get(i + 1).cloned().unwrap_or_default();
            match argv[i].as_str() {
                "--size" => {
                    if let Some((w, h)) = v.split_once('x') {
                        a.width = w.parse().unwrap_or(640);
                        a.height = h.parse().unwrap_or(480);
                    }
                    i += 1;
                }
                "--seed" => {
                    a.seed = if v == "time" {
                        SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_secs() as u32)
                            .unwrap_or(1)
                    } else {
                        v.parse().unwrap_or(1)
                    };
                    i += 1;
                }
                "--frames" => {
                    a.frames = v.parse().ok();
                    i += 1;
                }
                "--dump" => {
                    a.dump = Some(v);
                    i += 1;
                }
                "--step-ms" => {
                    a.step_ms = v.parse().unwrap_or(16);
                    i += 1;
                }
                "--layout" => {
                    a.x86 = v == "x86";
                    i += 1;
                }
                "-h" | "--help" => {
                    println!("flyby2 [--size WxH] [--seed N|time] [--frames N --dump out.ppm [--step-ms MS]]");
                    std::process::exit(0);
                }
                other => {
                    eprintln!("unknown argument: {other}");
                    std::process::exit(2);
                }
            }
            i += 1;
        }
        a
    }

    fn write_ppm(path: &str, w: usize, h: usize, px: &[u32]) -> std::io::Result<()> {
        let mut data = format!("P6\n{w} {h}\n255\n").into_bytes();
        for &p in px {
            data.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
        }
        std::fs::write(path, data)
    }

    pub fn run() {
        let args = parse_args();
        let (wx, wy) = window_size_for_screen(args.width as i32, args.height as i32);
        let mut fb = FlyBy::new(wx, wy, args.seed);
        if args.x86 {
            fb.set_layout(flyby2::impulse::raster::Layout::MSVC_X86);
        }
        let mut buf: Vec<u32> = Vec::new();

        // Headless deterministic capture: N frames with a fixed clock step.
        if let (Some(n), Some(path)) = (args.frames, args.dump.as_ref()) {
            let mut clock = StepClock {
                now: 0,
                step: args.step_ms,
            };
            for _ in 0..n {
                fb.frame(&mut clock);
            }
            let r = &fb.gfx.r;
            to_0rgb(&r.fb, r.win_x as usize, args.width, args.height, &mut buf);
            write_ppm(path, args.width, args.height, &buf).expect("write ppm");
            println!(
                "wrote {path}: {} frames, aircraft #{} maneuver #{}, scratch allocation failures {}",
                fb.frames,
                fb.current_aircraft(),
                fb.current_maneuver(),
                fb.gfx.r.tmp.failures
            );
            return;
        }

        let mut window = Window::new(
            "FLYBY",
            args.width,
            args.height,
            WindowOptions {
                resize: true,
                ..WindowOptions::default()
            },
        )
        .expect("open window");
        window.set_target_fps(0);

        let mut clock = SysClock(Instant::now());
        let (mut cur_w, mut cur_h) = (args.width, args.height);
        while window.is_open() && window.get_keys().is_empty() && !window.is_key_down(Key::Escape) {
            let (w, h) = window.get_size();
            if (w, h) != (cur_w, cur_h) && w > 0 && h > 0 {
                cur_w = w;
                cur_h = h;
                let (wx, wy) = window_size_for_screen(w as i32, h as i32);
                fb.resize(wx, wy);
            }
            fb.frame(&mut clock);
            let r = &fb.gfx.r;
            let vw = cur_w.min(r.win_x as usize);
            let vh = cur_h.min(r.win_y as usize);
            to_0rgb(&r.fb, r.win_x as usize, vw, vh, &mut buf);
            if window.update_with_buffer(&buf, vw, vh).is_err() {
                break;
            }
        }
    }
}
