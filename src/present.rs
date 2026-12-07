//! Turning the framebuffer into displayable pixels (`BiSwapBuffers`).
//!
//! `Raster::fb` already holds what the display shows (0x00RRGGBB); these
//! copy the visible top-left `w`x`h` of it.

/// Copy the top-left `w`x`h` of a `src_w`-wide framebuffer into RGBA bytes.
pub fn to_rgba(src: &[u32], src_w: usize, w: usize, h: usize, out: &mut Vec<u8>) {
    out.resize(w * h * 4, 0);
    for y in 0..h {
        let row = &src[y * src_w..y * src_w + w];
        let dst = &mut out[y * w * 4..(y + 1) * w * 4];
        for (x, &c) in row.iter().enumerate() {
            dst[x * 4] = (c >> 16) as u8;
            dst[x * 4 + 1] = (c >> 8) as u8;
            dst[x * 4 + 2] = c as u8;
            dst[x * 4 + 3] = 255;
        }
    }
}

/// Copy the top-left `w`x`h` into 0RGB `u32` pixels.
pub fn to_0rgb(src: &[u32], src_w: usize, w: usize, h: usize, out: &mut Vec<u32>) {
    out.resize(w * h, 0);
    for y in 0..h {
        out[y * w..(y + 1) * w].copy_from_slice(&src[y * src_w..y * src_w + w]);
    }
}
