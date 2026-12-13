//! Cached display faces and a Unicode fallback for console text.
use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};

const REGULAR: &[u8] = include_bytes!("../../assets/fonts/WineTahoma.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face {
    Regular,
    Bold,
    Mono,
    Display,
    Mincho,
}

pub struct Glyph {
    pub m: Metrics,
    pub cov: Vec<u8>,
}

pub struct Fonts {
    faces: [Font; 5],
    fallback: Font,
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
        Fonts {
            faces: [
                include_bytes!("../../assets/fonts/barlowcondensed/BarlowCondensed-Medium.ttf").as_slice(),
                include_bytes!("../../assets/fonts/barlowcondensed/BarlowCondensed-Bold.ttf").as_slice(),
                include_bytes!("../../assets/fonts/sharetechmono/ShareTechMono-Regular.ttf").as_slice(),
                include_bytes!("../../assets/fonts/leaguegothic/LeagueGothic.ttf").as_slice(),
                include_bytes!("../../assets/fonts/shipporimincho/FlightLabels.ttf").as_slice(),
            ]
            .map(|data| Font::from_bytes(data, FontSettings::default()).expect("embedded font")),
            fallback: Font::from_bytes(REGULAR, FontSettings::default()).expect("embedded font"),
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
            let face = self.font(f);
            let font = if face.lookup_glyph_index(ch) == 0 {
                &self.fallback
            } else {
                face
            };
            let (m, cov) = font.rasterize(ch, key.2 as f32 / 4.0);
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
