//! Browser entry points.  The module is a plain `wasm32-unknown-unknown`
//! cdylib with a C ABI so it needs no JS binding generator: `web/flyby2.js`
//! instantiates it, supplies `env.flyby_now_ms` (the `clock()` source) and
//! blits the RGBA frame returned by `flyby_frame` into a canvas.
//!
//! The app is the screensaver plus the standalone app's T key (render the
//! scene to a TIFF), smoke styles and time scale.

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
    tiff: Vec<u8>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(default: R, f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| a.borrow_mut().as_mut().map(f).unwrap_or(default))
}

/// Start for a `width`x`height` screen with `rand()` seed `seed`.
#[no_mangle]
pub extern "C" fn flyby_init(width: i32, height: i32, seed: u32) {
    let (width, height) = (width.max(1), height.max(1));
    let (wx, wy) = window_size_for_screen(width, height);
    let mut fb = FlyBy::new(wx, wy, seed);
    // The T key's "TIFF FILE NAME" dialog; the page downloads the file.
    fb.save_dialog_answer = Some("flyby.tif".to_string());
    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            fb,
            width,
            height,
            rgba: Vec::new(),
            tiff: Vec::new(),
        })
    });
}

/// Smoke style: 1 ribbon (default), 2 wire, 4 trail, 8 solid (`ARS_*SMOKE`).
#[no_mangle]
pub extern "C" fn flyby_set_smoke(ty: i32) {
    with_app((), |app| app.fb.set_smoke_type(ty));
}

/// Speed-up factor (at least 1), the standalone app's first argument.
#[no_mangle]
pub extern "C" fn flyby_set_timescale(x: f64) {
    with_app((), |app| app.fb.set_time_scale(x));
}

/// A key press with Windows virtual-key code `vk` (only T does anything).
#[no_mangle]
pub extern "C" fn flyby_key(vk: u32) {
    with_app((), |app| app.fb.key_down(vk));
}

/// The next TIFF written by the T key (`flyby_tiff_len` bytes, possibly 0).
#[no_mangle]
pub extern "C" fn flyby_tiff() -> *const u8 {
    with_app(std::ptr::null(), |app| {
        app.tiff = app.fb.take_rendered().pop().map(|(_, data)| data).unwrap_or_default();
        app.tiff.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn flyby_tiff_len() -> i32 {
    with_app(0, |app| app.tiff.len() as i32)
}

/// Recreate the drawing surface after the canvas changed size.
#[no_mangle]
pub extern "C" fn flyby_resize(width: i32, height: i32) {
    with_app((), |app| {
        let (wx, wy) = window_size_for_screen(width.max(1), height.max(1));
        app.fb.resize(wx, wy);
        app.width = width.max(1);
        app.height = height.max(1);
    });
}

/// Run one `DrawScreen` iteration; returns a pointer to `width*height*4`
/// RGBA bytes (valid until the next call).
#[no_mangle]
pub extern "C" fn flyby_frame() -> *const u8 {
    with_app(std::ptr::null(), |app| {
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
    with_app(0, |app| app.width.min(app.fb.gfx.r.win_x))
}

#[no_mangle]
pub extern "C" fn flyby_height() -> i32 {
    with_app(0, |app| app.height.min(app.fb.gfx.r.win_y))
}

/// Index of the aircraft in `LoadEmbeddedFile` order (diagnostics).
#[no_mangle]
pub extern "C" fn flyby_aircraft() -> i32 {
    with_app(-1, |app| app.fb.current_aircraft() as i32)
}

/// Index of the maneuver (`acro`) of the current show (diagnostics).
#[no_mangle]
pub extern "C" fn flyby_maneuver() -> i32 {
    with_app(-1, |app| app.fb.current_maneuver() as i32)
}
