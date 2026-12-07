//! The Win32 screensaver back end: `impulse/src/winscsv/iwinscsv.c`,
//! `iwildcat.c` and `iwcpolyg.c` (WildCat DIB access), plus the screen
//! clipping of `impulse/src/iscrn.c`.
//!
//! The DIB is 16 bits per pixel (`WcCreateBmp(...,0)` picks the display depth
//! and anything >= 16 bpp becomes a 16-bit `BI_RGB` DIB, i.e. X1R5G5B5), so
//! every colour is quantised to 5 bits per channel exactly as
//! `WcGetColorIndex16` does.

use super::types::*;

/// Per-scanline crossing table size (`WC_RGN_X_PER_LINE`).
const RGN_X_PER_LINE: usize = 16;

/// Sizes (in bytes) of the structures the original allocates from its
/// scratch buffers.
///
/// The shipped `flyby2_s.scr` is an x64 MSVC build (PE32+, UCRT), so
/// [`Layout::MSVC_X64`] (64-bit pointers, 32-bit `long`) is the default.  The
/// `tools/ref` harness compiles the original with exactly this layout, which is
/// how it is verified.  [`Layout::MSVC_X86`] is the hand-derived 32-bit
/// layout, kept for a historical Win32 build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub bipoint: usize,
    pub bipoints: usize,
    pub bisrfpolyglist: usize,
    pub obj_line: usize,
    pub obj_polygon: usize,
    pub obj_srfmodel: usize,
    pub obj_pict2: usize,
    pub obj_rpolygon: usize,
}

impl Layout {
    /// 32-bit MSVC: BIOBJECT core 48 bytes; union members BITWOPOINT 56,
    /// BINPOINT 64, BISRFMODELPOS/BIPICT2POS 104, BINPNTNOM 40.
    pub const MSVC_X86: Layout = Layout {
        bipoint: 24,
        bipoints: 8,
        bisrfpolyglist: 80,
        obj_line: 48 + 56,
        obj_polygon: 48 + 64,
        obj_srfmodel: 48 + 104,
        obj_pict2: 48 + 104,
        obj_rpolygon: 48 + 40,
    };
    /// x64 MSVC (LLP64): BIOBJECT core 64 bytes; BINPOINT 72; BITWOPOINT 56;
    /// BISRFMODELPOS 104; BINPNTNOM 48.
    pub const MSVC_X64: Layout = Layout {
        bipoint: 24,
        bipoints: 8,
        bisrfpolyglist: 96,
        obj_line: 64 + 56,
        obj_polygon: 64 + 72,
        obj_srfmodel: 64 + 104,
        obj_pict2: 64 + 104,
        obj_rpolygon: 64 + 48,
    };
}

/// Emulation of the three `BIWORKSIZE` (0x20000 byte) scratch buffers handed to
/// `BiGraphInitialize`/`BiGraphSetBuffer2`/`BiGraphSetBuffer3`.  Nothing is
/// actually stored here; only the usage counters are tracked so that the
/// original's behaviour when a frame runs out of scratch memory (primitives
/// silently dropped) is reproduced.
#[derive(Clone, Debug)]
pub struct TmpStack {
    pub lay: Layout,
    /// Number of allocations refused so far (diagnostics).
    pub failures: u64,
    size: [usize; 3],
    using: [usize; 3],
}

impl TmpStack {
    pub fn new(work_size: usize) -> Self {
        TmpStack {
            lay: Layout::MSVC_X64,
            failures: 0,
            size: [work_size; 3],
            using: [0; 3],
        }
    }

    pub fn reset(&mut self) {
        self.using = [0; 3];
    }

    /// `BiGetTmpStack`: buffer 3, then 2, then 1.  `false` == NULL.
    pub fn get(&mut self, siz: usize) -> bool {
        let siz = (siz + 3) & !3;
        for k in [2usize, 1, 0] {
            if self.using[k] + siz <= self.size[k] {
                self.using[k] += siz;
                return true;
            }
        }
        self.failures += 1;
        false
    }

