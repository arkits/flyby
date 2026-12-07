//! A small software painter for the engine UI: alpha-blended rectangles,
//! rounded panels, bevels, gradients, polygons and text over a 0x00RRGGBB
//! frame.  Callers work in logical pixels; `scale` maps them to the frame.

use super::font::{Face, Fonts};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Rgba(r, g, b, 255)
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Rgba(self.0, self.1, self.2, a)
    }

    pub fn mul_alpha(self, f: f32) -> Self {
        Rgba(
            self.0,
            self.1,
            self.2,
            (self.3 as f32 * f.clamp(0.0, 1.0)).round() as u8,
        )
    }

    /// Linear mix towards `o` by `t` (0..1), alpha included.
    pub fn lerp(self, o: Rgba, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgba(m(self.0, o.0), m(self.1, o.1), m(self.2, o.2), m(self.3, o.3))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }

    pub fn contains(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }

    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// `x / 255` for `x` in `0..=65025`, rounded.
#[inline]
fn div255(x: u32) -> u32 {
    let x = x + 128;
    (x + (x >> 8)) >> 8
}

/// Blend colour `c` (with its alpha scaled by coverage `cov`, 0..255) over `dst`.
#[inline]
pub fn blend(dst: u32, c: Rgba, cov: u32) -> u32 {
    let a = div255(c.3 as u32 * cov);
    if a == 0 {
        return dst;
    }
    if a >= 255 {
        return 0xff00_0000 | ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | c.2 as u32;
    }
    Span::new(c, a).apply(dst)
}

/// A colour with a fixed alpha, pre-multiplied for blending many pixels.
#[derive(Clone, Copy)]
struct Span {
    r: u32,
    g: u32,
    b: u32,
    a: u32,
    ia: u32,
}

impl Span {
    #[inline]
    fn new(c: Rgba, a: u32) -> Self {
        Span {
            r: c.0 as u32 * a,
            g: c.1 as u32 * a,
            b: c.2 as u32 * a,
            a: a * 255,
            ia: 255 - a,
        }
    }

    #[inline]
    fn apply(&self, d: u32) -> u32 {
        let r = div255(((d >> 16) & 255) * self.ia + self.r);
        let g = div255(((d >> 8) & 255) * self.ia + self.g);
        let b = div255((d & 255) * self.ia + self.b);
        // Pixels are premultiplied: colour and alpha both use "over", so
        // drawing on a transparent overlay (alpha 0) yields premultiplied
        // RGBA for the GPU compositor, and opaque frames stay opaque.
        let a = div255((d >> 24) * self.ia + self.a);
        (a << 24) | (r << 16) | (g << 8) | b
    }
}

/// Plot one pixel with coverage, honouring `clip`.
#[inline]
fn plot_into(px: &mut [u32], w: i32, clip: (i32, i32, i32, i32), x: i32, y: i32, c: Rgba, cov: u32) {
    let (cx0, cy0, cx1, cy1) = clip;
    if x >= cx0 && x < cx1 && y >= cy0 && y < cy1 {
        let i = y as usize * w as usize + x as usize;
        px[i] = blend(px[i], c, cov);
    }
}

pub struct Canvas<'a> {
    pub px: &'a mut [u32],
    /// Frame size in device pixels.
    pub w: i32,
    pub h: i32,
    /// Device pixels per logical pixel.
    pub scale: f32,
    /// Global opacity multiplier for everything drawn (fades).
    pub opacity: f32,
    pub fonts: &'a mut Fonts,
    clip: (i32, i32, i32, i32),
    /// Bounding box (x0, y0, x1, y1) of every pixel written so far; empty
    /// when x0 >= x1.  The GPU compositor uploads only this part of the
    /// overlay.
    pub dirty: (i32, i32, i32, i32),
}

/// A box of device pixels: x0, y0, x1, y1 (exclusive).
pub type DirtyBox = (i32, i32, i32, i32);

