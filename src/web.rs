//! Browser entry points (wasm-bindgen).  `web/flyby2.js` creates a
//! [`WebApp`], tries [`create_gpu`] on the canvas (WebGPU, else WebGL2) and
//! falls back to copying [`WebApp::rgba_ptr`] into a 2D canvas when no GPU
//! is available.  It forwards keyboard / mouse input and stores the
//! settings in `localStorage`.
//!
//! The app is the screensaver inside the engine shell (`src/engine`).

use wasm_bindgen::prelude::*;

use crate::engine::{Engine, Input};

/// The threaded build's `initThreadPool(n)` (rayon on Web Workers).
#[cfg(feature = "wasm-threads")]
#[allow(unused_imports)] // links the export; the module itself is private
pub use wasm_bindgen_rayon::init_thread_pool;

/// Worker threads the CPU image stages use (1 in the single-threaded build).
#[wasm_bindgen]
pub fn thread_count() -> usize {
    crate::par::threads()
}
use crate::gpu::Gpu;

/// A GPU device bound to the page's canvas.
#[wasm_bindgen]
pub struct GpuHandle(Gpu);

async fn gpu_for(
    target: wgpu::SurfaceTarget<'static>,
    width: u32,
    height: u32,
    webgl_only: bool,
) -> Result<GpuHandle, JsValue> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = if webgl_only {
        wgpu::Backends::GL
    } else {
        wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL
    };
    let instance = wgpu::util::new_instance_with_webgpu_detection(desc).await;
    let surface = instance
        .create_surface(target)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    Gpu::new(&instance, surface, width, height)
        .await
        .map(GpuHandle)
        .map_err(|e| JsValue::from_str(&e))
}

/// Create the GPU back end for `canvas` (`width`x`height` device pixels).
/// Rejects when neither WebGPU nor WebGL2 is usable; `webgl_only` skips
/// WebGPU.
#[wasm_bindgen]
pub async fn create_gpu(
    canvas: web_sys::HtmlCanvasElement,
    width: u32,
    height: u32,
    webgl_only: bool,
) -> Result<GpuHandle, JsValue> {
    gpu_for(wgpu::SurfaceTarget::Canvas(canvas), width, height, webgl_only).await
}

/// The same for an `OffscreenCanvas` (rendering in a web worker).
#[wasm_bindgen]
pub async fn create_gpu_offscreen(
    canvas: web_sys::OffscreenCanvas,
    width: u32,
    height: u32,
    webgl_only: bool,
) -> Result<GpuHandle, JsValue> {
    gpu_for(wgpu::SurfaceTarget::OffscreenCanvas(canvas), width, height, webgl_only).await
}

/// `performance` of the window or of the worker this runs in.
fn performance() -> Option<web_sys::Performance> {
    js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("performance"))
        .ok()
        .and_then(|p| p.dyn_into::<web_sys::Performance>().ok())
}

#[wasm_bindgen]
pub struct WebApp {
    engine: Engine,
    input: Input,
    gpu: Option<Gpu>,
    rgba: Vec<u8>,
}

#[wasm_bindgen]
impl WebApp {
    /// Start for a `width`x`height` canvas with `rand()` seed `seed`; `menu`
    /// opens the main menu.
    #[wasm_bindgen(constructor)]
    pub fn new(width: u32, height: u32, seed: u32, menu: bool) -> WebApp {
        let perf = performance();
        let now = Box::new(move || perf.as_ref().map(|p| p.now()).unwrap_or(0.0));
        let mut engine = Engine::new(width.max(1) as usize, height.max(1) as usize, seed, now);
        engine.can_quit = false;
        engine.set_menu(menu);
        // The T key's "TIFF FILE NAME" dialog; the page downloads the file.
        engine.fb.save_dialog_answer = Some("flyby.tif".to_string());
        WebApp {
            engine,
            input: Input::default(),
            gpu: None,
            rgba: Vec::new(),
        }
    }

    /// Use the GPU back end from [`create_gpu`].
    pub fn attach_gpu(&mut self, gpu: GpuHandle) {
        self.engine.gpu_available = true;
        self.engine.gpu_info = format!("{} ({})", gpu.0.adapter_name, gpu.0.backend);
        self.gpu = Some(gpu.0);
    }

    /// "BrowserWebGpu", "Gl" or "" (2D canvas).
    pub fn backend(&self) -> String {
        self.gpu.as_ref().map(|g| g.backend.clone()).unwrap_or_default()
    }

    /// Run console commands (a config file, URL options).  `quiet` does not
    /// mark the config as changed.
    pub fn exec(&mut self, text: &str, quiet: bool) {
        self.engine.exec(text);
        if quiet {
            self.engine.take_config();
        }
    }

    /// Run the saved config.  Returns the config to save again when an old
    /// one had its key bindings upgraded, otherwise an empty string.
    pub fn load_config(&mut self, text: &str) -> String {
        let upgraded = self.engine.load_config(text);
        let saved = self.engine.take_config();
        if upgraded {
            saved.unwrap_or_default()
        } else {
            String::new()
        }
    }

    /// Speed-up factor (at least 1), the standalone app's first argument.
    pub fn set_timescale(&mut self, x: f64) {
        self.engine.set_legacy_timescale(x);
    }

    /// A key press with Windows virtual-key code `vk`.
    pub fn key(&mut self, vk: u32) {
        self.input.keys.push(vk);
    }

    /// A key release (ends held `+` commands such as `+pitchup`).
    pub fn key_up(&mut self, vk: u32) {
        self.input.keys_up.push(vk);
    }

