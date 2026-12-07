//! `.PC2` 2D pictures placed in 3D: loader and draw paths from
//! `impulse/src/i2dpict.c`.
//!
//! A field's `PC2` entries are drawn immediately with `BiOvwPc2` (flat on the
//! ground, before the z-sorted pass), while `PLT` entries are inserted into the
//! sorted buffer with `BiInsPc2` and drawn by `BiFlushDrawPc2`.

use std::rc::Rc;

use super::calc::*;
use super::gfx::{Gfx, ObjKind};
use super::text::*;
use super::types::*;

pub const BIP2_PSET: usize = 0;
pub const BIP2_POLYLINE: usize = 1;
pub const BIP2_LINESEQ: usize = 2;
pub const BIP2_POLYG: usize = 3;
const BIP2_ENDPICT: usize = 4;
const BIP2_REM: usize = 5;

const P2_CMD: &[&str] = &["PST", "PLL", "LSQ", "PLG", "ENDPICT", "REM"];
const OBJ_CMD: &[&str] = &["COL", "VER", "DST", "ENDO"];
const VISIDISTDEFAULT: f64 = 8000000.0;

#[derive(Clone, Debug)]
pub struct Pc2Obj {
    pub obj_type: usize,
    pub visi_dist: f64,
    pub cen: Point2,
    pub col: Color,
    pub p: Vec<Point2>,
}

#[derive(Clone, Debug)]
pub struct Pc2 {
    pub obj: Vec<Pc2Obj>,
    pub min: Point2,
    pub max: Point2,
}

impl Pc2 {
    /// `BiLoadPc2`: the same parser fed from a file.
    pub fn load_file(vfs: &crate::vfs::Vfs, fn_org: &str) -> Option<Pc2> {
        Self::load_from_lines(&vfs.lines(&crate::vfs::constrain_file_name(fn_org))?)
    }

    /// `BiLoadPc2FromString`
    pub fn load_from_lines(lines: &[String]) -> Option<Pc2> {
        let mut src = LineSourceEx::new(lines);
        let first = src.get().unwrap_or_default();
        if !capitalize(&first).starts_with("PICT2") {
            return None;
        }
        let mut objs: Vec<Pc2Obj> = Vec::new();
        while let Some(line) = src.get() {
            let av = arguments(&line);
            if av.is_empty() {
                continue;
            }
            let cmd = command_number(&av[0], P2_CMD)?;
            match cmd {
                BIP2_REM => {}
                BIP2_PSET | BIP2_POLYLINE | BIP2_LINESEQ | BIP2_POLYG => objs.push(read_standard_obj(&mut src, cmd)?),
                BIP2_ENDPICT => return Some(generate(objs)),
                _ => unreachable!(),
            }
        }
        None
    }
}

/// `BiP2ReadStandardObj`
fn read_standard_obj(src: &mut LineSourceEx, obj_type: usize) -> Option<Pc2Obj> {
    let mut o = Pc2Obj {
        obj_type,
        visi_dist: VISIDISTDEFAULT,
        cen: Point2::default(),
        col: Color::rgb(255, 255, 255),
        p: Vec::new(),
    };
    while let Some(line) = src.get() {
        let av = arguments(&line);
        if av.is_empty() {
            continue;
        }
        let cmd = command_number(&av[0], OBJ_CMD)?;
        match cmd {
            0 => {
                if av.len() < 4 {
                    return None;
                }
                o.col = Color::rgb(atoi(&av[1]), atoi(&av[2]), atoi(&av[3]));
            }
            1 => {
                if av.len() < 3 {
                    return None;
                }
                o.p.push(Point2::new(atof(&av[1]), atof(&av[2])));
            }
            2 => {
                if av.len() < 2 {
                    return None;
                }
                o.visi_dist = atof(&av[1]);
            }
            3 => return Some(o),
            _ => unreachable!(),
        }
    }
    None
}

/// `BiP2Generate`
fn generate(mut objs: Vec<Pc2Obj>) -> Pc2 {
    if objs.is_empty() {
        return Pc2 {
            obj: objs,
            min: Point2::default(),
            max: Point2::default(),
        };
    }
    let mut min = Point2::new(0x7fffffff as f64, 0x7fffffff as f64);
    let mut max = Point2::new(-0x7fffffff as f64, -0x7fffffff as f64);
    for o in objs.iter_mut() {
        let mut sum = Point2::default();
        for q in &o.p {
            min.x = if min.x < q.x { min.x } else { q.x };
            min.y = if min.y < q.y { min.y } else { q.y };
            max.x = if max.x > q.x { max.x } else { q.x };
            max.y = if max.y > q.y { max.y } else { q.y };
            sum.x += q.x;
            sum.y += q.y;
        }
        let n = o.p.len() as f64;
        o.cen = Point2::new(sum.x / n, sum.y / n);
    }
    Pc2 { obj: objs, min, max }
}

