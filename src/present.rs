//! Turning the 16-bit DIB into displayable pixels (`BiSwapBuffers`).
//!
//! The DIB holds X1R5G5B5 values.  GDI expands each 5-bit channel to 8 bits by
//! shifting left by three when blitting to a true-colour display.

#[inline]
fn expand(c: u16) -> (u8, u8, u8) {
    let r = ((c >> 10) & 31) as u8;
    let g = ((c >> 5) & 31) as u8;
    let b = (c & 31) as u8;
    (r << 3, g << 3, b << 3)
}

/// Copy the top-left `w`x`h` of a `src_w`-wide 16-bit buffer into RGBA bytes.
pub fn to_rgba(src: &[u16], src_w: usize, w: usize, h: usize, out: &mut Vec<u8>) {
    out.resize(w * h * 4, 0);
    for y in 0..h {
        let row = &src[y * src_w..y * src_w + w];
        let dst = &mut out[y * w * 4..(y + 1) * w * 4];
        for (x, &c) in row.iter().enumerate() {
            let (r, g, b) = expand(c);
            dst[x * 4] = r;
            dst[x * 4 + 1] = g;
            dst[x * 4 + 2] = b;
            dst[x * 4 + 3] = 255;
        }
    }
}

/// Copy the top-left `w`x`h` into 0RGB `u32` pixels.
pub fn to_0rgb(src: &[u16], src_w: usize, w: usize, h: usize, out: &mut Vec<u32>) {
    out.resize(w * h, 0);
    for y in 0..h {
        let row = &src[y * src_w..y * src_w + w];
        let dst = &mut out[y * w..(y + 1) * w];
        for (x, &c) in row.iter().enumerate() {
            let (r, g, b) = expand(c);
            dst[x] = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
        }
    }
}
