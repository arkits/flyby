//! Native desktop entry point (macOS, Linux, Windows): a `winit` window
//! presenting through the `wgpu` back end (`src/gpu`).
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

    use std::rc::Rc;
    use std::sync::Arc;

    use flyby2::engine::{Engine, Input};
    use flyby2::flyby::{window_size_for_screen, Clock, FlyBy, Program};
    use flyby2::gpu::Gpu;
    use flyby2::present::to_0rgb;
    use flyby2::vfs::Vfs;
    use winit::application::ApplicationHandler;
    use winit::dpi::LogicalSize;
    use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::keyboard::{KeyCode, PhysicalKey};
    use winit::window::{Window, WindowId};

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

    #[derive(Clone)]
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
        gpu: bool,
        /// Fullscreen on every monitor, any input exits (`--screensaver`,
        /// or `/s` when run as a Windows `.scr`).
        screensaver: bool,
        /// Scripted key presses for captures: (frames drawn before, VK).
        keys: Vec<(u64, u32)>,
        /// `--bench SECS`: run the window uncapped (no vsync) for SECS
        /// seconds, then print frame-time statistics and exit.
        bench: Option<f64>,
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

    fn write_ppm(path: &str, w: usize, h: usize, px: &[u32]) -> std::io::Result<()> {
        let mut data = format!("P6\n{w} {h}\n255\n").into_bytes();
        for &p in px {
            data.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
        }
        std::fs::write(path, data)
    }

    /// Windows virtual-key code for a key, as delivered in `WM_KEYDOWN`.
    fn vk(k: KeyCode) -> Option<u32> {
        use KeyCode::*;
        const LETTERS: [KeyCode; 26] = [
            KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
            KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
        ];
        const DIGITS: [KeyCode; 10] = [
            Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
        ];
        const NUMPAD: [KeyCode; 10] = [
            Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
        ];
        const FKEYS: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
        if let Some(i) = LETTERS.iter().position(|c| *c == k) {
            return Some(b'A' as u32 + i as u32);
        }
        if let Some(i) = DIGITS.iter().position(|c| *c == k) {
            return Some(b'0' as u32 + i as u32);
        }
        if let Some(i) = NUMPAD.iter().position(|c| *c == k) {
            return Some(0x60 + i as u32);
        }
        if let Some(i) = FKEYS.iter().position(|c| *c == k) {
            return Some(0x70 + i as u32);
        }
        let v = match k {
            Space => 0x20,
            Backquote => 0xC0,
            Minus => 0xBD,
            Equal => 0xBB,
            BracketLeft => 0xDB,
            BracketRight => 0xDD,
            Backslash => 0xDC,
            Semicolon => 0xBA,
            Quote => 0xDE,
            Comma => 0xBC,
            Period => 0xBE,
            Slash => 0xBF,
            Pause => 0x13,
            Escape => 0x1B,
            Tab => 0x09,
            ControlLeft | ControlRight => 0x11,
            ShiftLeft | ShiftRight => 0x10,
            AltLeft | AltRight => 0x12,
            Backspace => 0x08,
            Enter | NumpadEnter => 0x0D,
            Home => 0x24,
            End => 0x23,
            Delete => 0x2E,
            Insert => 0x2D,
            PageUp => 0x21,
            PageDown => 0x22,
            ArrowUp => 0x26,
            ArrowDown => 0x28,
            ArrowLeft => 0x25,
            ArrowRight => 0x27,
            NumpadMultiply => 0x6A,
            NumpadDivide => 0x6F,
            NumpadAdd => 0x6B,
            NumpadSubtract => 0x6D,
            NumpadDecimal => 0x6E,
            _ => return None,
        };
        Some(v)
    }

    /// What the window drives: the engine, or a raw ported program.
    trait Driver {
        fn resize(&mut self, w: usize, h: usize);
        fn set_pixel_ratio(&mut self, _r: f32) {}
        fn frame(&mut self, input: &Input, gpu: Option<&mut Gpu>);
        fn wants_cursor(&self) -> bool;
        fn done(&self) -> bool;
        fn fps_max(&self) -> u32;
        fn gpu_ready(&mut self, _gpu: &Gpu) {}
        /// (engine ms, GPU encode + present ms) of the last frame.
        fn timing(&self) -> (f64, f64) {
            (0.0, 0.0)
        }
        /// This frame's sound mix (the engine; the raw ports are silent).
        fn audio(&self) -> Option<flyby2::audio::Mix> {
            None
        }
    }

    /// `--bench`: per-frame wall times, printed when the run ends.
    struct Bench {
        secs: f64,
        start: Option<Instant>,
        warmup: usize,
        /// (frame interval, engine, present) in ms.
        samples: Vec<(f64, f64, f64)>,
    }

    impl Bench {
        fn report(&self, size: (u32, u32)) {
            let n = self.samples.len().max(1) as f64;
            let mut frame: Vec<f64> = self.samples.iter().map(|s| s.0).collect();
            frame.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let avg = |f: fn(&(f64, f64, f64)) -> f64| self.samples.iter().map(f).sum::<f64>() / n;
            let pct = |p: f64| {
                frame
                    .get(((frame.len() as f64 - 1.0) * p) as usize)
                    .copied()
                    .unwrap_or(0.0)
            };
            let fa = avg(|s| s.0);
            // frames that missed a 120 Hz refresh
            let late = frame.iter().filter(|&&f| f > 1000.0 / 120.0 * 1.5).count();
            if std::env::var_os("FLYBY_BENCH_SPIKES").is_some() {
                for (i, s) in self.samples.iter().enumerate() {
                    if s.0 > 2.0 * pct(0.5) {
                        println!("  spike #{i}: frame {:.2} engine {:.2} present {:.2}", s.0, s.1, s.2);
                    }
                }
            }
            println!(
                "bench {}x{}: {} frames, avg {:.1} fps ({:.3} ms), p50 {:.3} ms, p99 {:.3} ms ({:.1} fps 1% low), {} over 12.5 ms; engine {:.3} ms, present {:.3} ms, other {:.3} ms",
                size.0,
                size.1,
                self.samples.len(),
                1000.0 / fa,
                fa,
                pct(0.5),
                pct(0.99),
                1000.0 / pct(0.99),
                late,
                avg(|s| s.1),
                avg(|s| s.2),
                fa - avg(|s| s.1) - avg(|s| s.2),
            );
        }
    }

    /// One window with its GPU device and what it shows.
    struct View {
        window: Arc<Window>,
        gpu: Gpu,
        driver: Box<dyn Driver>,
        input: Input,
        cursor: bool,
        last: Instant,
        /// Screensaver: where the pointer was first seen, and when the
        /// window opened (fullscreen transitions move the pointer).
        saver_origin: Option<(f32, f32)>,
        opened: Instant,
        bench: Option<Bench>,
        /// Hidden (minimised, covered, another Space): not redrawn.
        occluded: bool,
    }

    /// What to open: one normal window, or the screensaver on every monitor.
    enum Layout {
        Windowed {
            size: (f64, f64),
            title: String,
            driver: Option<Box<dyn Driver>>,
        },
        Screensaver {
            factory: Box<dyn FnMut(usize) -> Box<dyn Driver>>,
            opened: bool,
        },
    }

    struct Host {
        layout: Layout,
        views: Vec<View>,
        bench: Option<f64>,
        pads: Option<gilrs::Gilrs>,
        /// Sound output (windowed runs only; the screensaver is silent).
        audio: Option<flyby2::audio::native::Output>,
    }

    /// The first connected gamepad, in the engine's (W3C standard) layout.
    fn poll_pad(g: &mut gilrs::Gilrs) -> Option<flyby2::engine::game::Pad> {
        use flyby2::engine::game::*;
        use gilrs::{Axis, Button};
        while g.next_event().is_some() {}
        let (_, gp) = g.gamepads().find(|(_, gp)| gp.is_connected())?;
        let trig = |b: Button| gp.button_data(b).map(|d| d.value()).unwrap_or(0.0);
        let mut buttons = 0;
        for (b, bit) in [
            (Button::South, PAD_A),
            (Button::East, PAD_B),
            (Button::West, PAD_X),
            (Button::North, PAD_Y),
            (Button::LeftTrigger, PAD_LB),
            (Button::RightTrigger, PAD_RB),
            (Button::Select, PAD_BACK),
            (Button::Start, PAD_START),
        ] {
            if gp.is_pressed(b) {
                buttons |= bit;
            }
        }
        Some(Pad {
            lx: gp.value(Axis::LeftStickX),
            ly: -gp.value(Axis::LeftStickY),
            rx: gp.value(Axis::RightStickX),
            ry: -gp.value(Axis::RightStickY),
            lt: trig(Button::LeftTrigger2),
            rt: trig(Button::RightTrigger2),
            buttons,
        })
    }

    impl Host {
        fn screensaver(&self) -> bool {
            matches!(self.layout, Layout::Screensaver { .. })
        }

        fn open(
            &mut self,
            el: &ActiveEventLoop,
            attrs: winit::window::WindowAttributes,
            mut driver: Box<dyn Driver>,
        ) -> bool {
            let window = match el.create_window(attrs) {
                Ok(w) => Arc::new(w),
                Err(e) => {
                    eprintln!("FLYBY: cannot open a window: {e}");
                    return false;
                }
            };
            let size = window.inner_size();
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
                el.owned_display_handle(),
            )));
            let gpu = instance
                .create_surface(window.clone())
                .map_err(|e| e.to_string())
                .and_then(|surface| pollster::block_on(Gpu::new(&instance, surface, size.width, size.height)));
            let gpu = match gpu {
                Ok(mut g) => {
                    // FLYBY_BENCH_VSYNC=1 measures what the display gets
                    if self.bench.is_some() && std::env::var_os("FLYBY_BENCH_VSYNC").is_none() {
                        g.set_vsync(false);
                    }
                    g
                }
                Err(e) => {
                    eprintln!("FLYBY: cannot initialise the GPU: {e}");
                    return false;
                }
            };
            if self.views.is_empty() {
                eprintln!("FLYBY: GPU {} ({})", gpu.adapter_name, gpu.backend);
            }
            driver.gpu_ready(&gpu);
            driver.set_pixel_ratio(window.scale_factor() as f32);
            driver.resize(size.width as usize, size.height as usize);
            let saver = self.screensaver();
            if saver {
                window.set_cursor_visible(false);
            }
            window.request_redraw();
            self.views.push(View {
                window,
                gpu,
                driver,
                input: Input::default(),
                cursor: !saver,
                last: Instant::now(),
                saver_origin: None,
                opened: Instant::now(),
                bench: self.bench.map(|secs| Bench {
                    secs,
                    start: None,
                    warmup: 60,
                    samples: Vec::new(),
                }),
                occluded: false,
            });
            true
        }

        fn view(&mut self, id: WindowId) -> Option<&mut View> {
            self.views.iter_mut().find(|v| v.window.id() == id)
        }

        /// Screensaver: any key, click, wheel or real mouse movement ends it.
        fn saver_input(&mut self, el: &ActiveEventLoop, id: WindowId, event: &WindowEvent) {
            let quit = match event {
                WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,
                WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => true,
                WindowEvent::CursorMoved { position, .. } => {
                    let p = (position.x as f32, position.y as f32);
                    match self.view(id) {
                        Some(v) if v.opened.elapsed().as_secs_f32() > 0.8 => match v.saver_origin {
                            None => {
                                v.saver_origin = Some(p);
                                false
                            }
                            Some(o) => (p.0 - o.0).abs() + (p.1 - o.1).abs() > 24.0,
                        },
                        _ => false,
                    }
                }
                _ => false,
            };
            if quit {
                el.exit();
            }
        }
    }

    impl View {
        fn redraw(&mut self) -> bool {
            let start = Instant::now();
            let input = std::mem::take(&mut self.input);
            self.input.down = input.down;
            self.input.pointer = input.pointer;
            self.driver.frame(&input, Some(&mut self.gpu));
            if self.driver.done() {
                return false;
            }
            let want = self.driver.wants_cursor();
            if want != self.cursor {
                self.window.set_cursor_visible(want);
                self.cursor = want;
            }
            let cap = self.driver.fps_max();
            if cap > 0 {
                let target = std::time::Duration::from_secs_f64(1.0 / cap as f64);
                let spent = start.elapsed().max(self.last.elapsed().saturating_sub(target));
                if spent < target {
                    std::thread::sleep(target - spent);
                }
            }
            let now = Instant::now();
            if let Some(b) = &mut self.bench {
                let interval = now.duration_since(self.last).as_secs_f64() * 1000.0;
                if b.warmup > 0 {
                    b.warmup -= 1;
                } else {
                    let start = *b.start.get_or_insert(now);
                    let (e, p) = self.driver.timing();
                    b.samples.push((interval, e, p));
                    if now.duration_since(start).as_secs_f64() >= b.secs && b.warmup == 0 {
                        b.warmup = usize::MAX;
                        b.report(self.gpu.size());
                        if let Some(t) = &self.gpu.timer {
                            println!("{}", t.report());
                        }
                        return false;
                    }
                }
            }
            self.last = now;
            true
        }
    }

    impl ApplicationHandler for Host {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            match &mut self.layout {
                Layout::Windowed { size, title, driver } => {
                    let Some(driver) = driver.take() else { return };
                    let attrs = Window::default_attributes()
                        .with_title(title.clone())
                        .with_inner_size(LogicalSize::new(size.0, size.1));
                    if !self.open(el, attrs, driver) {
                        el.exit();
                    }
                }
                Layout::Screensaver { opened, .. } => {
                    if *opened {
                        return;
                    }
                    *opened = true;
                    // One fullscreen show per monitor.
                    let monitors: Vec<_> = el.available_monitors().collect();
                    let monitors = if monitors.is_empty() {
                        vec![None]
                    } else {
                        monitors.into_iter().map(Some).collect()
                    };
                    for (i, m) in monitors.into_iter().enumerate() {
                        let driver = match &mut self.layout {
                            Layout::Screensaver { factory, .. } => factory(i),
                            _ => unreachable!(),
                        };
                        let attrs = Window::default_attributes()
                            .with_title("FLYBY2")
                            .with_decorations(false)
                            .with_fullscreen(Some(winit::window::Fullscreen::Borderless(m)));
                        self.open(el, attrs, driver);
                    }
                    if self.views.is_empty() {
                        el.exit();
                    }
                }
            }
        }

        fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            if self.screensaver() {
                self.saver_input(el, id, &event);
            }
            if let WindowEvent::CloseRequested = event {
                el.exit();
                return;
            }
            let pad = match (&event, &mut self.pads) {
                (WindowEvent::RedrawRequested, Some(g)) => poll_pad(g),
                _ => None,
            };
            let mut sound = None;
            let Some(v) = self.view(id) else { return };
            if let WindowEvent::RedrawRequested = event {
                v.input.pad = pad;
            }
            match event {
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    v.driver.set_pixel_ratio(scale_factor as f32);
                }
                WindowEvent::Resized(s) => {
                    if s.width > 0 && s.height > 0 {
                        v.gpu.resize(s.width, s.height);
                        v.driver.resize(s.width as usize, s.height as usize);
                    }
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    let code = match event.physical_key {
                        PhysicalKey::Code(code) => vk(code),
                        _ => None,
                    };
                    if event.state == ElementState::Pressed {
                        if let Some(k) = code {
                            v.input.keys.push(k);
                        }
                        if let Some(t) = &event.text {
                            v.input.text.push_str(t);
                        }
                    } else if let Some(k) = code {
                        v.input.keys_up.push(k);
                    }
                }
                WindowEvent::Focused(false) => v.input.focus_lost = true,
                WindowEvent::Occluded(o) => {
                    v.occluded = o;
                    if o {
                        sound = Some(flyby2::audio::Mix::default());
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    v.input.pointer = (position.x as f32, position.y as f32);
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => {
                    let down = state == ElementState::Pressed;
                    if down && !v.input.down {
                        v.input.pressed = true;
                    }
                    if !down && v.input.down {
                        v.input.released = true;
                    }
                    v.input.down = down;
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    v.input.wheel += match delta {
                        MouseScrollDelta::LineDelta(_, y) => -y,
                        MouseScrollDelta::PixelDelta(p) => -(p.y as f32) / 40.0,
                    };
                }
                WindowEvent::RedrawRequested => {
                    if !v.redraw() {
                        el.exit();
                    }
                    sound = v.driver.audio();
                }
                _ => {}
            }
            if let (Some(m), Some(out)) = (sound, &self.audio) {
                out.set(&m);
            }
        }

        fn about_to_wait(&mut self, el: &ActiveEventLoop) {
            // Hidden windows are not redrawn: nothing would be presented,
            // and without vsync to wait on the loop would spin flat out.
            let mut visible = false;
            for v in self.views.iter().filter(|v| !v.occluded) {
                v.window.request_redraw();
                visible = true;
            }
            el.set_control_flow(if visible || self.views.is_empty() {
                ControlFlow::Poll
            } else {
                ControlFlow::WaitUntil(Instant::now() + std::time::Duration::from_millis(100))
            });
        }
    }

    fn run_host(layout: Layout, bench: Option<f64>) {
        let event_loop = EventLoop::new().expect("event loop");
        event_loop.set_control_flow(ControlFlow::Poll);
        let sound = matches!(layout, Layout::Windowed { .. }) && bench.is_none();
        let mut host = Host {
            pads: gilrs::Gilrs::new().ok(),
            audio: if sound {
                flyby2::audio::native::Output::start()
            } else {
                None
            },
            layout,
            views: Vec::new(),
            bench,
        };
        event_loop.run_app(&mut host).expect("run event loop");
    }

    fn run_window(driver: Box<dyn Driver>, width: usize, height: usize, title: &str, bench: Option<f64>) {
        run_host(
            Layout::Windowed {
                size: (width as f64, height as f64),
                title: title.to_string(),
                driver: Some(driver),
            },
            bench,
        );
    }

    struct EngineDriver {
        engine: Engine,
        tiff: Option<String>,
        tiff_counter: u32,
        save_config: bool,
        timing: (f64, f64),
    }

    impl EngineDriver {
        fn save_rendered(&mut self) {
            for (name, data) in self.engine.take_rendered() {
                match std::fs::write(&name, &data) {
                    Ok(()) => eprintln!("FLYBY: rendered {name}"),
                    Err(e) => eprintln!("FLYBY: cannot write {name}: {e}"),
                }
                if self.tiff.is_none() {
                    self.tiff_counter += 1;
                    self.engine.fb.save_dialog_answer = Some(format!("flyby{:03}.tif", self.tiff_counter));
                }
            }
        }
    }

    impl Driver for EngineDriver {
        fn resize(&mut self, w: usize, h: usize) {
            self.engine.resize(w, h);
        }
        fn audio(&self) -> Option<flyby2::audio::Mix> {
            Some(self.engine.audio)
        }

        fn set_pixel_ratio(&mut self, r: f32) {
            self.engine.set_pixel_ratio(r);
        }

        fn gpu_ready(&mut self, gpu: &Gpu) {
            self.engine.gpu_available = true;
            self.engine.gpu_info = format!("{} ({})", gpu.adapter_name, gpu.backend);
        }

        fn frame(&mut self, input: &Input, gpu: Option<&mut Gpu>) {
            let t0 = Instant::now();
            self.engine.frame(input);
            self.save_rendered();
            if let Some(cfg) = self.engine.take_config() {
                if self.save_config {
                    save_config(&cfg);
                }
            }
            let t1 = Instant::now();
            let Some(gpu) = gpu else { return };
            if self.engine.take_reload_shaders() {
                let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gpu/shaders");
                match gpu.reload_shaders(&dir) {
                    Ok(()) => self.engine.print("Shaders reloaded", flyby2::engine::Tone::Value),
                    Err(e) => self
                        .engine
                        .print(&format!("r_reload_shaders: {e}"), flyby2::engine::Tone::Warn),
                }
            }
            let (w, h) = self.engine.size();
            match self.engine.gpu_scene() {
                Some(scene) => {
                    let post = self.engine.gpu_post();
                    gpu.present_scene(
                        scene,
                        self.engine.pixels(),
                        w as u32,
                        h as u32,
                        self.engine.overlay_dirty(),
                        &post,
                    );
                }
                None => gpu.present_software(self.engine.pixels(), w as u32, h as u32),
            }
            self.timing = (
                t1.duration_since(t0).as_secs_f64() * 1000.0,
                t1.elapsed().as_secs_f64() * 1000.0,
            );
        }

        fn timing(&self) -> (f64, f64) {
            self.timing
        }

        fn wants_cursor(&self) -> bool {
            self.engine.wants_cursor()
        }

        fn done(&self) -> bool {
            self.engine.quit_requested()
        }

        fn fps_max(&self) -> u32 {
            self.engine.fps_max()
        }
    }

    /// A ported program without the engine shell (`--app standalone`).
    struct RawDriver {
        fb: FlyBy,
        clock: SysClock,
        buf: Vec<u32>,
        size: (usize, usize),
        standalone: bool,
        tiff: Option<String>,
        tiff_counter: u32,
    }

    impl Driver for RawDriver {
        fn resize(&mut self, w: usize, h: usize) {
            self.size = (w, h);
            let (wx, wy) = if self.standalone {
                (w as i32, h as i32)
            } else {
                window_size_for_screen(w as i32, h as i32)
            };
            self.fb.resize(wx, wy);
        }

        fn frame(&mut self, input: &Input, gpu: Option<&mut Gpu>) {
            for &k in &input.keys {
                self.fb.key_down(k);
            }
            self.fb.frame(&mut self.clock);
            for (name, data) in self.fb.take_rendered() {
                match std::fs::write(&name, &data) {
                    Ok(()) => eprintln!("FLYBY: rendered {name}"),
                    Err(e) => eprintln!("FLYBY: cannot write {name}: {e}"),
                }
                if self.tiff.is_none() {
                    self.tiff_counter += 1;
                    self.fb.save_dialog_answer = Some(format!("flyby{:03}.tif", self.tiff_counter));
                }
            }
            for m in self.fb.take_messages() {
                eprintln!("FLYBY: {m}");
            }
            let r = &self.fb.gfx.r;
            let vw = self.size.0.min(r.win_x as usize);
            let vh = self.size.1.min(r.win_y as usize);
            to_0rgb(&r.fb, r.win_x as usize, vw, vh, &mut self.buf);
            if let Some(g) = gpu {
                g.present_software(&self.buf, vw as u32, vh as u32);
            }
        }

        fn wants_cursor(&self) -> bool {
            true
        }

        fn done(&self) -> bool {
            self.fb.exited()
        }

        fn fps_max(&self) -> u32 {
            0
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
    /// An engine set up from the command line and the saved config.
    fn make_engine(args: &Args, seed: u32, headless: bool, now: Box<dyn FnMut() -> f64>) -> Engine {
        let mut engine = Engine::new(args.width, args.height, seed, now);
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
        engine.set_menu(!args.no_menu && !headless && !args.screensaver);
        for e in &args.exec {
            engine.exec(e);
        }
        engine.take_config();
        engine
    }

    fn wall_clock() -> Box<dyn FnMut() -> f64> {
        let start = Instant::now();
        Box::new(move || start.elapsed().as_secs_f64() * 1000.0)
    }

    /// The screensaver: every monitor fullscreen with its own show (the
    /// first one on `--seed`, the others on seeds derived from it); any key,
    /// click or mouse movement ends it.  Settings are read, never saved.
    fn run_screensaver(args: Args) {
        let base = args.seed;
        let bench = args.bench;
        run_host(
            Layout::Screensaver {
                factory: Box::new(move |i| {
                    let seed = base.wrapping_add(i as u32 * 7919);
                    let mut engine = make_engine(&args, seed, false, wall_clock());
                    engine.exec("hud_hints 0");
                    engine.take_config();
                    engine.fb.save_dialog_answer = None;
                    Box::new(EngineDriver {
                        engine,
                        tiff: None,
                        tiff_counter: 0,
                        save_config: false,
                        timing: (0.0, 0.0),
                    })
                }),
                opened: false,
            },
            bench,
        );
    }

    fn run_engine(args: Args) {
        let headless = args.dump.is_some();
        if args.screensaver && !headless {
            run_screensaver(args);
            return;
        }
        // Headless shots use a virtual clock advanced once per frame.
        let virt = Rc::new(std::cell::Cell::new(0.0f64));
        let now: Box<dyn FnMut() -> f64> = if headless {
            let v = virt.clone();
            Box::new(move || v.get())
        } else {
            wall_clock()
        };
        let mut engine = make_engine(&args, args.seed, headless, now);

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
            // --gpu: render the GPU back end offscreen and read it back.
            let mut gpu = if args.gpu {
                match pollster::block_on(Gpu::new_headless(args.width as u32, args.height as u32)) {
                    Ok(g) => {
                        engine.gpu_available = true;
                        engine.gpu_info = format!("{} ({})", g.adapter_name, g.backend);
                        Some(g)
                    }
                    Err(e) => {
                        eprintln!("FLYBY: no GPU: {e}");
                        std::process::exit(1);
                    }
                }
            } else {
                None
            };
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
            let gpu_px = match (&mut gpu, engine.gpu_scene()) {
                (Some(g), Some(scene)) => Some(
                    g.capture_scene(scene, engine.pixels(), w as u32, h as u32, &engine.gpu_post())
                        .expect("GPU capture"),
                ),
                _ => None,
            };
            write_ppm(path, w, h, gpu_px.as_deref().unwrap_or(engine.pixels())).expect("write ppm");
            println!("wrote {path}: {} frames (engine shot)", engine.fb.frames);
            return;
        }

        let driver = EngineDriver {
            engine,
            tiff: args.tiff.clone(),
            tiff_counter,
            save_config: !args.no_config && args.bench.is_none(),
            timing: (0.0, 0.0),
        };
        run_window(Box::new(driver), args.width, args.height, "FLYBY2", args.bench);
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

        let tiff = args.tiff.clone();
        let driver = RawDriver {
            fb,
            clock: SysClock(Instant::now()),
            buf,
            size: (args.width, args.height),
            standalone,
            tiff,
            tiff_counter,
        };
        run_window(Box::new(driver), args.width, args.height, "FLYBY", args.bench);
    }
}