    /// `BiPushTmpStack`: buffer 1 only.  Returns the mark to pop back to and
    /// whether the allocation succeeded.
    pub fn push(&mut self, siz: usize) -> (usize, bool) {
        let siz = (siz + 3) & !3;
        let mark = self.using[0];
        if self.using[0] + siz > self.size[0] {
            self.failures += 1;
            return (mark, false);
        }
        self.using[0] += siz;
        (mark, true)
    }

    /// `BiPopTmpStack`
    pub fn pop(&mut self, mark: usize) {
        self.using[0] = mark;
    }
}

/// `WcGetColorIndex16`
#[inline]
pub fn color_index16(c: &Color) -> u16 {
    (((c.r >> 3) << 10).wrapping_add((c.g >> 3) << 5).wrapping_add(c.b >> 3)) as u16
}

/// The drawing surface plus the 2D state that lives in `iwinscsv.c`/`iscrn.c`.
pub struct Raster {
    /// `winX`,`winY`
    pub win_x: i32,
    pub win_y: i32,
    /// 16-bit DIB pixels, `win_x * win_y`.
    pub fb: Vec<u16>,
    rgn_x: Vec<i32>,
    rgn_y1: i32,
    rgn_y2: i32,
    /// Rows whose crossing count may be non-zero (an optimisation of
    /// `WcCleanRegion`, which zeroes every row).
    dirty_lo: i32,
    dirty_hi: i32,
    /// `iscrn.c` clip frame (`lup`,`rdw`).
    pub clip_lup: PointS,
    pub clip_rdw: PointS,
    pub tmp: TmpStack,
    /// Which machine-dependent module is emulated.
    pub backend: Backend,
}

/// The two software back ends FLYBY2 ships with.  They share the WildCat
/// rasteriser but differ in small, visible ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// `impulse/src/winscsv/iwinscsv.c` (the screensaver).
    ScreenSaver,
    /// `impulse/src/win32dib/iwin95di.c` (the standalone `FLYBY2.exe`):
    /// `BiDrawPolyg2D` first plots vertex 0 with `WcPset`, `BiDrawRect2D`
    /// orders its corners, and `BiDrawString2D` draws text.
    Dib,
}

impl Raster {
    pub fn new(win_x: i32, win_y: i32) -> Self {
        let w = win_x.max(1);
        let h = win_y.max(1);
        Raster {
            win_x: w,
            win_y: h,
            fb: vec![0; (w * h) as usize],
            rgn_x: vec![0; RGN_X_PER_LINE * h as usize],
            rgn_y1: 0,
            rgn_y2: 0,
            dirty_lo: 0,
            dirty_hi: h - 1,
            clip_lup: PointS::new(0, 0),
            clip_rdw: PointS::new(32767, 32767),
            tmp: TmpStack::new(0x20000),
            backend: Backend::ScreenSaver,
        }
    }

    #[inline]
    fn put(&mut self, x: i32, y: i32, c: u16) {
        if x >= 0 && y >= 0 && x < self.win_x && y < self.win_y {
            self.fb[(y * self.win_x + x) as usize] = c;
        }
    }

    /* ------------------------------------------------------- iwildcat.c */

    /// `WcLine` (16-bit branch)
    pub fn wc_line(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, col: &Color) {
        let c = color_index16(col);
        let mut x = x1;
        let mut y = y1;
        let mut dx = (x2 - x1).abs();
        let mut dy = (y2 - y1).abs();
        let vx = (x2 - x1).signum();
        let vy = (y2 - y1).signum();
        let mut sum = 0i32;
        // Iteration guard: the Bresenham loops below provably terminate in
        // max(dx,dy) steps; the guard only protects against corrupt input.
        let mut guard = dx as i64 + dy as i64 + 4;
        if dx == 0 {
            while dy >= 0 {
                self.put(x, y, c);
                y += vy;
                dy -= 1;
            }
        } else if dy == 0 {
            while dx >= 0 {
                self.put(x, y, c);
                x += vx;
                dx -= 1;
            }
        } else if dx > dy {
            while (x != x2 || y != y2) && guard > 0 {
                guard -= 1;
                self.put(x, y, c);
                if sum >= 0 {
                    x += vx;
                    sum -= dy;
                } else {
                    x += vx;
                    y += vy;
                    sum = sum - dy + dx;
                }
            }
            self.put(x, y, c);
        } else if dx < dy {
            while (x != x2 || y != y2) && guard > 0 {
                guard -= 1;
                self.put(x, y, c);
                if sum <= 0 {
                    y += vy;
                    sum += dx;
                } else {
                    x += vx;
                    y += vy;
                    sum = sum + dx - dy;
                }
            }
            self.put(x, y, c);
        } else {
            while x != x2 && guard > 0 {
                guard -= 1;
                self.put(x, y, c);
                x += vx;
                y += vy;
            }
            self.put(x, y, c);
        }
    }

