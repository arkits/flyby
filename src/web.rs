//! Browser entry points.  The module is a plain `wasm32-unknown-unknown`
//! cdylib with a C ABI so it needs no JS binding generator: `web/flyby2.js`
//! instantiates it, supplies `env.flyby_now_ms` (the `clock()` source) and
//! blits the RGBA frame returned by `flyby_frame` into a canvas.

use std::cell::RefCell;

use crate::flyby::{window_size_for_screen, Clock, FlyBy, Program};
use crate::present::to_rgba;
use crate::vfs::Vfs;

extern "C" {
    /// Milliseconds since page start (`performance.now()`).
    fn flyby_now_ms() -> f64;
}

struct JsClock;

impl Clock for JsClock {
    fn clock_ms(&mut self) -> i64 {
        unsafe { flyby_now_ms() }.floor() as i64
    }
}

struct App {
    fb: FlyBy,
    width: i32,
    height: i32,
    rgba: Vec<u8>,
    message: Vec<u8>,
    tiff: Vec<u8>,
}

/// The drawing surface for a `width`x`height` window: the screensaver's is
/// one pixel larger than the screen, the standalone app's is the client area.
fn surface(program: Program, width: i32, height: i32) -> (i32, i32) {
    match program {
        Program::ScreenSaver => window_size_for_screen(width, height),
        Program::Standalone => (width, height),
    }
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Start the screensaver for a `width`x`height` screen, seeding `rand()`
/// (the original calls `srand((long)time(NULL))`).
#[no_mangle]
pub extern "C" fn flyby_init(width: i32, height: i32, seed: u32) {
    let (wx, wy) = window_size_for_screen(width.max(1), height.max(1));
    let fb = FlyBy::new(wx, wy, seed);
    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            fb,
            width: width.max(1),
            height: height.max(1),
            rgba: Vec::new(),
            message: Vec::new(),
            tiff: Vec::new(),
        })
    });
}

/// Start the standalone app (`FLYBY2.exe`) in a `width`x`height` window with
/// the shipped data.  `time_scale` > 0 is passed as the program's first
/// argument; `seed` is `srand((long)time(NULL))`.
#[no_mangle]
pub extern "C" fn flyby_init_standalone(width: i32, height: i32, seed: u32, time_scale: f64) {
    init_standalone(width, height, seed, time_scale, false);
}

/// As `flyby_init_standalone`, for the OpenGL build (`FLYBY2GL.exe`).
#[no_mangle]
pub extern "C" fn flyby_init_standalone_gl(width: i32, height: i32, seed: u32, time_scale: f64) {
    init_standalone(width, height, seed, time_scale, true);
}

fn init_standalone(width: i32, height: i32, seed: u32, time_scale: f64, opengl: bool) {
    let (width, height) = (width.max(1), height.max(1));
    let arg = if time_scale > 0.0 {
        Some(format!("{time_scale}"))
    } else {
        None
    };
    let mut fb = FlyBy::new_standalone(width, height, seed, arg.as_deref(), &Vfs::standalone());
    // The T key's "TIFF FILE NAME" dialog; the page downloads the file.
    fb.save_dialog_answer = Some("flyby.tif".to_string());
    if opengl {
        fb.use_opengl();
    }
    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            fb,
            width,
            height,
            rgba: Vec::new(),
            message: Vec::new(),
            tiff: Vec::new(),
        })
    });
}

/// `WM_KEYDOWN` with Windows virtual-key code `vk` (standalone app only).
#[no_mangle]
pub extern "C" fn flyby_key(vk: u32) {
    APP.with(|a| {
        if let Some(app) = a.borrow_mut().as_mut() {
            app.fb.key_down(vk);
        }
    });
}

/// 1 once the program has ended (X key or a start-up error).
#[no_mangle]
pub extern "C" fn flyby_exited() -> i32 {
    APP.with(|a| a.borrow().as_ref().map(|app| app.fb.exited() as i32).unwrap_or(1))
}

/// Pending message-box text (UTF-8, `flyby_message_len` bytes, possibly 0).
#[no_mangle]
pub extern "C" fn flyby_message() -> *const u8 {
    APP.with(|a| {
        let mut guard = a.borrow_mut();
        let Some(app) = guard.as_mut() else {
            return std::ptr::null();
        };
        app.message = app.fb.take_messages().join("\n").into_bytes();
        app.message.as_ptr()
    })
}

/// The next TIFF written by the T key (`flyby_tiff_len` bytes, possibly 0).
#[no_mangle]
pub extern "C" fn flyby_tiff() -> *const u8 {
    APP.with(|a| {
        let mut guard = a.borrow_mut();
        let Some(app) = guard.as_mut() else {
            return std::ptr::null();
        };
        app.tiff = app.fb.take_rendered().pop().map(|(_, data)| data).unwrap_or_default();
        app.tiff.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn flyby_tiff_len() -> i32 {
    APP.with(|a| a.borrow().as_ref().map(|app| app.tiff.len() as i32).unwrap_or(0))
}

#[no_mangle]
pub extern "C" fn flyby_message_len() -> i32 {
    APP.with(|a| a.borrow().as_ref().map(|app| app.message.len() as i32).unwrap_or(0))
}

/// Recreate the drawing surface after the canvas changed size.
#[no_mangle]
pub extern "C" fn flyby_resize(width: i32, height: i32) {
    APP.with(|a| {
        if let Some(app) = a.borrow_mut().as_mut() {
            let (wx, wy) = surface(app.fb.program, width.max(1), height.max(1));
            app.fb.resize(wx, wy);
            app.width = width.max(1);
            app.height = height.max(1);
        }
    });
}

/// Run one `DrawScreen` iteration; returns a pointer to `width*height*4`
/// RGBA bytes (valid until the next call).
#[no_mangle]
pub extern "C" fn flyby_frame() -> *const u8 {
    APP.with(|a| {
        let mut guard = a.borrow_mut();
        let Some(app) = guard.as_mut() else {
            return std::ptr::null();
        };
        app.fb.frame(&mut JsClock);
        let r = &app.fb.gfx.r;
        let w = (app.width.min(r.win_x)) as usize;
        let h = (app.height.min(r.win_y)) as usize;
        to_rgba(&r.fb, r.win_x as usize, w, h, &mut app.rgba);
        app.rgba.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn flyby_width() -> i32 {
    APP.with(|a| {
        a.borrow()
            .as_ref()
            .map(|app| app.width.min(app.fb.gfx.r.win_x))
            .unwrap_or(0)
    })
}

#[no_mangle]
pub extern "C" fn flyby_height() -> i32 {
    APP.with(|a| {
        a.borrow()
            .as_ref()
            .map(|app| app.height.min(app.fb.gfx.r.win_y))
            .unwrap_or(0)
    })
}

/// Index of the aircraft in `LoadEmbeddedFile` order (diagnostics).
#[no_mangle]
pub extern "C" fn flyby_aircraft() -> i32 {
    APP.with(|a| {
        a.borrow()
            .as_ref()
            .map(|app| app.fb.current_aircraft() as i32)
            .unwrap_or(-1)
    })
}

/// Index of the maneuver (`acro`) of the current show (diagnostics).
#[no_mangle]
pub extern "C" fn flyby_maneuver() -> i32 {
    APP.with(|a| {
        a.borrow()
            .as_ref()
            .map(|app| app.fb.current_maneuver() as i32)
            .unwrap_or(-1)
    })
}
