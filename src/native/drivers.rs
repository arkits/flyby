//! What a window drives: the engine shell, or a raw ported program
//! (validation builds of the standalone apps).

use super::args::*;
use super::host::*;
use super::*;

pub(crate) struct EngineDriver {
    pub(crate) engine: Engine,
    pub(crate) tiff: Option<String>,
    pub(crate) tiff_counter: u32,
    pub(crate) save_config: bool,
    pub(crate) timing: (f64, f64),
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
pub(crate) struct RawDriver {
    pub(crate) fb: FlyBy,
    pub(crate) clock: SysClock,
    pub(crate) buf: Vec<u32>,
    pub(crate) size: (usize, usize),
    pub(crate) standalone: bool,
    pub(crate) tiff: Option<String>,
    pub(crate) tiff_counter: u32,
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