    /// `WcPset`.  The screensaver's copy has the 8/16-bpp branches swapped,
    /// but it never draws points; the DIB back end's copy (which plots polygon
    /// vertex 0) writes the 16-bit colour as here.
    pub fn wc_pset(&mut self, x: i32, y: i32, col: &Color) {
        let c = color_index16(col);
        self.put(x, y, c);
    }

    /* ------------------------------------------------------- iwcpolyg.c */

    fn wc_clean_region(&mut self) {
        if self.dirty_lo <= self.dirty_hi {
            for y in self.dirty_lo..=self.dirty_hi {
                self.rgn_x[y as usize * RGN_X_PER_LINE] = 0;
            }
        }
        self.dirty_lo = i32::MAX;
        self.dirty_hi = i32::MIN;
        self.rgn_y1 = self.win_y - 1;
        self.rgn_y2 = 0;
    }

    /// `WcInsertX`
    #[inline]
    fn wc_insert_x(&mut self, row: i32, x: i32) {
        if row < 0 || row >= self.win_y {
            return;
        }
        if row < self.dirty_lo {
            self.dirty_lo = row;
        }
        if row > self.dirty_hi {
            self.dirty_hi = row;
        }
        let base = row as usize * RGN_X_PER_LINE;
        let hl = &mut self.rgn_x[base..base + RGN_X_PER_LINE];
        if hl[0] < RGN_X_PER_LINE as i32 - 2 {
            match hl[0] {
                0 => {
                    hl[0] = 1;
                    hl[1] = x;
                }
                1 => {
                    if hl[1] < x {
                        hl[2] = x;
                        hl[0] = 2;
                    } else {
                        hl[2] = hl[1];
                        hl[1] = x;
                        hl[0] = 2;
                    }
                }
                n => {
                    let mut i = n as usize + 1;
                    while i >= 1 {
                        if i == 1 || hl[i - 1] < x {
                            hl[i] = x;
                            break;
                        } else {
                            hl[i] = hl[i - 1];
                        }
                        i -= 1;
                    }
                    hl[0] += 1;
                }
            }
        }
    }

    /// `WcSetRegion`
    fn wc_set_region(&mut self, p: &[PointS]) -> bool {
        self.wc_clean_region();
        if p.len() >= 3 {
            self.wc_generate_region(p);
            true
        } else {
            false
        }
    }

    fn wc_generate_region(&mut self, p: &[PointS]) {
        let np = p.len();
        let mut st = RegionState {
            first_vy: 0,
            last_vy: 0,
            prev_vy: 0,
        };
        self.rgn_y1 = p[0].y;
        self.rgn_y2 = p[0].y;
        for i in 0..np - 1 {
            self.wc_draw_region_line(&p[i], &p[i + 1], &mut st);
        }
        self.wc_draw_region_line(&p[np - 1], &p[0], &mut st);
        if (st.first_vy < 0 && st.last_vy > 0) || (st.first_vy > 0 && st.last_vy < 0) {
            self.wc_insert_x(p[0].y, p[0].x);
        }
    }

    fn wc_draw_region_line(&mut self, p1: &PointS, p2: &PointS, st: &mut RegionState) {
        let vy = (p2.y - p1.y).signum();
        if vy == 0 {
            return;
        }
        if p2.y < self.rgn_y1 {
            self.rgn_y1 = p2.y;
        } else if p2.y > self.rgn_y2 {
            self.rgn_y2 = p2.y;
        }
        if (st.prev_vy > 0 && vy < 0) || (st.prev_vy < 0 && vy > 0) {
            self.wc_insert_x(p1.y, p1.x);
        }
        st.prev_vy = vy;
        st.last_vy = vy;
        if st.first_vy == 0 {
            st.first_vy = vy;
        }
        self.wc_dda(p1.x, p1.y, p2.x, p2.y);
    }