    /// A glTF model dropped on the page (`.glb`, or `.gltf` with embedded
    /// buffers): it replaces the aircraft flying now.
    pub fn load_model(&mut self, name: &str, bytes: &[u8]) {
        self.engine.load_model(name, bytes, &|_| None, None);
    }

    /// A detailed aircraft (`assets/models/NAME.glb`, served from
    /// `web/models/`), fetched after start-up; used with the GPU renderer
    /// (`r_detailmodels`).
    pub fn add_detail_model(&mut self, name: &str, bytes: Vec<u8>) {
        self.engine.add_detail_model(name, bytes);
    }

    /// The names of the detailed aircraft the page should fetch.
    pub fn detail_models(&self) -> Vec<String> {
        crate::engine::model::DETAIL.iter().map(|s| s.to_string()).collect()
    }

    /// Aerial photograph `layer` (0 near, 1 far, 2 close; `assets/terrain/`), decoded
    /// by the page to `side`-square RGBA.  They are fetched after start-up so
    /// the download stays small; the terrain shows flat colour until then.
    pub fn set_aerial_photo(&mut self, layer: u32, side: u32, rgba: Vec<u8>) {
        if let Some(scene) = self.gpu.as_mut().and_then(|g| g.scene.as_mut()) {
            scene.set_aerial_photo(layer as usize, side, rgba);
        }
    }

    /// The page lost focus: release every held key.
    pub fn blur(&mut self) {
        self.input.focus_lost = true;
    }

    /// The first gamepad (W3C standard mapping), or none (`connected`
    /// false).  Sticks -1..1, triggers 0..1, `buttons` the `PAD_*` bits.
    #[allow(clippy::too_many_arguments)]
    pub fn pad(&mut self, connected: bool, lx: f32, ly: f32, rx: f32, ry: f32, lt: f32, rt: f32, buttons: u32) {
        self.input.pad = connected.then_some(crate::engine::game::Pad {
            lx,
            ly,
            rx,
            ry,
            lt,
            rt,
            buttons,
        });
    }

    /// Typed text.
    pub fn text(&mut self, s: &str) {
        self.input.text.push_str(s);
    }

    /// Pointer position in canvas pixels.
    pub fn pointer(&mut self, x: f32, y: f32) {
        self.input.pointer = (x, y);
    }

    /// Primary button down or up.
    pub fn button(&mut self, down: bool) {
        if down && !self.input.down {
            self.input.pressed = true;
        }
        if !down && self.input.down {
            self.input.released = true;
        }
        self.input.down = down;
    }

    /// Wheel movement in lines (positive = scroll down).
    pub fn wheel(&mut self, lines: f32) {
        self.input.wheel += lines;
    }

    pub fn wants_cursor(&self) -> bool {
        self.engine.wants_cursor()
    }

    pub fn fps_max(&self) -> u32 {
        self.engine.fps_max()
    }

    /// The canvas changed size (device pixels).
    pub fn resize(&mut self, width: u32, height: u32) {
        let (w, h) = (width.max(1), height.max(1));
        self.engine.resize(w as usize, h as usize);
        if let Some(g) = &mut self.gpu {
            g.resize(w, h);
        }
    }

    /// The display's `devicePixelRatio` (sizes the UI in CSS pixels).
    pub fn set_pixel_ratio(&mut self, r: f32) {
        self.engine.set_pixel_ratio(r);
    }

    /// Run one frame.  Returns true if it was presented on the GPU;
    /// otherwise the page copies [`WebApp::rgba_ptr`] into a 2D canvas.
    pub fn frame(&mut self) -> bool {
        let input = std::mem::take(&mut self.input);
        self.input.down = input.down;
        self.input.pointer = input.pointer;
        self.input.pad = input.pad;
        self.engine.frame(&input);
        let (w, h) = self.engine.size();
        if let Some(g) = &mut self.gpu {
            match self.engine.gpu_scene() {
                Some(scene) => {
                    let post = self.engine.gpu_post();
                    g.present_scene(
                        scene,
                        self.engine.pixels(),
                        w as u32,
                        h as u32,
                        self.engine.overlay_dirty(),
                        &post,
                    );
                }
                None => g.present_software(self.engine.pixels(), w as u32, h as u32),
            }
            return true;
        }
        let px = self.engine.pixels();
        self.rgba.resize(px.len() * 4, 0);
        for (d, &c) in self.rgba.chunks_exact_mut(4).zip(px) {
            d[0] = (c >> 16) as u8;
            d[1] = (c >> 8) as u8;
            d[2] = c as u8;
            d[3] = 255;
        }
        false
    }

    /// RGBA bytes of the last software frame (`width*height*4`).
    pub fn rgba_ptr(&self) -> *const u8 {
        self.rgba.as_ptr()
    }

    pub fn width(&self) -> u32 {
        self.engine.size().0 as u32
    }

    pub fn height(&self) -> u32 {
        self.engine.size().1 as u32
    }

    /// The next TIFF written by the T key, if any.
    pub fn take_tiff(&mut self) -> Option<Vec<u8>> {
        self.engine.take_rendered().pop().map(|(_, d)| d)
    }

    /// The config text if settings changed since the last call.
    /// This frame's sound mix for the page's WebAudio graph:
    /// `[master, wind, voices...]`, 6 floats per voice (see `audio::Mix`).
    pub fn audio(&self) -> Vec<f32> {
        self.engine.audio.to_array()
    }

    pub fn take_config(&mut self) -> Option<String> {
        self.engine.take_config()
    }
}
