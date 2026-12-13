//! Immediate-mode flight deck controls.

use std::collections::HashMap;

use super::font::Face;
use super::paint::{Canvas, Rect, Rgba};
use super::theme::*;

/// Pointer state for one frame, in logical pixels.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer {
    pub pos: (f32, f32),
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    /// Wheel movement in lines (positive = towards the user / scroll down).
    pub wheel: f32,
}

/// FNV-1a hash of a string, for widget ids.
pub const fn id(s: &str) -> u64 {
    let b = s.as_bytes();
    let mut h: u64 = 0xcbf29ce484222325;
    let mut i = 0;
    while i < b.len() {
        h ^= b[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    h
}

/// An open combo-box list.
pub struct Popup {
    pub owner: u64,
    pub rect: Rect,
    pub items: Vec<String>,
    pub selected: usize,
    pub row_h: f32,
}

#[derive(Default)]
pub struct UiState {
    pub ptr: Pointer,
    pub active: Option<u64>,
    drag: (f32, f32),
    pub popup: Option<Popup>,
    pick: Option<(u64, usize)>,
    anims: HashMap<u64, f32>,
    /// Seconds since the previous frame.
    pub dt: f32,
    /// Seconds since start.
    pub time: f64,
    last_click: Option<(u64, f64)>,
    /// True when some widget was under the pointer this frame.
    pub over_ui: bool,
    pub changing: bool,
}

impl UiState {
    /// Start a frame: resolve clicks on an open popup before any widget sees them.
    pub fn begin(&mut self, ptr: Pointer, dt: f32) {
        self.ptr = ptr;
        self.dt = dt.clamp(0.0, 0.25);
        self.time += self.dt as f64;
        self.pick = None;
        self.over_ui = false;
        self.changing = false;
        if let Some(p) = &self.popup {
            if ptr.pressed {
                if p.rect.contains(ptr.pos) {
                    let i = ((ptr.pos.1 - p.rect.y - 2.0) / p.row_h).floor();
                    if i >= 0.0 && (i as usize) < p.items.len() {
                        self.pick = Some((p.owner, i as usize));
                    }
                }
                self.popup = None;
                self.ptr.pressed = false;
                self.active = Some(id("<popup>"));
            }
        }
    }

    pub fn end(&mut self) {
        if !self.ptr.down {
            self.active = None;
        }
    }

    /// Animate a 0..1 value towards `on` at `speed` units per second.
    pub fn anim(&mut self, key: u64, on: bool, speed: f32) -> f32 {
        let dt = self.dt;
        let v = self.anims.entry(key).or_insert(if on { 1.0 } else { 0.0 });
        let target = if on { 1.0 } else { 0.0 };
        if *v < target {
            *v = (*v + dt * speed).min(target);
        } else {
            *v = (*v - dt * speed).max(target);
        }
        self.changing |= *v != target;
        *v
    }
}

pub struct Ui<'a> {
    pub c: Canvas<'a>,
    pub s: &'a mut UiState,
}

impl<'a> Ui<'a> {
    pub fn new(c: Canvas<'a>, s: &'a mut UiState) -> Self {
        Ui { c, s }
    }

    pub fn blocked(&self) -> bool {
        self.s.popup.is_some()
    }

    /// Hover and click (press then release over `r`) for widget `wid`.
    pub fn interact(&mut self, wid: u64, r: Rect) -> (bool, bool) {
        let p = self.s.ptr;
        let hover = !self.blocked() && r.contains(p.pos) && (self.s.active.is_none() || self.s.active == Some(wid));
        if hover {
            self.s.over_ui = true;
        }
        if hover && p.pressed {
            self.s.active = Some(wid);
        }
        let clicked = hover && p.released && self.s.active == Some(wid);
        (hover, clicked)
    }

    /// A HUD overlay the user can drag anywhere: `r` is where it sits by
    /// default, `off` the user's offset from there (kept by the caller).
    /// Returns where to draw it this frame, kept on screen.
    pub fn movable(&mut self, wid: u64, r: Rect, off: &mut (f32, f32)) -> Rect {
        let (sw, sh) = self.c.size();
        let p = self.s.ptr;
        let mut m = Rect::new(r.x + off.0, r.y + off.1, r.w, r.h);
        if !self.blocked() && self.s.active.is_none() && p.pressed && m.contains(p.pos) {
            self.s.active = Some(wid);
            self.s.drag = (p.pos.0 - m.x, p.pos.1 - m.y);
        }
        if self.s.active == Some(wid) && p.down {
            m.x = p.pos.0 - self.s.drag.0;
            m.y = p.pos.1 - self.s.drag.1;
        }
        m.x = m.x.clamp(0.0, (sw - m.w).max(0.0));
        m.y = m.y.clamp(0.0, (sh - m.h).max(0.0));
        if self.s.active == Some(wid) {
            *off = (m.x - r.x, m.y - r.y);
        }
        if m.contains(p.pos) {
            self.s.over_ui = true;
        }
        m
    }

    /// Whether the overlay `wid` is under the pointer or being dragged.
    pub fn grabbed_or_hovered(&self, wid: u64, r: Rect) -> bool {
        self.s.active == Some(wid) || (self.s.active.is_none() && r.contains(self.s.ptr.pos))
    }

    /// True if this click on `wid` follows another within 400 ms.
    fn double_click(&mut self, wid: u64) -> bool {
        let now = self.s.time;
        let dbl = matches!(self.s.last_click, Some((w, t)) if w == wid && now - t < 0.4);
        self.s.last_click = if dbl { None } else { Some((wid, now)) };
        dbl
    }

    pub fn text(&mut self, x: f32, y: f32, t: &str, size: f32, c: Rgba) -> f32 {
        self.c.text(x, y, t, Face::Regular, size, c)
    }

    pub fn bold(&mut self, x: f32, y: f32, t: &str, size: f32, c: Rgba) -> f32 {
        self.c.text(x, y, t, Face::Bold, size, c)
    }

    /// Text vertically centred in `r`, left-aligned with `pad`.
    pub fn text_in(&mut self, r: Rect, pad: f32, t: &str, face: Face, size: f32, c: Rgba) {
        let lh = self.c.line_height(face, size);
        self.c.text(r.x + pad, r.y + (r.h - lh) / 2.0, t, face, size, c);
    }

    pub fn text_centered(&mut self, r: Rect, t: &str, face: Face, size: f32, c: Rgba) {
        let w = self.c.measure(t, face, size);
        let lh = self.c.line_height(face, size);
        self.c
            .text(r.x + (r.w - w) / 2.0, r.y + (r.h - lh) / 2.0, t, face, size, c);
    }

    /// Etched (disabled) text, as VGUI draws it.
    fn text_etched(&mut self, r: Rect, t: &str, size: f32) {
        let s = 1.0 / self.c.scale;
        self.text_centered(
            Rect::new(r.x + s, r.y + s, r.w, r.h),
            t,
            Face::Regular,
            size,
            DISABLED_SHADOW,
        );
        self.text_centered(r, t, Face::Regular, size, DISABLED);
    }

    pub fn sunken(&mut self, r: Rect, bg: Rgba) {
        self.c.fill(r, bg);
        self.c.bevel(r, BEVEL_DARK, BEVEL_LIGHT.with_alpha(120));
    }

    pub fn raised(&mut self, r: Rect, bg: Rgba) {
        self.c.fill(r, bg);
        self.c.bevel(r, BEVEL_LIGHT, BEVEL_DARK);
    }

    /// A draggable dialog frame.  Returns true when its close box is clicked.
    pub fn frame(&mut self, wid: u64, r: &mut Rect, title: &str) -> bool {
        let p = self.s.ptr;
        let (sw, sh) = self.c.size();
        let title_bar = Rect::new(r.x, r.y, r.w - 34.0, 30.0);
        if !self.blocked() && self.s.active.is_none() && p.pressed && title_bar.contains(p.pos) {
            self.s.active = Some(wid);
            self.s.drag = (p.pos.0 - r.x, p.pos.1 - r.y);
        }
        if self.s.active == Some(wid) && p.down {
            r.x = (p.pos.0 - self.s.drag.0).clamp(-r.w + 60.0, sw - 60.0);
            r.y = (p.pos.1 - self.s.drag.1).clamp(0.0, sh - 30.0);
        }
        if r.contains(p.pos) {
            self.s.over_ui = true;
        }
        self.c.fill(*r, FRAME_BG);
        self.c.outline(*r, ORANGE);
        self.c.fill(Rect::new(r.x, r.y, r.w, 30.0), ORANGE);
        self.c.text(
            r.x + 10.0,
            r.y + 2.0,
            if title == "Options" { "設定" } else { "記録" },
            Face::Mincho,
            18.0,
            INK,
        );
        self.bold(r.x + 57.0, r.y + 3.0, &title.to_uppercase(), 19.0, INK);
        self.stripes(Rect::new(r.right() - 138.0, r.y + 6.0, 98.0, 18.0), INK);
        // close box
        let cb = Rect::new(r.right() - 28.0, r.y + 7.0, 18.0, 18.0);
        let (hover, clicked) = self.interact(wid ^ 0xC105E, cb);
        let col = if hover { WHITE } else { INK };
        let (x0, y0, x1, y1) = (cb.x + 5.0, cb.y + 5.0, cb.right() - 5.0, cb.bottom() - 5.0);
        self.c.line((x0, y0), (x1, y1), 1.6, col);
        self.c.line((x1, y0), (x0, y1), 1.6, col);
        clicked
    }

    pub fn button(&mut self, wid: u64, r: Rect, label: &str, enabled: bool) -> bool {
        let (hover, clicked) = if enabled { self.interact(wid, r) } else { (false, false) };
        let down = hover && self.s.ptr.down && self.s.active == Some(wid);
        let t = self.s.anim(wid, hover, 10.0);
        let bg = if down {
            CONTROL_DOWN
        } else {
            CONTROL_BG.lerp(CONTROL_HOVER, t)
        };
        self.c.fill(r, bg);
        self.c.outline(r, if enabled { ORANGE } else { BEVEL_DARK });
        if enabled {
            let col = OFF_WHITE.lerp(WHITE, t);
            let o = if down { 1.0 / self.c.scale } else { 0.0 };
            self.text_centered(
                Rect::new(r.x + o, r.y + o, r.w, r.h),
                label,
                Face::Regular,
                FONT_NORMAL,
                col,
            );
        } else {
            self.text_etched(r, label, FONT_NORMAL);
        }
        clicked
    }

    /// A row of joined buttons, one per item, with `sel` (if any) shown
    /// pressed in the selection colour.  Returns the item clicked.
    pub fn segmented(&mut self, wid: u64, r: Rect, items: &[&str], sel: Option<usize>, enabled: bool) -> Option<usize> {
        let n = items.len().max(1) as f32;
        let mut out = None;
        for (i, label) in items.iter().enumerate() {
            let x0 = (r.x + r.w * i as f32 / n).round();
            let x1 = (r.x + r.w * (i + 1) as f32 / n).round();
            let b = Rect::new(x0, r.y, x1 - x0, r.h);
            let bid = wid.wrapping_add(i as u64 + 1);
            let (hover, clicked) = if enabled { self.interact(bid, b) } else { (false, false) };
            let t = self.s.anim(bid, hover, 10.0);
            let on = sel == Some(i);
            let bg = if on {
                SELECTION.lerp(ORANGE, t * 0.35)
            } else {
                CONTROL_BG.lerp(CONTROL_HOVER, t)
            };
            self.c.fill(b, bg);
            self.c.outline(b, ORANGE);
            let col = if !enabled {
                DISABLED
            } else if on {
                INK
            } else {
                OFF_WHITE.lerp(WHITE, t)
            };
            let face = if on { Face::Bold } else { Face::Regular };
            self.text_centered(b, &label.to_uppercase(), face, FONT_NORMAL, col);
            if clicked {
                out = Some(i);
            }
        }
        out
    }

    pub fn checkbox(&mut self, wid: u64, x: f32, y: f32, label: &str, v: &mut bool) -> bool {
        let lw = self.c.measure(label, Face::Regular, FONT_NORMAL);
        let full = Rect::new(x, y, 20.0 + lw, 16.0);
        let (hover, clicked) = self.interact(wid, full);
        if clicked {
            *v = !*v;
        }
        let b = Rect::new(x, y + 1.5, 13.0, 13.0);
        self.sunken(b, if hover { ENTRY_BG_HOVER } else { ENTRY_BG });
        if *v {
            self.c.line((b.x + 3.0, b.y + 6.5), (b.x + 5.6, b.y + 9.6), 1.9, WHITE);
            self.c.line((b.x + 5.0, b.y + 9.6), (b.x + 10.2, b.y + 3.2), 1.9, WHITE);
        }
        let col = if hover { WHITE } else { OFF_WHITE };
        let lh = self.c.line_height(Face::Regular, FONT_NORMAL);
        self.text(x + 20.0, y + (16.0 - lh) / 2.0 + 0.5, label, FONT_NORMAL, col);
        clicked
    }

    pub fn combo(&mut self, wid: u64, r: Rect, items: &[&str], sel: &mut usize) -> bool {
        let mut changed = false;
        if let Some((o, i)) = self.s.pick {
            if o == wid {
                changed = *sel != i;
                *sel = i;
                self.s.pick = None;
            }
        }
        let (hover, _) = self.interact(wid, r);
        let open = self.s.popup.as_ref().is_some_and(|p| p.owner == wid);
        if hover && self.s.ptr.pressed && !open {
            let row_h = 20.0;
            let h = items.len() as f32 * row_h + 4.0;
            let (_, sh) = self.c.size();
            let y = if r.bottom() + h > sh { r.y - h } else { r.bottom() };
            self.s.popup = Some(Popup {
                owner: wid,
                rect: Rect::new(r.x, y, r.w, h),
                items: items.iter().map(|s| s.to_string()).collect(),
                selected: *sel,
                row_h,
            });
            self.s.active = None;
        }
        self.sunken(r, if hover || open { ENTRY_BG_HOVER } else { ENTRY_BG });
        let label = items.get(*sel).copied().unwrap_or("");
        self.c.set_clip(Some(Rect::new(r.x, r.y, r.w - r.h, r.h)));
        self.text_in(
            r,
            7.0,
            label,
            Face::Regular,
            FONT_NORMAL,
            if hover { WHITE } else { OFF_WHITE },
        );
        self.c.set_clip(None);
        let a = Rect::new(r.right() - r.h + 1.0, r.y + 1.0, r.h - 2.0, r.h - 2.0);
        self.raised(a, CONTROL_BG);
        let (cx, cy) = (a.x + a.w / 2.0, a.y + a.h / 2.0 + 0.5);
        self.c
            .fill_poly(&[(cx - 4.0, cy - 2.0), (cx + 4.0, cy - 2.0), (cx, cy + 2.5)], OFF_WHITE);
        changed
    }

    /// Draw the open combo list (call once, after everything else).
    pub fn draw_popup(&mut self) {
        let Some(p) = &self.s.popup else { return };
        let (rect, items, selected, row_h) = (p.rect, p.items.clone(), p.selected, p.row_h);
        let pos = self.s.ptr.pos;
        self.c
            .fill(Rect::new(rect.x + 2.0, rect.y + 3.0, rect.w, rect.h), Rgba(0, 0, 0, 80));
        self.c.fill(rect, ENTRY_BG);
        self.c.outline(rect, ORANGE);
        for (i, it) in items.iter().enumerate() {
            let rr = Rect::new(rect.x + 2.0, rect.y + 2.0 + i as f32 * row_h, rect.w - 4.0, row_h);
            let hover = rr.contains(pos);
            if hover {
                self.c.fill(rr, SELECTION);
            }
            let col = if hover {
                INK
            } else if i == selected {
                ORANGE
            } else {
                OFF_WHITE
            };
            self.text_in(rr, 6.0, it, Face::Regular, FONT_NORMAL, col);
        }
    }

    /// A horizontal slider with tick marks.  Returns true while it changes.
    pub fn slider(&mut self, wid: u64, r: Rect, lo: f64, hi: f64, step: f64, v: &mut f64) -> bool {
        let (hover, _) = self.interact(wid, r);
        let p = self.s.ptr;
        let track = Rect::new(r.x + 5.0, r.y + 7.0, r.w - 10.0, 5.0);
        let mut changed = false;
        if self.s.active == Some(wid) && p.down {
            let t = ((p.pos.0 - track.x) / track.w).clamp(0.0, 1.0) as f64;
            let mut nv = lo + t * (hi - lo);
            if step > 0.0 {
                nv = lo + ((nv - lo) / step).round() * step;
            }
            nv = nv.clamp(lo, hi);
            if (nv - *v).abs() > 1e-9 {
                *v = nv;
                changed = true;
            }
        }
        let t = if hi > lo {
            ((*v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let segment = track.w / 36.0;
        for i in 0..36 {
            self.c.fill(
                Rect::new(track.x + i as f32 * segment, track.y - 2.0, segment - 1.5, 9.0),
                if (i as f32 + 0.5) < 36.0 * t { MINT } else { BEVEL_DARK },
            );
        }
        for i in 0..=10 {
            let x = track.x + track.w * i as f32 / 10.0;
            self.c.vline(
                x.round(),
                r.y + 16.0,
                if i % 5 == 0 { 5.0 } else { 3.0 },
                Rgba(170, 170, 170, 150),
            );
        }
        let tx = track.x + track.w * t;
        let thumb = Rect::new(tx - 2.5, r.y + 1.0, 5.0, 16.0);
        let hot = hover || self.s.active == Some(wid);
        self.c.fill(thumb, if hot { WHITE } else { ORANGE });
        changed
    }

    /// Property-sheet tabs; draw the page first, then these over its top edge.
    pub fn tabs(&mut self, wid: u64, x: f32, y: f32, names: &[&str], sel: &mut usize) {
        let mut tx = x;
        let h = 26.0;
        for (i, name) in names.iter().enumerate() {
            let w = self.c.measure(name, Face::Regular, FONT_NORMAL) + 30.0;
            let active = i == *sel;
            let r = if active {
                Rect::new(tx, y, w, h + 2.0)
            } else {
                Rect::new(tx, y + 3.0, w, h - 3.0)
            };
            let tid = wid.wrapping_add(i as u64 + 1);
            let (hover, _) = self.interact(tid, r);
            if hover && self.s.ptr.pressed {
                *sel = i;
            }
            self.c.fill(
                r,
                if active {
                    ORANGE
                } else if hover {
                    CONTROL_HOVER
                } else {
                    TAB_BG
                },
            );
            self.c.outline(r, if active { ORANGE } else { BEVEL_LIGHT });
            self.text_centered(
                r,
                &name.to_uppercase(),
                Face::Bold,
                15.0,
                if active { INK } else { ORANGE },
            );
            tx += w + 2.0;
        }
    }

    /// A list row; returns (clicked, double-clicked).
    /// `clip` limits where the row reacts to the pointer (scrolled lists).
    pub fn row(&mut self, wid: u64, r: Rect, clip: Rect, cols: &[(f32, &str)], selected: bool) -> (bool, bool) {
        let (hover, _) = if clip.contains(self.s.ptr.pos) {
            self.interact(wid, r)
        } else {
            (false, false)
        };
        let mut clicked = false;
        let mut dbl = false;
        if hover && self.s.ptr.pressed {
            clicked = true;
            dbl = self.double_click(wid);
        }
        if selected {
            self.c.fill(r, SELECTION);
        } else if hover {
            self.c.fill(r, Rgba(255, 255, 255, 14));
        }
        for &(x, t) in cols {
            let col = if selected { INK } else { OFF_WHITE };
            self.text_in(
                Rect::new(r.x + x, r.y, r.w - x, r.h),
                6.0,
                t,
                Face::Regular,
                FONT_NORMAL,
                col,
            );
        }
        (clicked, dbl)
    }

    /// A vertical scroll bar for `content` logical pixels shown in `view`.
    pub fn scrollbar(&mut self, wid: u64, r: Rect, content: f32, view: f32, scroll: &mut f32) {
        let max = (content - view).max(0.0);
        *scroll = scroll.clamp(0.0, max);
        self.sunken(r, ENTRY_BG);
        if max <= 0.0 {
            return;
        }
        let th = (r.h * view / content).max(18.0);
        let ty = r.y + (r.h - th) * (*scroll / max);
        let thumb = Rect::new(r.x + 1.0, ty, r.w - 2.0, th);
        let (hover, _) = self.interact(wid, thumb);
        let p = self.s.ptr;
        if hover && p.pressed {
            self.s.drag = (0.0, p.pos.1 - ty);
        }
        if self.s.active == Some(wid) && p.down {
            let t = ((p.pos.1 - self.s.drag.1 - r.y) / (r.h - th)).clamp(0.0, 1.0);
            *scroll = t * max;
        }
        let hot = hover || self.s.active == Some(wid);
        self.raised(thumb, if hot { CONTROL_HOVER } else { CONTROL_BG });
    }

    /// Diagonal hatching bounded by a rectangular plate.
    pub fn stripes(&mut self, r: Rect, color: Rgba) {
        let mut x = r.x;
        let dx = r.h * 0.55;
        while x + dx + 6.0 <= r.right() {
            self.c.fill_poly(
                &[
                    (x, r.bottom()),
                    (x + dx, r.y),
                    (x + dx + 6.0, r.y),
                    (x + 6.0, r.bottom()),
                ],
                color,
            );
            x += 11.0;
        }
    }

    pub fn menu_item(
        &mut self,
        wid: u64,
        x: f32,
        y: f32,
        label: &str,
        number: usize,
        enabled: bool,
        focused: bool,
    ) -> (bool, bool) {
        let r = Rect::new(x, y, 264.0, 31.0);
        let (hover, clicked) = if enabled { self.interact(wid, r) } else { (false, false) };
        let t = self.s.anim(wid, enabled && (hover || focused), 12.0);
        let bg = ENTRY_BG.lerp(ORANGE, t);
        let fg = ORANGE.lerp(INK, t);
        self.c.fill(r, bg);
        self.c.outline(r, BEVEL_LIGHT.lerp(ORANGE, t));
        self.text_centered(
            Rect::new(x, y, 36.0, r.h),
            &format!("{number:02}"),
            Face::Mono,
            15.0,
            fg,
        );
        self.c.vline(x + 35.0, y + 5.0, 21.0, fg);
        self.text_in(r, 47.0, label, Face::Bold, 18.0, OFF_WHITE.lerp(INK, t));
        self.c.fill_poly(
            &[(x + 245.0, y + 10.0), (x + 253.0, y + 15.5), (x + 245.0, y + 21.0)],
            fg,
        );
        (hover, clicked)
    }
}