    /// `WcDDA`: records one x crossing per scanline in (y1,y2].
    fn wc_dda(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) {
        let dx = (x2 - x1).abs();
        let mut dy = (y2 - y1).abs();
        let vx = (x2 - x1).signum();
        let vy = (y2 - y1).signum();
        let mut sum = 0i32;
        let mut guard = dx as i64 + dy as i64 + 4;
        if dy == 0 {
            // nothing: horizontal edges add no crossings
        } else if dx == 0 {
            let mut row = y1;
            while dy > 0 {
                row += vy;
                self.wc_insert_x(row, x1);
                dy -= 1;
            }
        } else if dx > dy * 4 {
            let mut y = y1;
            if vx > 0 {
                while y != y2 && guard > 0 {
                    guard -= 1;
                    y += vy;
                    let x = ((x2 - x1) as i64 * (y - y1) as i64 / (y2 - y1) as i64) as i32 + x1;
                    self.wc_insert_x(y, x);
                }
            } else {
                while y != y2 && guard > 0 {
                    guard -= 1;
                    y += vy;
                    let x = ((x1 - x2) as i64 * (y - y2) as i64 / (y1 - y2) as i64) as i32 + x2;
                    self.wc_insert_x(y, x);
                }
            }
        } else if dx > dy {
            if vx > 0 {
                let mut x = x1;
                let mut y = y1;
                while y != y2 && guard > 0 {
                    guard -= 1;
                    if sum >= 0 {
                        x += 1;
                        sum -= dy;
                    } else {
                        x += 1;
                        y += vy;
                        sum = sum - dy + dx;
                        self.wc_insert_x(y, x);
                    }
                }
            } else {
                let mut x = x2;
                let mut y = y2;
                self.wc_insert_x(y, x);
                while y != y1 + vy && guard > 0 {
                    guard -= 1;
                    if sum >= 0 {
                        x += 1;
                        sum -= dy;
                    } else {
                        x += 1;
                        y -= vy;
                        sum = sum - dy + dx;
                        self.wc_insert_x(y, x);
                    }
                }
            }
        } else if dx < dy {
            if vx > 0 {
                let mut x = x1;
                let mut y = y1;
                while y != y2 && guard > 0 {
                    guard -= 1;
                    if sum <= 0 {
                        y += vy;
                        sum += dx;
                    } else {
                        x += vx;
                        y += vy;
                        sum = sum + dx - dy;
                    }
                    self.wc_insert_x(y, x);
                }
            } else {
                let mut x = x2;
                let mut y = y2;
                self.wc_insert_x(y, x);
                while y != y1 + vy && guard > 0 {
                    guard -= 1;
                    if sum <= 0 {
                        y -= vy;
                        sum += dx;
                    } else {
                        x -= vx;
                        y -= vy;
                        sum = sum + dx - dy;
                    }
                    self.wc_insert_x(y, x);
                }
            }
        } else {
            let mut x = x1;
            let mut y = y1;
            while y != y2 && guard > 0 {
                guard -= 1;
                x += vx;
                y += vy;
                self.wc_insert_x(y, x);
            }
        }
    }

    /// `WcPaintRegion` (16-bit branch)
    fn wc_paint_region(&mut self, col: &Color) {
        if self.rgn_y1 <= self.rgn_y2 {
            let c = color_index16(col);
            for y in self.rgn_y1..=self.rgn_y2 {
                if y < 0 || y >= self.win_y {
                    continue;
                }
                let base = y as usize * RGN_X_PER_LINE;
                let n = self.rgn_x[base];
                let mut x = 1i32;
                while x < n {
                    let x1 = self.rgn_x[base + x as usize];
                    let x2 = self.rgn_x[base + x as usize + 1];
                    self.wc_fill_line16(y, x1, x2, c);
                    x += 2;
                }
            }
        }
    }

