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
            gpu: false,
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
                "--gpu" => a.gpu = true,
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
    }

    struct Host {
        driver: Box<dyn Driver>,
        size: (f64, f64),
        title: String,
        window: Option<Arc<Window>>,
        gpu: Option<Gpu>,
        input: Input,
        pointer: (f32, f32),
        cursor: bool,
        last: Instant,
    }

    impl Host {
        fn redraw(&mut self, el: &ActiveEventLoop) {
            let start = Instant::now();
            let input = std::mem::take(&mut self.input);
            self.input.down = input.down;
            self.input.pointer = input.pointer;
            self.driver.frame(&input, self.gpu.as_mut());
            if self.driver.done() {
                el.exit();
                return;
            }
            let want = self.driver.wants_cursor();
            if want != self.cursor {
                if let Some(w) = &self.window {
                    w.set_cursor_visible(want);
                }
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
            self.last = Instant::now();
        }
    }

    impl ApplicationHandler for Host {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            let attrs = Window::default_attributes()
                .with_title(self.title.clone())
                .with_inner_size(LogicalSize::new(self.size.0, self.size.1));
            let window = Arc::new(el.create_window(attrs).expect("open window"));
            let size = window.inner_size();
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
                el.owned_display_handle(),
            )));
            let gpu = instance
                .create_surface(window.clone())
                .map_err(|e| e.to_string())
                .and_then(|surface| pollster::block_on(Gpu::new(&instance, surface, size.width, size.height)));
            match gpu {
                Ok(g) => {
                    eprintln!("FLYBY: GPU {} ({})", g.adapter_name, g.backend);
                    self.driver.gpu_ready(&g);
                    self.gpu = Some(g);
                }
                Err(e) => {
                    eprintln!("FLYBY: cannot initialise the GPU: {e}");
                    el.exit();
                    return;
                }
            }
            self.driver.set_pixel_ratio(window.scale_factor() as f32);
            self.driver.resize(size.width as usize, size.height as usize);
            window.request_redraw();
            self.window = Some(window);
        }

        fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
            match event {
                WindowEvent::CloseRequested => el.exit(),
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    self.driver.set_pixel_ratio(scale_factor as f32);
                }
                WindowEvent::Resized(s) => {
                    if s.width > 0 && s.height > 0 {
                        if let Some(g) = &mut self.gpu {
                            g.resize(s.width, s.height);
                        }
                        self.driver.resize(s.width as usize, s.height as usize);
                    }
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    if event.state == ElementState::Pressed {
                        if let PhysicalKey::Code(code) = event.physical_key {
                            if let Some(v) = vk(code) {
                                self.input.keys.push(v);
                            }
                        }
                        if let Some(t) = &event.text {
                            self.input.text.push_str(t);
                        }
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    self.pointer = (position.x as f32, position.y as f32);
                    self.input.pointer = self.pointer;
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => {
                    let down = state == ElementState::Pressed;
                    if down && !self.input.down {
                        self.input.pressed = true;
                    }
                    if !down && self.input.down {
                        self.input.released = true;
                    }
                    self.input.down = down;
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    self.input.wheel += match delta {
                        MouseScrollDelta::LineDelta(_, y) => -y,
                        MouseScrollDelta::PixelDelta(p) => -(p.y as f32) / 40.0,
                    };
                }
                WindowEvent::RedrawRequested => self.redraw(el),
                _ => {}
            }
        }

        fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }

    fn run_window(driver: Box<dyn Driver>, width: usize, height: usize, title: &str) {
        let event_loop = EventLoop::new().expect("event loop");
        event_loop.set_control_flow(ControlFlow::Poll);
        let mut host = Host {
            driver,
            size: (width as f64, height as f64),
            title: title.to_string(),
            window: None,
            gpu: None,
            input: Input::default(),
            pointer: (0.0, 0.0),
            cursor: true,
            last: Instant::now(),
        };
        event_loop.run_app(&mut host).expect("run event loop");
    }

    struct EngineDriver {
        engine: Engine,
        tiff: Option<String>,
        tiff_counter: u32,
        save_config: bool,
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

        fn set_pixel_ratio(&mut self, r: f32) {
            self.engine.set_pixel_ratio(r);
        }

        fn gpu_ready(&mut self, gpu: &Gpu) {
            self.engine.gpu_available = true;
            self.engine.gpu_info = format!("{} ({})", gpu.adapter_name, gpu.backend);
        }

        fn frame(&mut self, input: &Input, gpu: Option<&mut Gpu>) {
            self.engine.frame(input);
            self.save_rendered();
            if let Some(cfg) = self.engine.take_config() {
                if self.save_config {
                    save_config(&cfg);
                }
            }
            let Some(gpu) = gpu else { return };
            let (w, h) = self.engine.size();
            match self.engine.gpu_scene() {
                Some(scene) => {
                    let post = self.engine.gpu_post();
                    gpu.present_scene(scene, self.engine.pixels(), w as u32, h as u32, &post);
                }
                None => gpu.present_software(self.engine.pixels(), w as u32, h as u32),
            }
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
            save_config: !args.no_config,
        };
        run_window(Box::new(driver), args.width, args.height, "FLYBY2");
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
        run_window(Box::new(driver), args.width, args.height, "FLYBY");
    }
}
