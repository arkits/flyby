//! Native desktop entry point (macOS, Linux, Windows) using `minifb`.
//!
//! Usage:
//!
//! ```text
//! flyby2 [--size WxH] [--seed N|time] [--smoke ribbon|solid|wire|trail] [--timescale X]
//!        [--tiff NAME] [--exec "cmd; cmd"] [--no-menu] [--no-config]
//!        [--frames N --dump out.ppm [--step-ms MS] [--keys F:VK,...] [--shot]]
//! ```
//!
//! The app is the screensaver (`flyby2_s.scr`) run inside the engine shell
//! (`src/engine`): a main menu, an options dialog, a developer console and
//! FPS / performance / telemetry overlays.  Esc opens the menu, ` the
//! console; T renders the scene to a TIFF (`flyby000.tif`, `flyby001.tif`,
//! ... or `--tiff NAME`).  Settings are saved as console commands in
//! `~/.config/flyby2/config.cfg` (`%APPDATA%\flyby2\config.cfg` on Windows).
//! The default seed is 1, which is what the shipped screensaver effectively
//! uses.
//!
//! `--dump` writes the original renderer's frame (no engine overlays);
//! with `--shot` it writes the presented engine frame instead.
//!
//! Validation only (used by `tools/ref`): `--app standalone|standalone-gl`
//! runs the ported `FLYBY2.exe`/`FLYBY2GL.exe` program flow, with `--data DIR`
//! and `--layout x86`.

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    native::run();
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    use std::cell::RefCell;
    use std::rc::Rc;

    use flyby2::engine::{Engine, Input};
    use flyby2::flyby::{window_size_for_screen, Clock, FlyBy, Program};
    use flyby2::present::to_0rgb;
    use flyby2::vfs::Vfs;
    use minifb::{InputCallback, Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};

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
        program: Program,
        opengl: bool,
        seed_given: bool,
        timescale: Option<String>,
        smoke: Option<i32>,
        data_dir: Option<String>,
        tiff: Option<String>,
        exec: Vec<String>,
        no_menu: bool,
        no_config: bool,
        shot: bool,
        /// Scripted key presses for captures: (frames drawn before, VK).
        keys: Vec<(u64, u32)>,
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
            keys: Vec::new(),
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

    fn write_ppm(path: &str, w: usize, h: usize, px: &[u32]) -> std::io::Result<()> {
        let mut data = format!("P6\n{w} {h}\n255\n").into_bytes();
        for &p in px {
            data.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
        }
        std::fs::write(path, data)
    }

    /// Windows virtual-key code for a key, as delivered in `WM_KEYDOWN`.
    fn vk(k: Key) -> Option<u32> {
        use Key::*;
        let v = match k {
            A | B | C | D | E | F | G | H | I | J | K | L | M | N | O | P | Q | R | S | T | U | V | W | X | Y | Z => {
                b'A' as u32 + (k as u32 - A as u32)
            }
            Key0 | Key1 | Key2 | Key3 | Key4 | Key5 | Key6 | Key7 | Key8 | Key9 => {
                b'0' as u32 + (k as u32 - Key0 as u32)
            }
            F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12 => 0x70 + (k as u32 - F1 as u32),
            NumPad0 | NumPad1 | NumPad2 | NumPad3 | NumPad4 | NumPad5 | NumPad6 | NumPad7 | NumPad8 | NumPad9 => {
                0x60 + (k as u32 - NumPad0 as u32)
            }
            Space => 0x20,
            Backquote => 0xC0,
            Minus => 0xBD,
            Equal => 0xBB,
            LeftBracket => 0xDB,
            RightBracket => 0xDD,
            Backslash => 0xDC,
            Semicolon => 0xBA,
            Apostrophe => 0xDE,
            Comma => 0xBC,
            Period => 0xBE,
            Slash => 0xBF,
            Pause => 0x13,
            Escape => 0x1B,
            Tab => 0x09,
            LeftCtrl | RightCtrl => 0x11,
            LeftShift | RightShift => 0x10,
            LeftAlt | RightAlt => 0x12,
            Backspace => 0x08,
            Enter | NumPadEnter => 0x0D,
            Home => 0x24,
            End => 0x23,
            Delete => 0x2E,
            Insert => 0x2D,
            PageUp => 0x21,
            PageDown => 0x22,
            Up => 0x26,
            Down => 0x28,
            Left => 0x25,
            Right => 0x27,
            NumPadAsterisk => 0x6A,
            NumPadSlash => 0x6F,
            NumPadPlus => 0x6B,
            NumPadMinus => 0x6D,
            NumPadDot => 0x6E,
            _ => return None,
        };
        Some(v)
    }

    struct TextIn(Rc<RefCell<String>>);

    impl InputCallback for TextIn {
        fn add_char(&mut self, c: u32) {
            if let Some(ch) = char::from_u32(c) {
                self.0.borrow_mut().push(ch);
            }
        }
    }

    fn config_path() -> Option<std::path::PathBuf> {
        let base = if cfg!(windows) {
            std::env::var_os("APPDATA").map(std::path::PathBuf::from)
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(std::path::PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        };
        base.map(|b| b.join("flyby2").join("config.cfg"))
    }

    fn save_config(text: &str) {
        if let Some(p) = config_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(&p, text) {
                eprintln!("FLYBY: cannot write {}: {e}", p.display());
            }
        }
    }

    /// The app: the screensaver inside the engine shell.
    fn run_engine(args: Args) {
        let headless = args.dump.is_some();
        // Headless shots use a virtual clock advanced once per frame.
        let virt = Rc::new(std::cell::Cell::new(0.0f64));
        let now: Box<dyn FnMut() -> f64> = if headless {
            let v = virt.clone();
            Box::new(move || v.get())
        } else {
            let start = Instant::now();
            Box::new(move || start.elapsed().as_secs_f64() * 1000.0)
        };
        let mut engine = Engine::new(args.width, args.height, args.seed, now);
        if !args.no_config && !headless {
            if let Some(text) = config_path().and_then(|p| std::fs::read_to_string(p).ok()) {
                engine.exec(&text);
            }
        }
        if let Some(t) = args.smoke {
            let name = match t {
                2 => "wire",
                4 => "trail",
                8 => "solid",
                _ => "ribbon",
            };
            engine.exec(&format!("smoke_style {name}"));
        }
        if let Some(x) = &args.timescale {
            engine.set_legacy_timescale(flyby2::impulse::text::atof(x));
        }
        engine.set_menu(!args.no_menu && !headless);
        for e in &args.exec {
            engine.exec(e);
        }
        engine.take_config();

        let mut tiff_counter = 0u32;
        engine.fb.save_dialog_answer = args.tiff.clone().or_else(|| Some("flyby000.tif".to_string()));
        let mut save_rendered = |engine: &mut Engine| {
            for (name, data) in engine.take_rendered() {
                match std::fs::write(&name, &data) {
                    Ok(()) => eprintln!("FLYBY: rendered {name}"),
                    Err(e) => eprintln!("FLYBY: cannot write {name}: {e}"),
                }
                if args.tiff.is_none() {
                    tiff_counter += 1;
                    engine.fb.save_dialog_answer = Some(format!("flyby{tiff_counter:03}.tif"));
                }
            }
        };

        if let (Some(n), Some(path)) = (args.frames, args.dump.as_ref()) {
            for i in 0..n {
                virt.set(virt.get() + args.step_ms as f64);
                let mut inp = Input::default();
                for &(f, k) in &args.keys {
                    if f == i {
                        inp.keys.push(k);
                    }
                }
                engine.frame(&inp);
                save_rendered(&mut engine);
            }
            let (w, h) = engine.size();
            write_ppm(path, w, h, engine.pixels()).expect("write ppm");
            println!("wrote {path}: {} frames (engine shot)", engine.fb.frames);
            return;
        }

        let mut window = Window::new(
            "FLYBY2",
            args.width,
            args.height,
            WindowOptions {
                resize: true,
                ..WindowOptions::default()
            },
        )
        .expect("open window");
        window.set_target_fps(0);
        let text = Rc::new(RefCell::new(String::new()));
        window.set_input_callback(Box::new(TextIn(text.clone())));

        let mut prev_down = false;
        let mut pointer = (0.0, 0.0);
        let mut cursor_shown = true;
        while window.is_open() && !engine.quit_requested() {
            let frame_start = Instant::now();
            let (w, h) = window.get_size();
            if (w, h) != engine.size() && w > 0 && h > 0 {
                engine.resize(w, h);
            }
            let mut inp = Input::default();
            for k in window.get_keys_pressed(KeyRepeat::Yes) {
                if let Some(v) = vk(k) {
                    inp.keys.push(v);
                }
            }
            if let Some(p) = window.get_mouse_pos(MouseMode::Clamp) {
                pointer = p;
            }
            inp.pointer = pointer;
            inp.down = window.get_mouse_down(MouseButton::Left);
            inp.pressed = inp.down && !prev_down;
            inp.released = !inp.down && prev_down;
            prev_down = inp.down;
            if let Some((_, dy)) = window.get_scroll_wheel() {
                if dy != 0.0 {
                    inp.wheel = -dy.signum() * (dy.abs() / 3.0).clamp(1.0, 4.0);
                }
            }
            inp.text = std::mem::take(&mut *text.borrow_mut());

            engine.frame(&inp);
            save_rendered(&mut engine);
            if let Some(cfg) = engine.take_config() {
                if !args.no_config {
                    save_config(&cfg);
                }
            }
            let (fw, fh) = engine.size();
            if window.update_with_buffer(engine.pixels(), fw, fh).is_err() {
                break;
            }
            let want = engine.wants_cursor();
            if want != cursor_shown {
                window.set_cursor_visibility(want);
                cursor_shown = want;
            }
            let cap = engine.fps_max();
            if cap > 0 {
                let target = std::time::Duration::from_secs_f64(1.0 / cap as f64);
                let spent = frame_start.elapsed();
                if spent < target {
                    std::thread::sleep(target - spent);
                }
            }
        }
    }

    pub fn run() {
        let args = parse_args();
        // The original renderer's frames (parity tooling) and the standalone
        // programs run without the engine shell.
        if args.program == Program::ScreenSaver && (args.dump.is_none() || args.shot) {
            run_engine(args);
            return;
        }
        let standalone = args.program == Program::Standalone;
        // The screensaver's buffer is one pixel larger than the screen; the
        // standalone app's DIB is exactly the client area.
        let surface = |w: usize, h: usize| {
            if standalone {
                (w as i32, h as i32)
            } else {
                window_size_for_screen(w as i32, h as i32)
            }
        };
        let (wx, wy) = surface(args.width, args.height);
        let mut fb = if standalone {
            // srand((long)time(NULL)) on the same thread as rand().
            let seed = if args.seed_given {
                args.seed
            } else {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs() as u32)
                    .unwrap_or(1)
            };
            // FLYBY2.exe reads flyby.inf and the data from its directory;
            // --data DIR overlays a real directory on the shipped files.
            let mut vfs = Vfs::standalone();
            if let Some(dir) = &args.data_dir {
                for entry in std::fs::read_dir(dir).expect("read --data directory").flatten() {
                    if let (Some(name), Ok(text)) = (
                        entry.file_name().to_str().map(str::to_string),
                        std::fs::read_to_string(entry.path()),
                    ) {
                        vfs.insert(&name, &text);
                    }
                }
            }
            let mut fb = FlyBy::new_standalone(wx, wy, seed, args.timescale.as_deref(), &vfs);
            if args.opengl {
                fb.use_opengl();
            }
            fb
        } else {
            let mut fb = FlyBy::new(wx, wy, args.seed);
            if let Some(t) = args.smoke {
                fb.set_smoke_type(t);
            }
            if let Some(x) = &args.timescale {
                fb.set_time_scale(flyby2::impulse::text::atof(x));
            }
            fb
        };
        for m in fb.take_messages() {
            eprintln!("FLYBY: {m}");
        }
        // The T key's save dialog: --tiff NAME, or numbered files in the
        // current directory when running interactively.
        let mut tiff_counter = 0u32;
        fb.save_dialog_answer = args.tiff.clone().or_else(|| Some("flyby000.tif".to_string()));
        let mut save_rendered = |fb: &mut FlyBy| {
            for (name, data) in fb.take_rendered() {
                match std::fs::write(&name, &data) {
                    Ok(()) => eprintln!("FLYBY: rendered {name}"),
                    Err(e) => eprintln!("FLYBY: cannot write {name}: {e}"),
                }
                if args.tiff.is_none() {
                    tiff_counter += 1;
                    fb.save_dialog_answer = Some(format!("flyby{tiff_counter:03}.tif"));
                }
            }
        };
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
            for i in 0..n {
                if fb.exited() {
                    break;
                }
                for &(f, k) in &args.keys {
                    if f == i {
                        fb.key_down(k);
                    }
                }
                fb.frame(&mut clock);
                save_rendered(&mut fb);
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
        while window.is_open() && !fb.exited() {
            if !standalone && (window.is_key_down(Key::Escape) || window.is_key_down(Key::X)) {
                break;
            }
            let (w, h) = window.get_size();
            if (w, h) != (cur_w, cur_h) && w > 0 && h > 0 {
                cur_w = w;
                cur_h = h;
                let (wx, wy) = surface(w, h);
                fb.resize(wx, wy);
            }
            {
                for k in window.get_keys_pressed(KeyRepeat::Yes) {
                    if let Some(v) = vk(k) {
                        fb.key_down(v);
                    }
                }
            }
            fb.frame(&mut clock);
            save_rendered(&mut fb);
            for m in fb.take_messages() {
                eprintln!("FLYBY: {m}");
            }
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
