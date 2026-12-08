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
mod native;
