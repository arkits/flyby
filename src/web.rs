//! Browser entry points.  The module is a plain `wasm32-unknown-unknown`
//! cdylib with a C ABI so it needs no JS binding generator: `web/flyby2.js`
//! instantiates it, supplies `env.flyby_now_ms` (the `clock()` source),
//! forwards keyboard / mouse input and blits the RGBA frame returned by
//! `flyby_frame` into a canvas.
//!
//! The app is the screensaver inside the engine shell (`src/engine`): main
//! menu, options, developer console, FPS / performance / telemetry HUD.
//! Settings are console commands; the page keeps them in `localStorage`.

use std::cell::RefCell;

use crate::engine::{Engine, Input};

extern "C" {
    /// Milliseconds since page start (`performance.now()`).
    fn flyby_now_ms() -> f64;
}

struct App {
    engine: Engine,
    input: Input,
    rgba: Vec<u8>,
    tiff: Vec<u8>,
    /// Scratch buffer the page writes strings into (`flyby_alloc`).
    inbox: Vec<u8>,
    config: Vec<u8>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(default: R, f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| a.borrow_mut().as_mut().map(f).unwrap_or(default))
}

/// Start for a `width`x`height` screen with `rand()` seed `seed`; `menu`
/// non-zero opens the main menu.
#[no_mangle]
pub extern "C" fn flyby_init(width: i32, height: i32, seed: u32, menu: i32) {
    let (width, height) = (width.max(1) as usize, height.max(1) as usize);
    let mut engine = Engine::new(width, height, seed, Box::new(|| unsafe { flyby_now_ms() }));
    engine.can_quit = false;
    engine.set_menu(menu != 0);
    // The T key's "TIFF FILE NAME" dialog; the page downloads the file.
    engine.fb.save_dialog_answer = Some("flyby.tif".to_string());
    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            engine,
            input: Input::default(),
            rgba: Vec::new(),
            tiff: Vec::new(),
            inbox: Vec::new(),
            config: Vec::new(),
        })
    });
}

/// Device pixels per CSS pixel (the canvas is sized in device pixels).
#[no_mangle]
pub extern "C" fn flyby_set_dpr(dpr: f64) {
    with_app((), |app| app.engine.set_device_pixel_ratio(dpr));
}

/// A buffer of `len` bytes for the page to write a UTF-8 string into.
#[no_mangle]
pub extern "C" fn flyby_alloc(len: i32) -> *mut u8 {
    with_app(std::ptr::null_mut(), |app| {
        app.inbox = vec![0; len.max(0) as usize];
        app.inbox.as_mut_ptr()
    })
}

/// Run the console commands in the `flyby_alloc` buffer (a config file or
/// URL options).  `quiet` non-zero does not mark the config as changed.
#[no_mangle]
pub extern "C" fn flyby_exec(len: i32, quiet: i32) {
    with_app((), |app| {
        let n = (len.max(0) as usize).min(app.inbox.len());
        let text = String::from_utf8_lossy(&app.inbox[..n]).into_owned();
        app.engine.exec(&text);
        if quiet != 0 {
            app.engine.take_config();
        }
    });
}