    /// `WcFillLine16`
    fn wc_fill_line16(&mut self, y: i32, mut x1: i32, mut x2: i32, c: u16) {
        if x1 & 1 != 0 {
            self.put(x1, y, c);
            x1 += 1;
        }
        if x2 & 1 == 0 {
            self.put(x2, y, c);
            x2 -= 1;
        }
        let lo = x1.max(0);
        let hi = x2.min(self.win_x - 1);
        if lo <= hi && x1 < x2 {
            // The loop writes pairs [x,x+1] for even x < x2; with x1 even and
            // x2 odd that is exactly the inclusive range [x1,x2].
            let row = (y * self.win_x) as usize;
            self.fb[row + lo as usize..=row + hi as usize].fill(c);
        }
    }

    /// `WcRect` (16-bit branch)
    pub fn wc_rect(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, col: &Color) {
        let c = color_index16(col);
        let xs = x1.min(x2);
        let xl = x1.max(x2);
        let mut y = y1;
        while y <= y2 {
            if y >= 0 && y < self.win_y {
                self.wc_fill_line16(y, xs, xl, c);
            }
            y += 1;
        }
    }

    /* ---------------------------------------------------------- iscrn.c */

    pub fn get_clip_screen_frame(&self) -> (PointS, PointS) {
        (self.clip_lup, self.clip_rdw)
    }

    pub fn set_clip_screen_frame(&mut self, l: &PointS, r: &PointS) {
        self.clip_lup = PointS::new(l.x.min(r.x), l.y.min(r.y));
        self.clip_rdw = PointS::new(l.x.max(r.x), l.y.max(r.y));
    }

    /// `BiClipPolygScrn`, including its scratch-memory requests.
    pub fn clip_polyg_scrn(&mut self, p: &[PointS]) -> Option<Vec<PointS>> {
        let np = p.len();
        let (stk, ok) = self.tmp.push(self.tmp.lay.bipoints * np * 2);
        if !ok {
            return None;
        }
        let t1 = clip_polyg_side(p, self.clip_lup, self.clip_rdw, Side::Top);
        if !self.tmp.get(self.tmp.lay.bipoints * t1.len() * 2) {
            self.tmp.pop(stk);
            return None;
        }
        let t2 = clip_polyg_side(&t1, self.clip_lup, self.clip_rdw, Side::Bottom);
        if !self.tmp.get(self.tmp.lay.bipoints * t2.len() * 2) {
            self.tmp.pop(stk);
            return None;
        }
        let t3 = clip_polyg_side(&t2, self.clip_lup, self.clip_rdw, Side::Left);
        let out = clip_polyg_side(&t3, self.clip_lup, self.clip_rdw, Side::Right);
        self.tmp.pop(stk);
        if !out.is_empty() {
            Some(out)
        } else {
            None
        }
    }

    /// `BiClipLineScrn`
    pub fn clip_line_scrn(&self, p1: &PointS, p2: &PointS) -> Option<(PointS, PointS)> {
        let lup = self.clip_lup;
        let rdw = self.clip_rdw;
        if (p1.y < lup.y && p2.y < lup.y)
            || (p1.y > rdw.y && p2.y > rdw.y)
            || (p1.x < lup.x && p2.x < lup.x)
            || (p1.x > rdw.x && p2.x > rdw.x)
        {
            return None;
        }
        let mut a = *p1;
        let mut b = *p2;
        clip_line2_scrn(&a, &mut b, lup, rdw);
        if (a.y < lup.y && b.y < lup.y)
            || (a.y > rdw.y && b.y > rdw.y)
            || (a.x < lup.x && b.x < lup.x)
            || (a.x > rdw.x && b.x > rdw.x)
            || (a.x == b.x && a.y == b.y)
        {
            return None;
        }
        let bb = b;
        clip_line2_scrn(&bb, &mut a, lup, rdw);
        if a.x < lup.x
            || b.x < lup.x
            || a.y < lup.y
            || b.y < lup.y
            || a.x > rdw.x
            || b.x > rdw.x
            || a.y > rdw.y
            || b.y > rdw.y
            || (a.x == b.x && a.y == b.y)
        {
            return None;
        }
        Some((a, b))
    }

    /* ------------------------------------------------------ iwinscsv.c */

    #[inline]
    fn in_bound(&self, a: &PointS) -> bool {
        0 <= a.x && a.x < self.win_x && 0 <= a.y && a.y < self.win_y
    }

