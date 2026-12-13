//! The native desktop app (macOS, Linux, Windows); see `main.rs`.

mod args;
mod drivers;
mod host;
mod keys;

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

use args::*;
use drivers::*;
use host::*;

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
    let mut upgraded = false;
    if !args.no_config && !headless {
        if let Some(text) = config_path().and_then(|p| std::fs::read_to_string(p).ok()) {
            upgraded = engine.load_config(&text);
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
    // Keep the config unchanged unless loading it upgraded the bindings.
    if let Some(text) = engine.take_config().filter(|_| upgraded) {
        save_config(&text);
    }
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
