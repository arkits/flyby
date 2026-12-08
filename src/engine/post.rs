//! Presentation: scaling the 3D frame to the window and the optional
//! post-processing (brightness/contrast, colour grading, vignette,
//! scanlines).  With the defaults this is a plain copy, so the presented
//! frame is exactly the original renderer's.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PostParams {
    pub brightness: f64,
    pub contrast: f64,
    pub color_mode: usize,
    pub vignette: bool,
    pub scanlines: bool,
}

impl PostParams {
    pub fn is_identity(&self) -> bool {
        self.brightness == 1.0 && self.contrast == 1.0 && self.color_mode == 0 && !self.vignette && !self.scanlines
    }
}

/// Average `k`x`k` blocks of `src` (row stride `stride`) into a `w`x`h` frame.
pub fn downsample(src: &[u32], stride: usize, k: usize, w: usize, h: usize, out: &mut Vec<u32>) {
    out.resize(w * h, 0);
    if k == 2 {
        // The common case: average 2x2 blocks with a carry-free lane trick.
        crate::par::rows_mut(&mut out[..w * h], w, |y, dst| {
            let r0 = &src[2 * y * stride..][..2 * w];
            let r1 = &src[(2 * y + 1) * stride..][..2 * w];
            for ((d, a), b) in dst.iter_mut().zip(r0.as_chunks::<2>().0).zip(r1.as_chunks::<2>().0) {
                let rb = (a[0] & 0xff00ff) + (a[1] & 0xff00ff) + (b[0] & 0xff00ff) + (b[1] & 0xff00ff) + 0x20002;
                let g = (a[0] & 0xff00) + (a[1] & 0xff00) + (b[0] & 0xff00) + (b[1] & 0xff00) + 0x200;
                *d = ((rb >> 2) & 0xff00ff) | ((g >> 2) & 0xff00);
            }
        });
        return;
    }
    let n = (k * k) as u32;
    let half = n / 2;
    // Channels are accumulated two at a time in one u32 (red+blue in the
    // 0xff00ff lanes, green alone); with k <= 4 the sums fit in 16 bits.
    crate::par::rows_mut(&mut out[..w * h], w, |y, dst| {
        let mut rb = vec![0u32; w];
        let mut g = vec![0u32; w];
        for sy in 0..k {
            let row = &src[(y * k + sy) * stride..][..w * k];
            for (x, block) in row.chunks_exact(k).enumerate() {
                let (mut a, mut c) = (0u32, 0u32);
                for &p in block {
                    a += p & 0x00ff_00ff;
                    c += p & 0x0000_ff00;
                }
                rb[x] += a;
                g[x] += c;
            }
        }
        for x in 0..w {
            let r = ((rb[x] >> 16) + half) / n;
            let b = ((rb[x] & 0xffff) + half) / n;
            let gg = ((g[x] >> 8) + half) / n;
            dst[x] = (r << 16) | (gg << 8) | b;
        }
    });
}

#[derive(Default)]
pub struct Post {
    lut: Vec<u8>,
    lut_key: Option<(u64, u64)>,
    vignette: Vec<u16>,
    vignette_size: (usize, usize),
    xmap: Vec<u32>,
}

