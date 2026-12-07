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

#[inline]
pub fn blend(dst: u32, c: Rgba, cov: u32) -> u32 {
    // cov and c.3 are 0..255; a in 0..65025
    let a = c.3 as u32 * cov;
    if a == 0 {
        return dst;
    }
    if a >= 65025 {
        return (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32;
    }
    let ia = 65025 - a;
    let ch = |d: u32, s: u8| (d * ia + s as u32 * a + 32512) / 65025;
    ch(dst >> 16 & 255, c.0) << 16 | ch(dst >> 8 & 255, c.1) << 8 | ch(dst & 255, c.2)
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
        }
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
        let w = self.w as usize;
        for y in y0..y1 {
            let row = &mut self.px[y as usize * w..];
            for p in &mut row[x0 as usize..x1 as usize] {
                *p = blend(*p, c, 255);
            }
        }
    }

    #[inline]
    fn plot(&mut self, x: i32, y: i32, c: Rgba, cov: u32) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        if x >= cx0 && x < cx1 && y >= cy0 && y < cy1 {
            let i = y as usize * self.w as usize + x as usize;
            self.px[i] = blend(self.px[i], c, cov);
        }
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
        let (x0, y0, x1, y1) = (self.d(r.x), self.d(r.y), self.d(r.right()), self.d(r.bottom()));
        let n = (x1 - x0).max(1) as f32;
        for x in x0..x1 {
            let c = self.col(left.lerp(right, (x - x0) as f32 / n));
            self.fill_dev(x, y0, x + 1, y1, c);
        }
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
        for ch in text.chars() {
            if let Some(p) = prev {
                pen += self.fonts.kern(face, p, ch, px);
            }
            prev = Some(ch);
            // Copy what we need out of the cache borrow.
            let (m, cov) = {
                let g = self.fonts.glyph(face, ch, px);
                (g.m, if g.m.width > 0 { g.cov.clone() } else { Vec::new() })
            };
            let gx = pen.round() as i32 + m.xmin;
            let gy = base - m.height as i32 - m.ymin;
            if blur == 0 {
                for row in 0..m.height {
                    for col in 0..m.width {
                        let a = cov[row * m.width + col];
                        if a != 0 {
                            self.plot(gx + col as i32, gy + row as i32, c, a as u32);
                        }
                    }
                }
            } else {
                // Cheap glow: the mask stamped at offsets within `blur`.
                let taps = (2 * blur + 1) * (2 * blur + 1);
                for oy in -blur..=blur {
                    for ox in -blur..=blur {
                        for row in 0..m.height {
                            for col in 0..m.width {
                                let a = cov[row * m.width + col] as i32;
                                if a != 0 {
                                    self.plot(
                                        gx + col as i32 + ox,
                                        gy + row as i32 + oy,
                                        c,
                                        (a * 3 / taps).clamp(0, 255) as u32,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            pen += m.advance_width;
        }
        (pen - x * self.scale) / self.scale
    }
}