    fn set_clip_scrn_rect(&mut self) -> (PointS, PointS) {
        let org = self.get_clip_screen_frame();
        let lup = PointS::new(0, 0);
        let rdw = PointS::new(self.win_x - 1, self.win_y - 1);
        self.set_clip_screen_frame(&lup, &rdw);
        org
    }

    fn reset_clip_scrn_rect(&mut self, org: (PointS, PointS)) {
        self.set_clip_screen_frame(&org.0, &org.1);
    }

    /// `BiClearScreenD`
    pub fn clear_screen(&mut self) {
        let (w, h) = (self.win_x, self.win_y);
        self.wc_rect(0, 0, w - 1, h - 1, &BI_BLACK);
    }

    /// `BiDrawLine2D`
    pub fn draw_line_2d(&mut self, s1: &PointS, s2: &PointS, c: &Color) {
        let org = self.set_clip_scrn_rect();
        if self.in_bound(s1) && self.in_bound(s2) {
            self.wc_line(s1.x, s1.y, s2.x, s2.y, c);
        } else if let Some((a1, a2)) = self.clip_line_scrn(s1, s2) {
            self.wc_line(a1.x, a1.y, a2.x, a2.y, c);
        }
        self.reset_clip_scrn_rect(org);
    }

    /// `BiDrawString2D` (DIB back end; the screensaver never draws text).
    pub fn draw_string_2d(&mut self, s: &PointS, text: &str, c: &Color) {
        if self.backend == Backend::Dib && self.in_bound(s) {
            let col = color_index16(c);
            super::font::text_out(s.x, s.y, text, |x, y| self.put(x, y, col));
        }
    }

    /// `BiDrawPset2D`
    pub fn draw_pset_2d(&mut self, s: &PointS, c: &Color) {
        if self.in_bound(s) {
            self.wc_pset(s.x, s.y, c);
        }
    }

    /// `BiDrawPolyg2D`
    pub fn draw_polyg_2d(&mut self, s: &[PointS], c: &Color) {
        let dib = self.backend == Backend::Dib;
        if s.iter().all(|p| self.in_bound(p)) {
            if dib {
                if !s.is_empty() {
                    self.wc_pset(s[0].x, s[0].y, c);
                    self.wc_set_region(s);
                    self.wc_paint_region(c);
                }
            } else {
                // WcSetRegion's result is ignored: WcPaintRegion always runs.
                self.wc_set_region(s);
                self.wc_paint_region(c);
            }
            return;
        }
        let (stk, ok) = self.tmp.push(self.tmp.lay.bipoints * s.len() * 4);
        let org = self.set_clip_scrn_rect();
        if ok {
            if let Some(clipped) = self.clip_polyg_scrn(s) {
                if dib {
                    self.wc_pset(clipped[0].x, clipped[0].y, c);
                }
                self.wc_set_region(&clipped);
                self.wc_paint_region(c);
            }
        }
        self.reset_clip_scrn_rect(org);
        self.tmp.pop(stk);
    }

    /// `BiDrawRect2D`
    pub fn draw_rect_2d(&mut self, s1: &PointS, s2: &PointS, c: &Color) {
        if self.in_bound(s1) && self.in_bound(s2) {
            if self.backend == Backend::Dib {
                let (x1, y1) = (s1.x.min(s2.x), s1.y.min(s2.y));
                let (x2, y2) = (s1.x.max(s2.x), s1.y.max(s2.y));
                self.wc_rect(x1, y1, x2, y2, c);
            } else {
                self.wc_rect(s1.x, s1.y, s2.x, s2.y, c);
            }
        } else {
            let mut a1 = PointS::new(s1.x.min(s2.x), s1.y.min(s2.y));
            let mut a2 = PointS::new(s1.x.max(s2.x), s1.y.max(s2.y));
            if a1.x >= self.win_x || a1.y >= self.win_y || a2.x < 0 || a2.y < 0 {
                return;
            }
            a1.x = a1.x.max(0);
            a1.y = a1.y.max(0);
            a2.x = a2.x.min(self.win_x - 1);
            a2.y = a2.y.min(self.win_y - 1);
            self.wc_rect(a1.x, a1.y, a2.x, a2.y, c);
        }
    }
}

