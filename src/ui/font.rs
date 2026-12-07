//! Glyph cache over the embedded DejaVu Sans faces (a free stand-in for the
//! Verdana/Tahoma look of Source's VGUI).  Glyphs are rasterised by
//! `fontdue` on first use and kept as 8-bit coverage masks.

use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};

const REGULAR: &[u8] = include_bytes!("../../assets/fonts/DejaVuSans.ttf");
const BOLD: &[u8] = include_bytes!("../../assets/fonts/DejaVuSans-Bold.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face {
    Regular,
    Bold,
}

pub struct Glyph {
    pub m: Metrics,
    pub cov: Vec<u8>,
}

pub struct Fonts {
    faces: [Font; 2],
    cache: HashMap<(Face, char, u32), Glyph>,
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

/// Size key in quarter pixels, so nearby float sizes share glyphs.
fn size_key(px: f32) -> u32 {
    (px * 4.0).round().max(4.0) as u32
}

impl Fonts {
    pub fn new() -> Self {
        let load = |b: &[u8]| Font::from_bytes(b, FontSettings::default()).expect("embedded font");
        Fonts {
            faces: [load(REGULAR), load(BOLD)],
            cache: HashMap::new(),
        }
    }

    fn font(&self, f: Face) -> &Font {
        &self.faces[f as usize]
    }

    /// Ascent and descent (positive) in pixels.
    pub fn v_metrics(&self, f: Face, px: f32) -> (f32, f32) {
        match self.font(f).horizontal_line_metrics(px) {
            Some(m) => (m.ascent, -m.descent),
            None => (px * 0.8, px * 0.2),
        }
    }

    pub fn glyph(&mut self, f: Face, ch: char, px: f32) -> &Glyph {
        let key = (f, ch, size_key(px));
        if !self.cache.contains_key(&key) {
            if self.cache.len() > 6000 {
                self.cache.clear();
            }
            let (m, cov) = self.faces[f as usize].rasterize(ch, key.2 as f32 / 4.0);
            self.cache.insert(key, Glyph { m, cov });
        }
        &self.cache[&key]
    }

    pub fn kern(&self, f: Face, a: char, b: char, px: f32) -> f32 {
        self.font(f).horizontal_kern(a, b, px).unwrap_or(0.0)
    }

    /// Advance width of `text` in pixels.
    pub fn measure(&mut self, f: Face, text: &str, px: f32) -> f32 {
        let mut w = 0.0;
        let mut prev = None;
        for ch in text.chars() {
            if let Some(p) = prev {
                w += self.kern(f, p, ch, px);
            }
            w += self.glyph(f, ch, px).m.advance_width;
            prev = Some(ch);
        }
        w
    }
}