/// The config text if settings changed since the last call (else length 0).
#[no_mangle]
pub extern "C" fn flyby_config() -> *const u8 {
    with_app(std::ptr::null(), |app| {
        app.config = app.engine.take_config().map(String::into_bytes).unwrap_or_default();
        app.config.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn flyby_config_len() -> i32 {
    with_app(0, |app| app.config.len() as i32)
}

/// Smoke style: 1 ribbon (default), 2 wire, 4 trail, 8 solid (`ARS_*SMOKE`).
#[no_mangle]
pub extern "C" fn flyby_set_smoke(ty: i32) {
    let name = match ty {
        2 => "wire",
        4 => "trail",
        8 => "solid",
        _ => "ribbon",
    };
    with_app((), |app| {
        app.engine.exec(&format!("smoke_style {name}"));
        app.engine.take_config();
    });
}

/// Speed-up factor (at least 1), the standalone app's first argument.
#[no_mangle]
pub extern "C" fn flyby_set_timescale(x: f64) {
    with_app((), |app| app.engine.set_legacy_timescale(x));
}

/// A key press with Windows virtual-key code `vk`.
#[no_mangle]
pub extern "C" fn flyby_key(vk: u32) {
    with_app((), |app| app.input.keys.push(vk));
}

/// A typed character (Unicode scalar value).
#[no_mangle]
pub extern "C" fn flyby_char(c: u32) {
    with_app((), |app| {
        if let Some(ch) = char::from_u32(c) {
            app.input.text.push(ch);
        }
    });
}

/// Pointer position in canvas pixels.
#[no_mangle]
pub extern "C" fn flyby_pointer(x: f32, y: f32) {
    with_app((), |app| app.input.pointer = (x, y));
}

/// Primary button down (1) or up (0).
#[no_mangle]
pub extern "C" fn flyby_button(down: i32) {
    with_app((), |app| {
        let d = down != 0;
        if d && !app.input.down {
            app.input.pressed = true;
        }
        if !d && app.input.down {
            app.input.released = true;
        }
        app.input.down = d;
    });
}

/// Wheel movement in lines (positive = scroll down).
#[no_mangle]
pub extern "C" fn flyby_wheel(lines: f32) {
    with_app((), |app| app.input.wheel += lines);
}

/// 1 while a menu or the console wants the mouse cursor.
#[no_mangle]
pub extern "C" fn flyby_wants_cursor() -> i32 {
    with_app(0, |app| app.engine.wants_cursor() as i32)
}

/// `fps_max` (0 = display rate).
#[no_mangle]
pub extern "C" fn flyby_fps_max() -> i32 {
    with_app(0, |app| app.engine.fps_max() as i32)
}

/// The next TIFF written by the T key (`flyby_tiff_len` bytes, possibly 0).
#[no_mangle]
pub extern "C" fn flyby_tiff() -> *const u8 {
    with_app(std::ptr::null(), |app| {
        app.tiff = app
            .engine
            .take_rendered()
            .pop()
            .map(|(_, data)| data)
            .unwrap_or_default();
        app.tiff.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn flyby_tiff_len() -> i32 {
    with_app(0, |app| app.tiff.len() as i32)
}

/// The canvas changed size.
#[no_mangle]
pub extern "C" fn flyby_resize(width: i32, height: i32) {
    with_app((), |app| {
        app.engine.resize(width.max(1) as usize, height.max(1) as usize)
    });
}

/// Run one frame; returns a pointer to `width*height*4` RGBA bytes (valid
/// until the next call).
#[no_mangle]
pub extern "C" fn flyby_frame() -> *const u8 {
    with_app(std::ptr::null(), |app| {
        let input = std::mem::take(&mut app.input);
        app.input.down = input.down;
        app.input.pointer = input.pointer;
        let px = app.engine.frame(&input);
        app.rgba.resize(px.len() * 4, 0);
        for (d, &c) in app.rgba.chunks_exact_mut(4).zip(px) {
            d[0] = (c >> 16) as u8;
            d[1] = (c >> 8) as u8;
            d[2] = c as u8;
            d[3] = 255;
        }
        app.rgba.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn flyby_width() -> i32 {
    with_app(0, |app| app.engine.size().0 as i32)
}

#[no_mangle]
pub extern "C" fn flyby_height() -> i32 {
    with_app(0, |app| app.engine.size().1 as i32)
}

/// Index of the aircraft in `LoadEmbeddedFile` order (diagnostics).
#[no_mangle]
pub extern "C" fn flyby_aircraft() -> i32 {
    with_app(-1, |app| app.engine.fb.current_aircraft() as i32)
}

/// Index of the maneuver (`acro`) of the current show (diagnostics).
#[no_mangle]
pub extern "C" fn flyby_maneuver() -> i32 {
    with_app(-1, |app| app.engine.fb.current_maneuver() as i32)
}
