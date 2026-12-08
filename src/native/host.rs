//! The window host: winit event loop, views (one per monitor in the
//! screensaver), input, gamepads, audio, frame pacing and the bench.

use super::keys::*;
use super::*;

/// What the window drives: the engine, or a raw ported program.
pub(crate) trait Driver {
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
pub(crate) struct Bench {
    pub(crate) secs: f64,
    pub(crate) start: Option<Instant>,
    pub(crate) warmup: usize,
    /// (frame interval, engine, present) in ms.
    pub(crate) samples: Vec<(f64, f64, f64)>,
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
pub(crate) struct View {
    pub(crate) window: Arc<Window>,
    pub(crate) gpu: Gpu,
    pub(crate) driver: Box<dyn Driver>,
    pub(crate) input: Input,
    pub(crate) cursor: bool,
    pub(crate) last: Instant,
    /// Screensaver: where the pointer was first seen, and when the
    /// window opened (fullscreen transitions move the pointer).
    pub(crate) saver_origin: Option<(f32, f32)>,
    pub(crate) opened: Instant,
    pub(crate) bench: Option<Bench>,
    /// Hidden (minimised, covered, another Space): not redrawn.
    pub(crate) occluded: bool,
}

/// What to open: one normal window, or the screensaver on every monitor.
pub(crate) enum Layout {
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

pub(crate) struct Host {
    pub(crate) layout: Layout,
    pub(crate) views: Vec<View>,
    pub(crate) bench: Option<f64>,
    pub(crate) pads: Option<gilrs::Gilrs>,
    /// Sound output (windowed runs only; the screensaver is silent).
    pub(crate) audio: Option<flyby2::audio::native::Output>,
}

/// The first connected gamepad, in the engine's (W3C standard) layout.
pub(crate) fn poll_pad(g: &mut gilrs::Gilrs) -> Option<flyby2::engine::game::Pad> {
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

pub(crate) fn run_host(layout: Layout, bench: Option<f64>) {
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

pub(crate) fn run_window(driver: Box<dyn Driver>, width: usize, height: usize, title: &str, bench: Option<f64>) {
    run_host(
        Layout::Windowed {
            size: (width as f64, height as f64),
            title: title.to_string(),
            driver: Some(driver),
        },
        bench,
    );
}