struct RegionState {
    first_vy: i32,
    last_vy: i32,
    prev_vy: i32,
}

#[derive(Clone, Copy)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

/// `BiClipPointX`.  The "Eject Now!" branch (|dx| <= YSEPS) is unreachable for
/// integer points on a crossing edge, so it simply keeps `p1`.
fn clip_point_x(p1: &PointS, p2: &PointS, xx: i32) -> PointS {
    let f1y = p1.y as f64;
    let dx = p2.x.wrapping_sub(p1.x) as f64;
    let dy = p2.y.wrapping_sub(p1.y) as f64;
    let ax = xx.wrapping_sub(p1.x) as f64;
    if dx.abs() > YSEPS {
        PointS::new(xx, c_long(dy / dx * ax + f1y))
    } else {
        *p1
    }
}

/// `BiClipPointY`
fn clip_point_y(p1: &PointS, p2: &PointS, yy: i32) -> PointS {
    let f1x = p1.x as f64;
    let dx = p2.x.wrapping_sub(p1.x) as f64;
    let dy = p2.y.wrapping_sub(p1.y) as f64;
    let ay = yy.wrapping_sub(p1.y) as f64;
    if dy.abs() > YSEPS {
        PointS::new(c_long(dx / dy * ay + f1x), yy)
    } else {
        *p1
    }
}

/// `BiClipPolygTop/Bottom/Left/Right`
fn clip_polyg_side(p: &[PointS], lup: PointS, rdw: PointS, side: Side) -> Vec<PointS> {
    let np = p.len();
    let mut out = Vec::with_capacity(np * 2);
    for i in 0..np {
        let p1 = &p[i];
        let p2 = &p[(i + 1) % np];
        let (in1, in2) = match side {
            Side::Top => (p1.y >= lup.y, p2.y >= lup.y),
            Side::Bottom => (p1.y <= rdw.y, p2.y <= rdw.y),
            Side::Left => (p1.x >= lup.x, p2.x >= lup.x),
            Side::Right => (p1.x <= rdw.x, p2.x <= rdw.x),
        };
        let cut = |a: &PointS, b: &PointS| match side {
            Side::Top => clip_point_y(a, b, lup.y),
            Side::Bottom => clip_point_y(a, b, rdw.y),
            Side::Left => clip_point_x(a, b, lup.x),
            Side::Right => clip_point_x(a, b, rdw.x),
        };
        if in1 && in2 {
            out.push(*p1);
        } else if !in1 && in2 {
            out.push(cut(p1, p2));
        } else if in1 && !in2 {
            out.push(*p1);
            out.push(cut(p1, p2));
        }
    }
    out
}

/// `BiClipLine2Scrn`: moves `p2` onto the frame.
fn clip_line2_scrn(p1: &PointS, p2: &mut PointS, lup: PointS, rdw: PointS) {
    if p2.x < lup.x {
        *p2 = clip_point_x(p1, p2, lup.x);
    } else if p2.x > rdw.x {
        *p2 = clip_point_x(p1, p2, rdw.x);
    }
    if p2.y < lup.y {
        *p2 = clip_point_y(p1, p2, lup.y);
    } else if p2.y > rdw.y {
        *p2 = clip_point_y(p1, p2, rdw.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_square() {
        let mut r = Raster::new(16, 16);
        let c = BI_WHITE;
        r.draw_polyg_2d(
            &[
                PointS::new(2, 2),
                PointS::new(10, 2),
                PointS::new(10, 10),
                PointS::new(2, 10),
            ],
            &c,
        );
        let w = color_index16(&c);
        // Rows (2,10] get crossings; each row spans x=2..=10.
        assert_eq!(r.fb[(5 * 16 + 2) as usize], w);
        assert_eq!(r.fb[(5 * 16 + 10) as usize], w);
        assert_eq!(r.fb[(5 * 16 + 11) as usize], 0);
    }

    #[test]
    fn tmp_stack_budget() {
        let mut t = TmpStack::new(16);
        assert!(t.get(16));
        assert!(t.get(16));
        let (m, ok) = t.push(8);
        assert!(ok);
        assert!(t.get(8));
        assert!(!t.get(4));
        t.pop(m);
        assert!(t.get(4));
    }
}
