//! Glyph cache over the embedded Tahoma face (Wine's metric-compatible
//! Tahoma replacement, as Microsoft's Tahoma cannot be redistributed); VGUI
//! used Tahoma throughout.  Glyphs are rasterised by `fontdue` on first use
//! and kept as 8-bit coverage masks.  Wine's bold Tahoma only has regular
//! outlines (it targets bitmap rendering), so bold is synthesised from the
//! regular outlines by widening strokes, as FreeType's emboldening does.

use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};

const REGULAR: &[u8] = include_bytes!("../../assets/fonts/WineTahoma.ttf");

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
    font: Font,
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
            font: Font::from_bytes(REGULAR, FontSettings::default()).expect("embedded font"),
            cache: HashMap::new(),
        }
    }

    fn font(&self, _f: Face) -> &Font {
        &self.font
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
            let (mut m, mut cov) = self.font.rasterize(ch, key.2 as f32 / 4.0);
            if f == Face::Bold {
                (m, cov) = embolden(m, &cov, key.2 as f32 / 4.0);
            }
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

/// Stroke widening for synthetic bold: each row of the coverage mask is
/// dilated to the right by `px / 14` pixels (fractional last step), and the
/// advance grows by the same amount.
fn embolden(m: Metrics, cov: &[u8], px: f32) -> (Metrics, Vec<u8>) {
    let s = (px / 14.0).max(0.6);
    let whole = s.floor() as usize;
    let frac = s - whole as f32;
    let extra = whole + usize::from(frac > 0.0);
    if m.width == 0 || extra == 0 {
        return (m, cov.to_vec());
    }
    let nw = m.width + extra;
    let mut out = vec![0u8; nw * m.height];
    for y in 0..m.height {
        let src = &cov[y * m.width..(y + 1) * m.width];
        let dst = &mut out[y * nw..(y + 1) * nw];
        for x in 0..nw {
            let at = |i: isize| -> f32 {
                if i >= 0 && (i as usize) < m.width {
                    src[i as usize] as f32
                } else {
                    0.0
                }
            };
            let mut v = 0.0f32;
            for k in 0..=whole {
                v = v.max(at(x as isize - k as isize));
            }
            if frac > 0.0 {
                v = v.max(at(x as isize - whole as isize - 1) * frac);
            }
            dst[x] = v as u8;
        }
    }
    let mut nm = m;
    nm.width = nw;
    nm.advance_width += s;
    (nm, out)
}
