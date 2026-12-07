//! Browser entry points.  The module is a plain `wasm32-unknown-unknown`
//! cdylib with a C ABI so it needs no JS binding generator: `web/flyby2.js`
//! instantiates it, supplies `env.flyby_now_ms` (the `clock()` source) and
//! blits the RGBA frame returned by `flyby_frame` into a canvas.

use std::cell::RefCell;

use crate::flyby::{window_size_for_screen, Clock, FlyBy};
use crate::present::to_rgba;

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
        })
    });
}

/// Recreate the drawing surface after the canvas changed size.
#[no_mangle]
pub extern "C" fn flyby_resize(width: i32, height: i32) {
    APP.with(|a| {
        if let Some(app) = a.borrow_mut().as_mut() {
            let (wx, wy) = window_size_for_screen(width.max(1), height.max(1));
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