/// An empty dirty box.
pub const NO_DIRTY: DirtyBox = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);

/// Grow `dirty` by box `b` clipped to `clip`.
#[inline]
fn mark_box(dirty: &mut (i32, i32, i32, i32), clip: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) {
    let (x0, y0, x1, y1) = (b.0.max(clip.0), b.1.max(clip.1), b.2.min(clip.2), b.3.min(clip.3));
    if x0 < x1 && y0 < y1 {
        *dirty = union_box(*dirty, (x0, y0, x1, y1));
    }
}

/// The smallest box holding both `a` and `b`.
pub fn union_box(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

impl<'a> Canvas<'a> {
    pub fn new(px: &'a mut [u32], w: i32, h: i32, scale: f32, fonts: &'a mut Fonts) -> Self {
        Canvas {
            px,
            w,
            h,
            scale,
            opacity: 1.0,
            fonts,
            clip: (0, 0, w, h),
            dirty: NO_DIRTY,
        }
    }

    /// Record that device pixels [x0,x1)x[y0,y1) (clipped) may change.
    #[inline]
    fn mark(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        mark_box(&mut self.dirty, self.clip, (x0, y0, x1, y1));
    }

    /// Logical size of the frame.
    pub fn size(&self) -> (f32, f32) {
        (self.w as f32 / self.scale, self.h as f32 / self.scale)
    }

    #[inline]
    fn d(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    /// Restrict drawing to `r` (logical); `None` resets.
    pub fn set_clip(&mut self, r: Option<Rect>) {
        self.clip = match r {
            None => (0, 0, self.w, self.h),
            Some(r) => (
                self.d(r.x).max(0),
                self.d(r.y).max(0),
                self.d(r.right()).min(self.w),
                self.d(r.bottom()).min(self.h),
            ),
        };
    }

    #[inline]
    fn col(&self, c: Rgba) -> Rgba {
        if self.opacity >= 1.0 {
            c
        } else {
            c.mul_alpha(self.opacity)
        }
    }

    /// Fill device-pixel span [x0,x1)x[y0,y1).
    fn fill_dev(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgba) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        let (x0, y0, x1, y1) = (x0.max(cx0), y0.max(cy0), x1.min(cx1), y1.min(cy1));
        if x0 >= x1 || y0 >= y1 || c.3 == 0 {
            return;
        }
        self.mark(x0, y0, x1, y1);
        let w = self.w as usize;
        let (x0, x1) = (x0 as usize, x1 as usize);
        if c.3 == 255 {
            let v = 0xff00_0000 | ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | c.2 as u32;
            for y in y0..y1 {
                self.px[y as usize * w + x0..y as usize * w + x1].fill(v);
            }
            return;
        }
        let span = Span::new(c, c.3 as u32);
        for y in y0..y1 {
            for p in &mut self.px[y as usize * w + x0..y as usize * w + x1] {
                *p = span.apply(*p);
            }
        }
    }

    #[inline]
    fn plot(&mut self, x: i32, y: i32, c: Rgba, cov: u32) {
        self.mark(x, y, x + 1, y + 1);
        plot_into(self.px, self.w, self.clip, x, y, c, cov);
    }

    /// A soft drop shadow around `r`, drawn only outside it (the caller
    /// fills `r` itself), so its cost is proportional to the perimeter.
    pub fn drop_shadow(&mut self, r: Rect, rad: f32, layers: i32) {
        let saved = self.clip;
        let ext = layers as f32 * 2.0 + 8.0;
        let bands = [
            Rect::new(r.x - ext, r.y - ext, r.w + 2.0 * ext, ext + rad),
            Rect::new(r.x - ext, r.bottom() - rad, r.w + 2.0 * ext, ext + rad),
            Rect::new(r.x - ext, r.y + rad, ext + rad, r.h - 2.0 * rad),
            Rect::new(r.right() - rad, r.y + rad, ext + rad, r.h - 2.0 * rad),
        ];
        for b in bands {
            let (bx0, by0, bx1, by1) = (self.d(b.x), self.d(b.y), self.d(b.right()), self.d(b.bottom()));
            self.clip = (bx0.max(saved.0), by0.max(saved.1), bx1.min(saved.2), by1.min(saved.3));
            for i in 1..=layers {
                let d = i as f32 * 2.0;
                self.fill_round(
                    Rect::new(r.x - d + 4.0, r.y - d + 6.0, r.w + 2.0 * d, r.h + 2.0 * d),
                    rad + d,
                    Rgba(0, 0, 0, 18),
                );
            }
        }
        self.clip = saved;
    }

    pub fn fill(&mut self, r: Rect, c: Rgba) {
        let c = self.col(c);
        let (x0, y0, x1, y1) = (self.d(r.x), self.d(r.y), self.d(r.right()), self.d(r.bottom()));
        self.fill_dev(x0, y0, x1, y1, c);
    }

    /// A rectangle with anti-aliased rounded corners of radius `rad`.
    pub fn fill_round(&mut self, r: Rect, rad: f32, c: Rgba) {
        let c = self.col(c);
        let (x0, y0, x1, y1) = (self.d(r.x), self.d(r.y), self.d(r.right()), self.d(r.bottom()));
        let rd = (rad * self.scale)
            .min((x1 - x0) as f32 / 2.0)
            .min((y1 - y0) as f32 / 2.0);
        let ri = rd.ceil() as i32;
        if ri <= 0 {
            self.fill_dev(x0, y0, x1, y1, c);
            return;
        }
        // middle band and side bands without corners
        self.fill_dev(x0, y0 + ri, x1, y1 - ri, c);
        self.fill_dev(x0 + ri, y0, x1 - ri, y0 + ri, c);
        self.fill_dev(x0 + ri, y1 - ri, x1 - ri, y1, c);
        // corners
        let corners = [
            (x0, y0, x0 as f32 + rd, y0 as f32 + rd),
            (x1 - ri, y0, x1 as f32 - rd, y0 as f32 + rd),
            (x0, y1 - ri, x0 as f32 + rd, y1 as f32 - rd),
            (x1 - ri, y1 - ri, x1 as f32 - rd, y1 as f32 - rd),
        ];
        for (sx, sy, cx, cy) in corners {
            for y in sy..sy + ri {
                for x in sx..sx + ri {
                    let dx = x as f32 + 0.5 - cx;
                    let dy = y as f32 + 0.5 - cy;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let cov = (rd - dist + 0.5).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        self.plot(x, y, c, (cov * 255.0) as u32);
                    }
                }
            }
        }
    }

    /// One-device-pixel outline.
    pub fn outline(&mut self, r: Rect, c: Rgba) {
        let c = self.col(c);
        let (x0, y0, x1, y1) = (self.d(r.x), self.d(r.y), self.d(r.right()), self.d(r.bottom()));
        let t = self.scale.round().max(1.0) as i32;
        self.fill_dev(x0, y0, x1, y0 + t, c);
        self.fill_dev(x0, y1 - t, x1, y1, c);
        self.fill_dev(x0, y0 + t, x0 + t, y1 - t, c);
        self.fill_dev(x1 - t, y0 + t, x1, y1 - t, c);
    }

    /// VGUI bevel: `tl` on the top and left edges, `br` on the bottom and right.
    pub fn bevel(&mut self, r: Rect, tl: Rgba, br: Rgba) {
        let (tl, br) = (self.col(tl), self.col(br));
        let (x0, y0, x1, y1) = (self.d(r.x), self.d(r.y), self.d(r.right()), self.d(r.bottom()));
        let t = self.scale.round().max(1.0) as i32;
        self.fill_dev(x0, y0, x1 - t, y0 + t, tl);
        self.fill_dev(x0, y0 + t, x0 + t, y1 - t, tl);
        self.fill_dev(x0, y1 - t, x1, y1, br);
        self.fill_dev(x1 - t, y0, x1, y1 - t, br);
    }

    pub fn hline(&mut self, x: f32, y: f32, w: f32, c: Rgba) {
        let t = 1.0 / self.scale * self.scale.round().max(1.0);
        self.fill(Rect::new(x, y, w, t), c);
    }

    pub fn vline(&mut self, x: f32, y: f32, h: f32, c: Rgba) {
        let t = 1.0 / self.scale * self.scale.round().max(1.0);
        self.fill(Rect::new(x, y, t, h), c);
    }

    /// Vertical gradient from `top` to `bottom`.
    pub fn gradient_v(&mut self, r: Rect, top: Rgba, bottom: Rgba) {
        let (x0, y0, x1, y1) = (self.d(r.x), self.d(r.y), self.d(r.right()), self.d(r.bottom()));
        let n = (y1 - y0).max(1) as f32;
        for y in y0..y1 {
            let c = self.col(top.lerp(bottom, (y - y0) as f32 / n));
            self.fill_dev(x0, y, x1, y + 1, c);
        }
    }

    /// Horizontal gradient from `left` to `right`.
    pub fn gradient_h(&mut self, r: Rect, left: Rgba, right: Rgba) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        let (x0, y0, x1, y1) = (self.d(r.x), self.d(r.y), self.d(r.right()), self.d(r.bottom()));
        let n = (x1 - x0).max(1) as f32;
        let (xa, xb) = (x0.max(cx0), x1.min(cx1));
        if xa >= xb {
            return;
        }
        let spans: Vec<Span> = (xa..xb)
            .map(|x| {
                let c = self.col(left.lerp(right, (x - x0) as f32 / n));
                Span::new(c, c.3 as u32)
            })
            .collect();
        self.mark(xa, y0, xb, y1);
        let w = self.w as usize;
        for y in y0.max(cy0)..y1.min(cy1) {
            let row = &mut self.px[y as usize * w + xa as usize..y as usize * w + xb as usize];
            for (p, s) in row.iter_mut().zip(&spans) {
                *p = s.apply(*p);
            }
        }
    }

    /// Fill only the parts of a rounded rectangle within `band` of its edge.
    pub fn fill_round_edge(&mut self, r: Rect, rad: f32, band: f32, c: Rgba) {
        let saved = self.clip;
        let bands = [
            Rect::new(r.x, r.y, r.w, band),
            Rect::new(r.x, r.bottom() - band, r.w, band),
            Rect::new(r.x, r.y + band, band, r.h - 2.0 * band),
            Rect::new(r.right() - band, r.y + band, band, r.h - 2.0 * band),
        ];
        for b in bands {
            let (bx0, by0, bx1, by1) = (self.d(b.x), self.d(b.y), self.d(b.right()), self.d(b.bottom()));
            self.clip = (bx0.max(saved.0), by0.max(saved.1), bx1.min(saved.2), by1.min(saved.3));
            self.fill_round(r, rad, c);
        }
        self.clip = saved;
    }

    /// Anti-aliased convex/concave polygon (4x4 supersampled; small shapes).
    pub fn fill_poly(&mut self, pts: &[(f32, f32)], c: Rgba) {
        if pts.len() < 3 {
            return;
        }
        let c = self.col(c);
        let p: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (x * self.scale, y * self.scale)).collect();
        let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in &p {
            minx = minx.min(x);
            miny = miny.min(y);
            maxx = maxx.max(x);
            maxy = maxy.max(y);
        }
        let inside = |sx: f32, sy: f32| {
            let mut c = false;
            let mut j = p.len() - 1;
            for i in 0..p.len() {
                let (xi, yi) = p[i];
                let (xj, yj) = p[j];
                if (yi > sy) != (yj > sy) && sx < (xj - xi) * (sy - yi) / (yj - yi) + xi {
                    c = !c;
                }
                j = i;
            }
            c
        };
        for y in miny.floor() as i32..maxy.ceil() as i32 {
            for x in minx.floor() as i32..maxx.ceil() as i32 {
                let mut n = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        if inside(x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0) {
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    self.plot(x, y, c, n * 255 / 16);
                }
            }
        }
    }

    /// A thick anti-aliased line segment.
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Rgba) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (nx, ny) = (-dy / len * width / 2.0, dx / len * width / 2.0);
        self.fill_poly(
            &[
                (a.0 + nx, a.1 + ny),
                (b.0 + nx, b.1 + ny),
                (b.0 - nx, b.1 - ny),
                (a.0 - nx, a.1 - ny),
            ],
            c,
        );
    }

    pub fn line_height(&self, face: Face, size: f32) -> f32 {
        let (a, d) = self.fonts.v_metrics(face, size * self.scale);
        (a + d) / self.scale
    }

    pub fn measure(&mut self, text: &str, face: Face, size: f32) -> f32 {
        self.fonts.measure(face, text, size * self.scale) / self.scale
    }

    /// Draw `text` with its top-left at (`x`,`y`); returns the logical width.
    pub fn text(&mut self, x: f32, y: f32, text: &str, face: Face, size: f32, c: Rgba) -> f32 {
        self.text_dev(x, y, text, face, size, c, 0)
    }

    /// Text with a soft halo (the HL2 HUD's glow) `radius` device pixels wide.
    pub fn text_glow(&mut self, x: f32, y: f32, text: &str, face: Face, size: f32, c: Rgba, glow: Rgba) -> f32 {
        let r = (2.0 * self.scale).round().max(1.0) as i32;
        self.text_dev(x, y, text, face, size, glow, r);
        self.text_dev(x, y, text, face, size, c, 0)
    }

    fn text_dev(&mut self, x: f32, y: f32, text: &str, face: Face, size: f32, c: Rgba, blur: i32) -> f32 {
        let c = self.col(c);
        let px = size * self.scale;
        let (ascent, _) = self.fonts.v_metrics(face, px);
        let base = (y * self.scale + ascent).round() as i32;
        let mut pen = x * self.scale;
        let mut prev: Option<char> = None;
        let (w, clip) = (self.w, self.clip);
        let taps = (2 * blur + 1) * (2 * blur + 1);
        for ch in text.chars() {
            if let Some(p) = prev {
                pen += self.fonts.kern(face, p, ch, px);
            }
            prev = Some(ch);
            let g = self.fonts.glyph(face, ch, px);
            let m = g.m;
            let gx = pen.round() as i32 + m.xmin;
            let gy = base - m.height as i32 - m.ymin;
            pen += m.advance_width;
            if gx > clip.2 || gx + (m.width as i32) < clip.0 || gy > clip.3 || gy + (m.height as i32) < clip.1 {
                continue;
            }
            mark_box(
                &mut self.dirty,
                clip,
                (
                    gx - blur,
                    gy - blur,
                    gx + m.width as i32 + blur,
                    gy + m.height as i32 + blur,
                ),
            );
            for row in 0..m.height {
                for col in 0..m.width {
                    let a = g.cov[row * m.width + col] as i32;
                    if a == 0 {
                        continue;
                    }
                    let (x, y) = (gx + col as i32, gy + row as i32);
                    if blur == 0 {
                        plot_into(self.px, w, clip, x, y, c, a as u32);
                    } else {
                        // Cheap glow: the mask stamped at offsets within `blur`.
                        let cov = (a * 3 / taps).clamp(0, 255) as u32;
                        for oy in -blur..=blur {
                            for ox in -blur..=blur {
                                plot_into(self.px, w, clip, x + ox, y + oy, c, cov);
                            }
                        }
                    }
                }
            }
        }
        (pen - x * self.scale) / self.scale
    }
}
