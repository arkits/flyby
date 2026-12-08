//! Command-line arguments, clocks and frame dumps.

use super::*;

pub(crate) struct SysClock(pub(crate) Instant);

impl Clock for SysClock {
    fn clock_ms(&mut self) -> i64 {
        self.0.elapsed().as_millis() as i64
    }
}

/// A clock that advances a fixed number of milliseconds per call, for
/// deterministic captures.
pub(crate) struct StepClock {
    pub(crate) now: i64,
    pub(crate) step: i64,
}

impl Clock for StepClock {
    fn clock_ms(&mut self) -> i64 {
        self.now += self.step;
        self.now
    }
}

#[derive(Clone)]
pub(crate) struct Args {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) seed: u32,
    pub(crate) frames: Option<u64>,
    pub(crate) dump: Option<String>,
    pub(crate) step_ms: i64,
    pub(crate) x86: bool,
    pub(crate) program: Program,
    pub(crate) opengl: bool,
    pub(crate) seed_given: bool,
    pub(crate) timescale: Option<String>,
    pub(crate) smoke: Option<i32>,
    pub(crate) data_dir: Option<String>,
    pub(crate) tiff: Option<String>,
    pub(crate) exec: Vec<String>,
    pub(crate) no_menu: bool,
    pub(crate) no_config: bool,
    pub(crate) shot: bool,
    pub(crate) gpu: bool,
    /// Fullscreen on every monitor, any input exits (`--screensaver`,
    /// or `/s` when run as a Windows `.scr`).
    pub(crate) screensaver: bool,
    /// Scripted key presses for captures: (frames drawn before, VK).
    pub(crate) keys: Vec<(u64, u32)>,
    /// `--bench SECS`: run the window uncapped (no vsync) for SECS
    /// seconds, then print frame-time statistics and exit.
    pub(crate) bench: Option<f64>,
}

pub(crate) fn parse_args() -> Args {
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
        program: Program::ScreenSaver,
        opengl: false,
        seed_given: false,
        timescale: None,
        smoke: None,
        data_dir: None,
        tiff: None,
        exec: Vec::new(),
        no_menu: false,
        no_config: false,
        shot: false,
        gpu: false,
        screensaver: false,
        keys: Vec::new(),
        bench: None,
    };
    let mut argv: Vec<String> = std::env::args().skip(1).collect();
    // Windows screensaver arguments (the binary renamed to `.scr`):
    // `/s` run, `/c[:hwnd]` settings, `/p <hwnd>` preview (not supported:
    // exit so the control panel shows nothing).
    if let Some(first) = argv.first() {
        let f = first.to_ascii_lowercase();
        let kind = f
            .strip_prefix('/')
            .or_else(|| f.strip_prefix('-').filter(|r| !r.starts_with('-')));
        if let Some(k) = kind.and_then(|k| k.chars().next()) {
            if kind.unwrap().len() == 1 || kind.unwrap()[1..].starts_with(':') {
                match k {
                    's' => {
                        a.screensaver = true;
                        argv.remove(0);
                    }
                    'c' => {
                        a.exec.push("options".to_string());
                        argv.remove(0);
                    }
                    'p' => std::process::exit(0),
                    _ => {}
                }
            }
        }
    }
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
                a.seed_given = true;
                i += 1;
            }
            "--app" => {
                a.program = match v.as_str() {
                    "standalone" => Program::Standalone,
                    "standalone-gl" => {
                        a.opengl = true;
                        Program::Standalone
                    }
                    "screensaver" => Program::ScreenSaver,
                    _ => {
                        eprintln!("--app must be screensaver, standalone or standalone-gl");
                        std::process::exit(2);
                    }
                };
                i += 1;
            }
            "--tiff" => {
                a.tiff = Some(v);
                i += 1;
            }
            "--exec" => {
                a.exec.push(v);
                i += 1;
            }
            "--no-menu" => a.no_menu = true,
            "--enhanced" => a.exec.insert(0, "enhanced 1".to_string()),
            "--no-config" => a.no_config = true,
            "--shot" => a.shot = true,
            "--gpu" => a.gpu = true,
            "--screensaver" => a.screensaver = true,
            "--data" => {
                a.data_dir = Some(v);
                i += 1;
            }
            "--smoke" => {
                a.smoke = Some(match v.as_str() {
                    "ribbon" => 1,
                    "wire" => 2,
                    "trail" => 4,
                    "solid" => 8,
                    _ => {
                        eprintln!("--smoke must be ribbon, solid, wire or trail");
                        std::process::exit(2);
                    }
                });
                i += 1;
            }
            "--timescale" => {
                a.timescale = Some(v);
                i += 1;
            }
            "--keys" => {
                for item in v.split(',').filter(|x| !x.is_empty()) {
                    if let Some((f, k)) = item.split_once(':') {
                        a.keys.push((f.parse().unwrap_or(0), k.parse().unwrap_or(0)));
                    }
                }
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
            "--bench" => {
                a.bench = v.parse().ok();
                i += 1;
            }
            "--layout" => {
                a.x86 = v == "x86";
                i += 1;
            }
            "-h" | "--help" => {
                println!(
                    "flyby2 [--size WxH] [--seed N|time] [--smoke ribbon|solid|wire|trail] [--timescale X] [--tiff NAME]\n       \
                     [--exec \"cmd; cmd\"] [--no-menu] [--no-config]\n       \
                     [--frames N --dump out.ppm [--step-ms MS] [--keys F:VK,...] [--shot]]\n\
                     Keys: Esc menu, ` console, T renders the scene to a TIFF (see Options > Keyboard)."
                );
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

pub(crate) fn write_ppm(path: &str, w: usize, h: usize, px: &[u32]) -> std::io::Result<()> {
    let mut data = format!("P6\n{w} {h}\n255\n").into_bytes();
    for &p in px {
        data.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
    }
    std::fs::write(path, data)
}