impl Post {
    /// Copy the visible `sw`x`sh` of `src` (row stride `stride`) into `dst`
    /// (`dw`x`dh`), scaling with nearest or bilinear filtering.
    #[allow(clippy::too_many_arguments)]
    pub fn scale(
        &mut self,
        src: &[u32],
        stride: usize,
        sw: usize,
        sh: usize,
        dst: &mut Vec<u32>,
        dw: usize,
        dh: usize,
        bilinear: bool,
    ) {
        dst.resize(dw * dh, 0);
        if sw == 0 || sh == 0 {
            dst.fill(0);
            return;
        }
        if sw == dw && sh == dh {
            crate::par::rows_mut(&mut dst[..dw * dh], dw, |y, out| {
                out.copy_from_slice(&src[y * stride..y * stride + dw]);
            });
            return;
        }
        if !bilinear {
            self.xmap.clear();
            self.xmap.extend((0..dw).map(|x| ((x * sw) / dw) as u32));
            let xmap = &self.xmap;
            crate::par::rows_mut(&mut dst[..dw * dh], dw, |y, out| {
                let sy = (y * sh) / dh;
                let row = &src[sy * stride..];
                for (o, &sx) in out.iter_mut().zip(xmap) {
                    *o = row[sx as usize];
                }
            });
            return;
        }
        // Bilinear, 8-bit fixed point, sampling pixel centres.
        let fx = |x: usize, n: usize, m: usize| -> (usize, u32) {
            let p = ((x as f64 + 0.5) * n as f64 / m as f64 - 0.5).max(0.0);
            let i = (p.floor() as usize).min(n - 1);
            (i, ((p - i as f64) * 256.0) as u32)
        };
        let xs: Vec<(usize, u32)> = (0..dw).map(|x| fx(x, sw, dw)).collect();
        crate::par::rows_mut(&mut dst[..dw * dh], dw, |y, out| {
            let (y0, wy) = fx(y, sh, dh);
            let y1 = (y0 + 1).min(sh - 1);
            let r0 = &src[y0 * stride..];
            let r1 = &src[y1 * stride..];
            for (o, &(x0, wx)) in out.iter_mut().zip(&xs) {
                let x1 = (x0 + 1).min(sw - 1);
                let (a, b, c, d) = (r0[x0], r0[x1], r1[x0], r1[x1]);
                let mix = |sh: u32| {
                    let ch = |p: u32| p >> sh & 255;
                    let top = ch(a) * (256 - wx) + ch(b) * wx;
                    let bot = ch(c) * (256 - wx) + ch(d) * wx;
                    ((top * (256 - wy) + bot * wy) >> 16) & 255
                };
                *o = mix(16) << 16 | mix(8) << 8 | mix(0);
            }
        });
    }

    /// Apply the post-processing in place.
    pub fn apply(&mut self, px: &mut [u32], w: usize, h: usize, p: &PostParams) {
        if p.is_identity() || w == 0 || h == 0 {
            return;
        }
        let key = (p.brightness.to_bits(), p.contrast.to_bits());
        if self.lut_key != Some(key) {
            self.lut = (0..256)
                .map(|i| {
                    let v = libm::pow(i as f64 / 255.0, 1.0 / p.brightness);
                    let v = (v - 0.5) * p.contrast + 0.5;
                    (v * 255.0).round().clamp(0.0, 255.0) as u8
                })
                .collect();
            self.lut_key = Some(key);
        }
        if p.vignette && self.vignette_size != (w, h) {
            self.vignette = Vec::with_capacity(w * h);
            let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
            let norm = libm::sqrt(cx * cx + cy * cy);
            for y in 0..h {
                for x in 0..w {
                    let dx = (x as f64 + 0.5 - cx) / norm;
                    let dy = (y as f64 + 0.5 - cy) / norm;
                    let r = libm::sqrt(dx * dx + dy * dy);
                    let t = ((r - 0.45) / 0.6).clamp(0.0, 1.0);
                    let s = t * t * (3.0 - 2.0 * t);
                    self.vignette.push(((1.0 - 0.6 * s) * 256.0) as u16);
                }
            }
            self.vignette_size = (w, h);
        }
        let period = if h > 1100 { 3 } else { 2 };
        let (lut, vignette) = (&self.lut, &self.vignette);
        crate::par::rows_mut(&mut px[..w * h], w, |y, row| {
            let scan = p.scanlines && y % period == period - 1;
            for (x, q) in row.iter_mut().enumerate() {
                let (mut r, mut g, mut b) = ((*q >> 16 & 255) as i32, (*q >> 8 & 255) as i32, (*q & 255) as i32);
                if p.color_mode != 0 {
                    let l = (r * 77 + g * 150 + b * 29) >> 8;
                    (r, g, b) = match p.color_mode {
                        1 => (l, l, l),
                        2 => ((l * 280) >> 8, (l * 230) >> 8, (l * 170) >> 8),
                        3 => ((l * 60) >> 8, ((l * 330) >> 8) + 12, (l * 90) >> 8),
                        _ => ((l * 300) >> 8, (l * 190) >> 8, (l * 40) >> 8),
                    };
                }
                let mut r = lut[r.clamp(0, 255) as usize] as u32;
                let mut g = lut[g.clamp(0, 255) as usize] as u32;
                let mut b = lut[b.clamp(0, 255) as usize] as u32;
                if p.vignette {
                    let m = vignette[y * w + x] as u32;
                    r = (r * m) >> 8;
                    g = (g * m) >> 8;
                    b = (b * m) >> 8;
                }
                if scan {
                    r = (r * 180) >> 8;
                    g = (g * 180) >> 8;
                    b = (b * 180) >> 8;
                }
                *q = r << 16 | g << 8 | b;
            }
        });
    }
}