impl Gfx {
    fn p2_visibility_check(&self, ob: &Pc2Obj, ov_axs: &AxisF) -> bool {
        let div = conv_l2g(&Point::new(ob.cen.x, ob.cen.y, 0.0), ov_axs);
        bi_abs(div.x) <= ob.visi_dist && bi_abs(div.y) <= ob.visi_dist && bi_abs(div.z) <= ob.visi_dist
    }

    fn p2_inside_viewport(&self, pic: &Pc2, ov_axs: &AxisF) -> (bool, bool) {
        let edg = [
            conv_l2g(&Point::new(pic.min.x, pic.min.y, 0.0), ov_axs),
            conv_l2g(&Point::new(pic.max.x, pic.min.y, 0.0), ov_axs),
            conv_l2g(&Point::new(pic.max.x, pic.max.y, 0.0), ov_axs),
            conv_l2g(&Point::new(pic.min.x, pic.max.y, 0.0), ov_axs),
        ];
        self.check_inside_viewport(&edg)
    }

    /// `BiOvwPc2`.  The original also wraps the drawing in
    /// `BiPushMatrix`/`BiPopMatrix`, which only matters for the hardware
    /// back ends; popping recomputes the identical conversion axis.
    pub fn ovw_pc2(&mut self, pic: &Pc2, pnt: &PosAtt) {
        let ov_axs = conv_axis_l2g_f(&make_axisf(pnt), &self.cnv_axs);
        let (inside, ov_clp) = self.p2_inside_viewport(pic, &ov_axs);
        if inside {
            self.draw_pc2_objects(pic, &ov_axs, ov_clp);
            if self.rend_link {
                self.render_pc2(pic, &ov_axs, false);
            }
        }
    }

    /// `BiInsPc2`
    pub fn ins_pc2(&mut self, pic: &Rc<Pc2>, pos: &PosAtt) {
        let ov_axs = conv_axis_l2g_f(&make_axisf(pos), &self.cnv_axs);
        let (inside, ov_clp) = self.p2_inside_viewport(pic, &ov_axs);
        if inside {
            if self.rend_link {
                self.render_pc2(pic, &ov_axs, true);
            }
            self.new_3d_object(
                self.r.tmp.lay.obj_pict2,
                ov_axs.p.z,
                Color::default(),
                ObjKind::Pict2 {
                    clip: ov_clp,
                    axs: ov_axs,
                    pc2: pic.clone(),
                },
            );
        }
    }

    /// `BiRenderPc2`: overwrite pictures go to the renderer without the
    /// z-buffer, inserted ones with it.
    fn render_pc2(&mut self, pic: &Pc2, ov_axs: &AxisF, z_buf: bool) {
        let l2g = |q: &Point2| conv_l2g(&Point::new(q.x, q.y, 0.0), ov_axs);
        for ob in &pic.obj {
            if !self.p2_visibility_check(ob, ov_axs) {
                continue;
            }
            self.render.set_z_buffer(z_buf);
            match ob.obj_type {
                BIP2_PSET => {
                    for q in &ob.p {
                        let t = l2g(q);
                        self.render.draw_pset(&t, &ob.col);
                    }
                }
                BIP2_POLYLINE | BIP2_LINESEQ => {
                    let step = if ob.obj_type == BIP2_POLYLINE { 1 } else { 2 };
                    let mut i = 0;
                    while i + 1 < ob.p.len() {
                        let (a, b) = (l2g(&ob.p[i]), l2g(&ob.p[i + 1]));
                        self.render.draw_line(&mut self.r, &a, &b, &ob.col);
                        i += step;
                    }
                }
                BIP2_POLYG => {
                    let (stk, ok) = self.r.tmp.push(self.r.tmp.lay.bipoint * ob.p.len());
                    if ok {
                        let tab: Vec<Point> = ob.p.iter().map(l2g).collect();
                        self.render.draw_polygon_two_side(&tab, &ob.col);
                        self.r.tmp.pop(stk);
                    }
                }
                _ => {}
            }
        }
    }

    /// `BiFlushDrawPc2`
    pub fn flush_draw_pc2(&mut self, pic: &Pc2, axs: &AxisF, clip: bool) {
        self.draw_pc2_objects(pic, axs, clip);
    }

    fn draw_pc2_objects(&mut self, pic: &Pc2, ov_axs: &AxisF, ov_clp: bool) {
        for ob in &pic.obj {
            if self.p2_visibility_check(ob, ov_axs) {
                match ob.obj_type {
                    BIP2_PSET => self.draw_pc2_pset3(ob, ov_axs),
                    BIP2_POLYLINE => self.draw_pc2_polyline3(ob, ov_axs, ov_clp),
                    BIP2_LINESEQ => self.draw_pc2_lineseq3(ob, ov_axs, ov_clp),
                    BIP2_POLYG => self.draw_pc2_polygon3(ob, ov_axs, ov_clp),
                    _ => {}
                }
            }
        }
    }

    fn draw_pc2_pset3(&mut self, ob: &Pc2Obj, ov_axs: &AxisF) {
        for q in &ob.p {
            let tmp = conv_l2g(&Point::new(q.x, q.y, 0.0), ov_axs);
            if self.prj.nearz <= tmp.z && tmp.z <= self.prj.farz {
                let scn = project(&tmp, &self.prj);
                self.r.draw_pset_2d(&scn, &ob.col);
            }
        }
    }

    fn draw_pc2_polyline3(&mut self, ob: &Pc2Obj, ov_axs: &AxisF, ov_clp: bool) {
        let n = ob.p.len();
        if n == 0 {
            return;
        }
        if !ov_clp {
            let tmp = conv_l2g(&Point::new(ob.p[0].x, ob.p[0].y, 0.0), ov_axs);
            let mut s2 = project(&tmp, &self.prj);
            for q in &ob.p[1..] {
                let s1 = s2;
                let tmp = conv_l2g(&Point::new(q.x, q.y, 0.0), ov_axs);
                s2 = project(&tmp, &self.prj);
                self.r.draw_line_2d(&s1, &s2, &ob.col);
            }
        } else {
            for i in 0..n - 1 {
                let l = [
                    conv_l2g(&Point::new(ob.p[i].x, ob.p[i].y, 0.0), ov_axs),
                    conv_l2g(&Point::new(ob.p[i + 1].x, ob.p[i + 1].y, 0.0), ov_axs),
                ];
                if l[0].z > self.prj.nearz || l[1].z > self.prj.nearz {
                    let l = near_clip_line(&l, self.prj.nearz);
                    let s1 = project(&l[0], &self.prj);
                    let s2 = project(&l[1], &self.prj);
                    self.r.draw_line_2d(&s1, &s2, &ob.col);
                }
            }
        }
    }

    fn draw_pc2_lineseq3(&mut self, ob: &Pc2Obj, ov_axs: &AxisF, ov_clp: bool) {
        let n = ob.p.len();
        let mut i = 0usize;
        while i + 1 < n {
            let mut l = [
                conv_l2g(&Point::new(ob.p[i].x, ob.p[i].y, 0.0), ov_axs),
                conv_l2g(&Point::new(ob.p[i + 1].x, ob.p[i + 1].y, 0.0), ov_axs),
            ];
            if l[0].z > self.prj.nearz || l[1].z > self.prj.nearz {
                if ov_clp {
                    l = near_clip_line(&l, self.prj.nearz);
                }
                let s1 = project(&l[0], &self.prj);
                let s2 = project(&l[1], &self.prj);
                self.r.draw_line_2d(&s1, &s2, &ob.col);
            }
            i += 2;
        }
    }

    fn draw_pc2_polygon3(&mut self, ob: &Pc2Obj, ov_axs: &AxisF, ov_clp: bool) {
        let n = ob.p.len();
        if !ov_clp {
            let (stk, ok) = self.r.tmp.push(self.r.tmp.lay.bipoints * n);
            if ok {
                let s: Vec<PointS> =
                    ob.p.iter()
                        .map(|q| project(&conv_l2g(&Point::new(q.x, q.y, 0.0), ov_axs), &self.prj))
                        .collect();
                self.r.draw_polyg_2d(&s, &ob.col);
                self.r.tmp.pop(stk);
            }
        } else {
            let (stk, sok) = self.r.tmp.push(self.r.tmp.lay.bipoints * n * 4);
            let t1 = self.r.tmp.get(self.r.tmp.lay.bipoint * n);
            let t2 = self.r.tmp.get(self.r.tmp.lay.bipoint * n * 4);
            if sok && t1 && t2 {
                let tab1: Vec<Point> =
                    ob.p.iter()
                        .map(|q| conv_l2g(&Point::new(q.x, q.y, 0.0), ov_axs))
                        .collect();
                let clp = tab1.iter().any(|v| v.z < self.prj.nearz);
                let s: Vec<PointS> = if clp {
                    near_clip_polyg(&tab1, self.prj.nearz)
                        .iter()
                        .map(|v| project(v, &self.prj))
                        .collect()
                } else {
                    tab1.iter().map(|v| project(v, &self.prj)).collect()
                };
                self.r.draw_polyg_2d(&s, &ob.col);
                self.r.tmp.pop(stk);
            }
        }
    }
}
