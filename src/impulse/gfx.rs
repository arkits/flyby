//! Port of the software (non-`BIACCEL3D`) 3D pipeline:
//! `impulse/src/i3dg.c`, `i3dgobj.c` and `i3dgbbox.c`.
//!
//! Primitives are "inserted" into a z-sorted object tree during a frame and
//! drawn back-to-front by [`Gfx::flush_buffer`] (painter's algorithm), while
//! "overwrite" primitives are rasterised immediately.  Only the perspective
//! projection mode is ported because FLYBY2 never selects orthographic mode.

use std::rc::Rc;

use super::calc::*;
use super::pc2::Pc2;
use super::raster::Raster;
use super::render::Render;
use super::srf::Srf;
use super::types::*;

pub enum ObjKind {
    Line {
        clip: bool,
        p: [Point; 2],
    },
    Polygon {
        clip: bool,
        cen: Point,
        p: Vec<Point>,
        nom_sw: bool,
        nom: Point,
    },
    /// `BIOBJ_RPOLYGON` (`BiInsRoundPolyg`, used by solid smoke)
    RPolygon {
        clip: bool,
        cen: Point,
        p: Vec<Point>,
        n: Vec<Point>,
    },
    SrfModel {
        clip: bool,
        axs: AxisF,
        mdl: Rc<Srf>,
    },
    Pict2 {
        clip: bool,
        axs: AxisF,
        pc2: Rc<Pc2>,
    },
}

/// `BIOBJECT` (stored in an arena; links are indices).
pub struct Obj {
    pub prev: Option<usize>,
    pub next: Option<usize>,
    pub tree_prev: Option<usize>,
    pub tree_next: Option<usize>,
    pub col: Color,
    pub z: f64,
    pub kind: ObjKind,
}

const MX_CNVAXS: usize = 16;

pub struct Gfx {
    pub r: Raster,
    pub shad_mode: bool,
    pub prj: Proj,
    pub fov_left: f64,
    pub fov_right: f64,
    pub fov_up: f64,
    pub fov_down: f64,
    /// Global -> Viewing
    pub eye_axs: AxisF,
    /// Model -> Global
    pub mdl_axs: AxisF,
    /// Model -> Viewing
    pub cnv_axs: AxisF,
    axs_stack: Vec<AxisF>,
    pub light_pos: Point,
    pub rel_light_pos: Point,
    objs: Vec<Obj>,
    obj_top: Option<usize>,
    obj_tree: Option<usize>,
    /// The rendering module (`irender*.c`); its state persists between
    /// renders as the C statics do.
    pub render: Box<Render>,
    /// `BiRendLinkFlag`
    pub rend_link: bool,
}

impl Gfx {
    /// `BiGraphInitialize` + `BiGraphSetBuffer2/3` with `BIWORKSIZE` buffers.
    pub fn new(win_x: i32, win_y: i32) -> Self {
        let id = make_axisf(&BI_ORG_PA);
        Gfx {
            r: Raster::new(win_x, win_y),
            shad_mode: false,
            prj: Proj::default(),
            fov_left: 0.0,
            fov_right: 0.0,
            fov_up: 0.0,
            fov_down: 0.0,
            eye_axs: id,
            mdl_axs: id,
            cnv_axs: id,
            axs_stack: Vec::new(),
            light_pos: Point::new(0.0, 10000.0, -5000.0),
            rel_light_pos: Point::default(),
            objs: Vec::new(),
            render: Box::new(Render::new()),
            rend_link: false,
            obj_top: None,
            obj_tree: None,
        }
    }

    /// `BiGetWindowSize`
    pub fn window_size(&self) -> (i32, i32) {
        (self.r.win_x, self.r.win_y)
    }

    /// `BiGetStdProjection` (winscsv version)
    pub fn std_projection(&self) -> Proj {
        let (wid, hei) = self.window_size();
        let magx = wid as f64 / 1.41421356;
        Proj {
            lx: wid,
            ly: hei,
            cx: wid / 2,
            cy: hei / 2,
            magx,
            magy: magx,
            nearz: 2.5,
            farz: 10000.0,
        }
    }

    /// `BiSetShadMode`
    pub fn set_shad_mode(&mut self, on: bool) {
        self.shad_mode = on;
    }

    /// `BiSetProjection`
    pub fn set_projection(&mut self, prj: &Proj) {
        self.prj = *prj;
        self.fov_left = prj.cx as f64 / prj.magx;
        self.fov_right = (prj.lx as f64 - prj.cx as f64) / prj.magx;
        self.fov_up = prj.cy as f64 / prj.magy;
        self.fov_down = (prj.ly as f64 - prj.cy as f64) / prj.magy;
        if self.rend_link {
            let (w, h) = self.window_size();
            self.render.reset_projection(prj, w, h);
        }
    }

    /// `BiRenderResetLightPosition`
    fn render_reset_light(&mut self) {
        let lit = conv_l2g(&self.light_pos, &self.cnv_axs);
        self.render.set_light_position(&lit);
    }

    /// `BiRenderOpen(fn,BIRENDER_TIFF,wid,hei)`
    pub fn render_open(&mut self, file_name: &str, wid: i32, hei: i32) {
        self.render.open(file_name, wid, hei, self.prj.farz);
        let prj = self.prj;
        let (w, h) = self.window_size();
        self.render.reset_projection(&prj, w, h);
        self.render_reset_light(); // BiRenderResetEyePosition
        self.rend_link = true;
    }

    /// `BiRenderClose`: the TIFF file name and contents.
    pub fn render_close(&mut self) -> Option<(String, Vec<u8>)> {
        if !self.rend_link {
            return None;
        }
        self.rend_link = false;
        self.render.close()
    }

    /// `BiRenderLinkPolygon2`/`BiRenderLinkRect2`: window to render-buffer
    /// coordinates.
    fn render_scale(&self, s: &PointS) -> PointS {
        let (w, h) = self.window_size();
        self.render.scale_2d(s, w, h)
    }

    /// `BiClearScreen`
    pub fn clear_screen(&mut self) {
        self.r.clear_screen();
    }

    /// `BiStartBuffer`
    pub fn start_buffer(&mut self, eye: &PosAtt) {
        self.eye_axs = make_axisf(eye);
        self.r.tmp.reset();
        self.rel_light_pos = conv_g2l(&self.light_pos, &self.eye_axs);
        self.clear_3d_object();
        self.clear_local_matrix();
        if self.rend_link {
            self.render_reset_light(); // BiRenderResetEyePosition
            self.render_reset_light(); // BiRenderResetLightPosition
            self.render.clear_z_buffer(self.prj.farz);
        }
    }

    /// `BiClearLocalMatrix`
    pub fn clear_local_matrix(&mut self) {
        self.mdl_axs = make_axisf(&BI_ORG_PA);
        self.cnv_axs = conv_axis_g2l_f(&self.mdl_axs, &self.eye_axs);
    }

    /// `BiPushMatrix`
    pub fn push_matrix(&mut self, pos: &PosAtt) -> bool {
        let axs = make_axisf(pos);
        if self.axs_stack.len() < MX_CNVAXS {
            self.axs_stack.push(self.mdl_axs);
            self.mdl_axs = conv_axis_l2g_f(&axs, &self.mdl_axs);
            self.cnv_axs = conv_axis_g2l_f(&self.mdl_axs, &self.eye_axs);
            true
        } else {
            false
        }
    }

    /// `BiPopMatrix`
    pub fn pop_matrix(&mut self) -> bool {
        if let Some(m) = self.axs_stack.pop() {
            self.mdl_axs = m;
            self.cnv_axs = conv_axis_g2l_f(&self.mdl_axs, &self.eye_axs);
            true
        } else {
            false
        }
    }

    /// `BiSetLightPosition`
    pub fn set_light_position(&mut self, p: &Point) {
        self.light_pos = *p;
        self.rel_light_pos = conv_g2l(&self.light_pos, &self.eye_axs);
        if self.rend_link {
            self.render_reset_light();
        }
    }

    /* ------------------------------------------------------ i3dgbbox.c */

    /// `BiCheckInsideViewPortPers`: returns (inside, clip)
    pub fn check_inside_viewport(&self, p: &[Point]) -> (bool, bool) {
        let mut nea = 1;
        let mut fa = 1;
        let mut left = 1;
        let mut right = 1;
        let mut up = 1;
        let mut down = 1;
        let mut clip = false;
        let nearz = self.prj.nearz;
        for q in p {
            let zz = if q.z > nearz { q.z } else { nearz };
            let x = q.x / zz;
            let y = q.y / zz;
            if q.z >= nearz {
                nea = 0;
            } else {
                clip = true;
            }
            if q.z <= self.prj.farz {
                fa = 0;
            }
            if x <= self.fov_right {
                right = 0;
            }
            if x >= -self.fov_left {
                left = 0;
            }
            if y <= self.fov_up {
                up = 0;
            }
            if y >= -self.fov_down {
                down = 0;
            }
        }
        (nea + fa + up + down + right + left == 0, clip)
    }

    /// `BiBboxInsideViewPort` (note the original's corner list, reproduced
    /// verbatim: it does not enumerate all eight corners).
    pub fn bbox_inside_viewport(&self, bbox: &[Point; 2]) -> (bool, bool) {
        let edg = [
            bbox[0],
            Point::new(bbox[0].x, bbox[1].y, bbox[0].z),
            Point::new(bbox[1].x, bbox[0].y, bbox[0].z),
            Point::new(bbox[1].x, bbox[1].y, bbox[0].z),
            bbox[1],
            Point::new(bbox[0].x, bbox[1].y, bbox[1].z),
            Point::new(bbox[1].x, bbox[0].y, bbox[1].z),
            Point::new(bbox[0].x, bbox[0].y, bbox[1].z),
        ];
        self.check_inside_viewport(&edg)
    }

    /* ------------------------------------------------------- i3dgobj.c */

    fn clear_3d_object(&mut self) {
        self.objs.clear();
        self.obj_top = None;
        self.obj_tree = None;
    }

    /// `BiNew3dObject`: allocates from the scratch budget and links the new
    /// object into the depth-sorted tree.
    pub fn new_3d_object(&mut self, alloc: usize, z: f64, col: Color, kind: ObjKind) -> bool {
        if !self.r.tmp.get(alloc) {
            return false;
        }
        let id = self.objs.len();
        self.objs.push(Obj {
            prev: None,
            next: None,
            tree_prev: None,
            tree_next: None,
            col,
            z,
            kind,
        });
        self.attach_new_3d_obj(id);
        true
    }

    /// `BiAttachNew3dObj`, including the "Refine Tree" rotations.
    fn attach_new_3d_obj(&mut self, neo: usize) {
        let Some(root) = self.obj_tree else {
            self.obj_tree = Some(neo);
            self.obj_top = Some(neo);
            return;
        };
        let nz = self.objs[neo].z;
        let mut seek = root;
        loop {
            if self.objs[seek].z >= nz {
                if let Some(tn) = self.objs[seek].tree_next {
                    seek = tn;
                    continue;
                }
                self.objs[seek].tree_next = Some(neo);
                let snext = self.objs[seek].next;
                self.objs[neo].prev = Some(seek);
                self.objs[neo].next = snext;
                self.objs[seek].next = Some(neo);
                if let Some(n) = snext {
                    self.objs[n].prev = Some(neo);
                }
                self.refine_after(neo);
                break;
            } else {
                if let Some(tp) = self.objs[seek].tree_prev {
                    seek = tp;
                    continue;
                }
                self.objs[seek].tree_prev = Some(neo);
                let sprev = self.objs[seek].prev;
                self.objs[neo].next = Some(seek);
                self.objs[neo].prev = sprev;
                self.objs[seek].prev = Some(neo);
                match sprev {
                    Some(p) => self.objs[p].next = Some(neo),
                    None => self.obj_top = Some(neo),
                }
                self.refine_before(neo);
                break;
            }
        }
    }

    fn refine_after(&mut self, neo: usize) {
        let o = &self.objs;
        let l3 = match o[neo].prev {
            Some(v) if o[v].tree_prev.is_none() => v,
            _ => return,
        };
        let l2 = match o[l3].prev {
            Some(v) if o[v].tree_prev.is_none() => v,
            _ => return,
        };
        let l1 = match o[l2].prev {
            Some(v) if o[v].tree_prev.is_none() => v,
            _ => return,
        };
        let r = match o[l1].prev {
            Some(v) => v,
            None => return,
        };
        let l4 = neo;
        if o[r].tree_next == Some(l1)
            && o[l1].tree_next == Some(l2)
            && o[l2].tree_next == Some(l3)
            && o[l3].tree_next == Some(l4)
        {
            let o = &mut self.objs;
            o[r].tree_next = Some(l4);
            o[l4].tree_prev = Some(l2);
            o[l4].tree_next = None;
            o[l2].tree_prev = Some(l1);
            o[l2].tree_next = Some(l3);
            o[l1].tree_next = None;
            o[l3].tree_next = None;
        }
    }

    fn refine_before(&mut self, neo: usize) {
        let o = &self.objs;
        let l3 = match o[neo].next {
            Some(v) if o[v].tree_next.is_none() => v,
            _ => return,
        };
        let l2 = match o[l3].next {
            Some(v) if o[v].tree_next.is_none() => v,
            _ => return,
        };
        let l1 = match o[l2].next {
            Some(v) if o[v].tree_next.is_none() => v,
            _ => return,
        };
        let r = match o[l1].next {
            Some(v) => v,
            None => return,
        };
        let l4 = neo;
        if o[r].tree_prev == Some(l1)
            && o[l1].tree_prev == Some(l2)
            && o[l2].tree_prev == Some(l3)
            && o[l3].tree_prev == Some(l4)
        {
            let o = &mut self.objs;
            o[r].tree_prev = Some(l4);
            o[l4].tree_prev = None;
            o[l4].tree_next = Some(l2);
            o[l2].tree_prev = Some(l3);
            o[l2].tree_next = Some(l1);
            o[l1].tree_prev = None;
            o[l3].tree_prev = None;
        }
    }

    /* ----------------------------------------------------------- i3dg.c */

    /// `BiInsLine`
    pub fn ins_line(&mut self, p1: &Point, p2: &Point, col: &Color) {
        let tmp = [conv_l2g(p1, &self.cnv_axs), conv_l2g(p2, &self.cnv_axs)];
        let (inside, clip) = self.check_inside_viewport(&tmp);
        if inside {
            if self.rend_link {
                // BiRenderLinkLine
                self.render.set_z_buffer(true);
                self.render.draw_line(&mut self.r, &tmp[0], &tmp[1], col);
            }
            let z = (tmp[0].z + tmp[1].z) / 2.0;
            self.new_3d_object(self.r.tmp.lay.obj_line, z, *col, ObjKind::Line { clip, p: tmp });
        }
    }

    fn flush_draw_line(&mut self, clip: bool, p: &[Point; 2], c: &Color) {
        let q = if clip { near_clip_line(p, self.prj.nearz) } else { *p };
        let s0 = project(&q[0], &self.prj);
        let s1 = project(&q[1], &self.prj);
        self.r.draw_line_2d(&s0, &s1, c);
    }

    /// `BiOvwLine`
    pub fn ovw_line(&mut self, p1: &Point, p2: &Point, col: &Color) {
        let q = [conv_l2g(p1, &self.cnv_axs), conv_l2g(p2, &self.cnv_axs)];
        let (inside, clip) = self.check_inside_viewport(&q);
        if inside {
            if self.rend_link {
                // BiRenderLinkOvwLine
                self.render.set_z_buffer(false);
                self.render.draw_line(&mut self.r, &q[0], &q[1], col);
            }
            let s = if clip { near_clip_line(&q, self.prj.nearz) } else { q };
            let sc0 = project(&s[0], &self.prj);
            let sc1 = project(&s[1], &self.prj);
            self.r.draw_line_2d(&sc0, &sc1, col);
        }
    }

    /// `BiMakeLocal`
    fn make_local(&self, s: &[Point]) -> (Vec<Point>, Point, [Point; 2]) {
        let mut d = Vec::with_capacity(s.len());
        d.push(conv_l2g(&s[0], &self.cnv_axs));
        let mut cen = d[0];
        let mut bx = [d[0], d[0]];
        for q in &s[1..] {
            let v = conv_l2g(q, &self.cnv_axs);
            cen = add(&cen, &v);
            bx[0].x = if bx[0].x < v.x { bx[0].x } else { v.x };
            bx[0].y = if bx[0].y < v.y { bx[0].y } else { v.y };
            bx[0].z = if bx[0].z < v.z { bx[0].z } else { v.z };
            bx[1].x = if bx[1].x > v.x { bx[1].x } else { v.x };
            bx[1].y = if bx[1].y > v.y { bx[1].y } else { v.y };
            bx[1].z = if bx[1].z > v.z { bx[1].z } else { v.z };
            d.push(v);
        }
        let cen = div(&cen, s.len() as f64);
        (d, cen, bx)
    }

    /// `BiInsPolyg`
    pub fn ins_polyg(&mut self, p: &[Point], col: &Color) {
        let np = p.len();
        let (ptr, ok) = self.r.tmp.push(self.r.tmp.lay.bipoint * np);
        if !ok || np == 0 {
            return;
        }
        let (loc, cen, bbox) = self.make_local(p);
        let (inside, clip) = self.bbox_inside_viewport(&bbox);
        if inside {
            let (nom_sw, nom) = if !self.shad_mode {
                (false, Point::default())
            } else {
                // An unwritten (uninitialised) normal in C when degenerate.
                let mut nom = average_normal_vector(&loc).unwrap_or_default();
                if inner(&nom, &loc[0]) > 0.0 {
                    nom = sub(&BI_ORG_P, &nom);
                }
                (true, nom)
            };
            let link = if self.rend_link { Some(loc.clone()) } else { None };
            if !self.new_3d_object(
                self.r.tmp.lay.obj_polygon,
                cen.z,
                *col,
                ObjKind::Polygon {
                    clip,
                    cen,
                    p: loc,
                    nom_sw,
                    nom,
                },
            ) {
                self.r.tmp.pop(ptr);
                return;
            }
            if let Some(loc) = link {
                self.render.set_z_buffer(true);
                if nom_sw {
                    self.render.draw_polygon_one_side(&loc, &nom, col); // BiRenderLinkPolygonOneSide
                } else {
                    self.render.draw_polygon_two_side(&loc, col); // BiRenderLinkPolygonTwoSide
                }
            }
            return;
        }
        self.r.tmp.pop(ptr);
    }

    /// `BiInsPolygFast`
    pub fn ins_polyg_fast(&mut self, p: &[Point], c: Option<&Point>, n: &Point, col: &Color) {
        let np = p.len();
        let cen = match c {
            Some(c) => *c,
            None => {
                let mut cen = p[0];
                for q in &p[1..] {
                    cen = add(&cen, q);
                }
                div(&cen, np as f64)
            }
        };
        let cen = conv_l2g(&cen, &self.cnv_axs);
        let nom = rot_fast_l2g(n, &self.cnv_axs.t);
        if inner(&cen, &nom) > 0.0 {
            return;
        }
        let (ptr, ok) = self.r.tmp.push(self.r.tmp.lay.bipoint * np);
        if !ok {
            return;
        }
        let (loc, _, bbox) = self.make_local(p);
        let (inside, clip) = self.bbox_inside_viewport(&bbox);
        if inside {
            if self.rend_link {
                // BiRenderLinkPolygonOneSide
                self.render.set_z_buffer(true);
                self.render.draw_polygon_one_side(&loc, &nom, col);
            }
            if !self.new_3d_object(
                self.r.tmp.lay.obj_polygon,
                cen.z,
                *col,
                ObjKind::Polygon {
                    clip,
                    cen,
                    p: loc,
                    nom_sw: true,
                    nom,
                },
            ) {
                self.r.tmp.pop(ptr);
            }
            return;
        }
        self.r.tmp.pop(ptr);
    }

    fn flush_draw_polyg(&mut self, clip: bool, cen: &Point, p: &[Point], nom_sw: bool, nom: &Point, c: &Color) {
        let shad = if self.shad_mode && nom_sw {
            self.shad_color(c, cen, nom)
        } else {
            *c
        };
        let n = p.len();
        if !clip {
            let (ptr, ok) = self.r.tmp.push(self.r.tmp.lay.bipoints * n);
            if ok {
                let s: Vec<PointS> = p.iter().map(|q| project(q, &self.prj)).collect();
                self.r.draw_polyg_2d(&s, &shad);
                self.r.tmp.pop(ptr);
            }
        } else {
            let (ptr, qok) = self.r.tmp.push(self.r.tmp.lay.bipoint * n * 2);
            let sok = self.r.tmp.get(self.r.tmp.lay.bipoints * n * 2);
            if qok && sok {
                let q = near_clip_polyg(p, self.prj.nearz);
                let s: Vec<PointS> = q.iter().map(|v| project(v, &self.prj)).collect();
                self.r.draw_polyg_2d(&s, &shad);
                self.r.tmp.pop(ptr);
            }
        }
    }

    /// `BiInsRoundPolyg`: a polygon with per-vertex normals.  Note the
    /// original keeps its scratch allocation when the object allocation
    /// fails (it returns without `BiPopTmpStack`).
    pub fn ins_round_polyg(&mut self, p: &[Point], n: &[Point], col: &Color) {
        let np = p.len();
        let (ptr, ok) = self.r.tmp.push(self.r.tmp.lay.bipoint * np * 2);
        if !ok || np == 0 {
            return;
        }
        let (lp, cen, bbox) = self.make_local(p);
        let (inside, clip) = self.bbox_inside_viewport(&bbox);
        if inside {
            let ln: Vec<Point> = n.iter().map(|v| rot_fast_l2g(v, &self.cnv_axs.t)).collect();
            if self.rend_link {
                // BiRenderDrawRoundPolygonTwoSide (direct: BiZBuffer unchanged)
                self.render.draw_round_polygon_two_side(&lp, &ln, col);
            }
            self.new_3d_object(
                self.r.tmp.lay.obj_rpolygon,
                cen.z,
                *col,
                ObjKind::RPolygon {
                    clip,
                    cen,
                    p: lp,
                    n: ln,
                },
            );
            return;
        }
        self.r.tmp.pop(ptr);
    }

    /// `BiFlushDrawRpolyg`: flat-shaded with the first vertex normal.
    fn flush_draw_rpolyg(&mut self, clip: bool, cen: &Point, p: &[Point], n: &[Point], c: &Color) {
        let shad = if self.shad_mode {
            self.shad_color(c, cen, &n[0])
        } else {
            *c
        };
        let np = p.len();
        if !clip {
            let (ptr, ok) = self.r.tmp.push(self.r.tmp.lay.bipoints * np);
            if ok {
                let s: Vec<PointS> = p.iter().map(|q| project(q, &self.prj)).collect();
                self.r.draw_polyg_2d(&s, &shad);
                self.r.tmp.pop(ptr);
            }
        } else {
            let (ptr, qok) = self.r.tmp.push(self.r.tmp.lay.bipoint * np * 2);
            let sok = self.r.tmp.get(self.r.tmp.lay.bipoints * np * 2);
            if qok && sok {
                let q = near_clip_polyg(p, self.prj.nearz);
                let s: Vec<PointS> = q.iter().map(|v| project(v, &self.prj)).collect();
                self.r.draw_polyg_2d(&s, &shad);
                self.r.tmp.pop(ptr);
            }
        }
    }

    /// `BiFlushBuffer`
    pub fn flush_buffer(&mut self) {
        let objs = std::mem::take(&mut self.objs);
        let mut seek = self.obj_top;
        while let Some(i) = seek {
            let o = &objs[i];
            match &o.kind {
                ObjKind::Line { clip, p } => self.flush_draw_line(*clip, p, &o.col),
                ObjKind::Polygon {
                    clip,
                    cen,
                    p,
                    nom_sw,
                    nom,
                } => self.flush_draw_polyg(*clip, cen, p, *nom_sw, nom, &o.col),
                ObjKind::RPolygon { clip, cen, p, n } => self.flush_draw_rpolyg(*clip, cen, p, n, &o.col),
                ObjKind::SrfModel { clip, axs, mdl } => self.flush_draw_srf(mdl, axs, *clip),
                ObjKind::Pict2 { clip, axs, pc2 } => self.flush_draw_pc2(pc2, axs, *clip),
            }
            seek = o.next;
        }
        self.objs = objs;
        self.clear_3d_object();
    }

    /// `BiShadColor`
    pub fn shad_color(&self, src: &Color, cen: &Point, nom: &Point) -> Color {
        let amb = flt(0.3);
        let spe = flt(0.8);
        let lit = quick_normalize(&sub(&self.rel_light_pos, cen)).0;
        let eye = quick_normalize(cen).0;
        let rnm = quick_normalize(nom).0;
        let rhv = quick_normalize(&sub(&lit, &eye)).0;

        let r_dif = {
            let v = inner(&lit, &rnm);
            if 0.0 > v {
                0.0
            } else {
                v
            }
        };
        let i_dif = c_long((r_dif + amb) * 256.0);
        let r_spe = pow60(bi_abs(inner(&rnm, &rhv)));
        let i_spe = c_long(r_spe * spe * 256.0);

        let ch = |v: u32| -> u32 {
            let x = ((v as i32).wrapping_mul(i_dif) / 256).wrapping_add(i_spe) as u32;
            if x < 255 {
                x
            } else {
                255
            }
        };
        Color {
            g: ch(src.g),
            r: ch(src.r),
            b: ch(src.b),
        }
    }

    /* ---------------------------------------------------- ground & sky */

    /// `BiDrawGroundSky`
    pub fn draw_ground_sky(&mut self, grd: &Color, sky: &Color) {
        let p = self.eye_axs.a.p;
        if p > 14563.0 {
            self.gs_fill_screen(sky);
        } else if p < -14563.0 {
            self.gs_fill_screen(grd);
        } else {
            self.gs_part_screen(grd, sky);
        }
    }

    fn gs_fill_screen(&mut self, col: &Color) {
        let lup = PointS::new(0, 0);
        let rdw = PointS::new(self.prj.lx, self.prj.ly);
        self.r.draw_rect_2d(&lup, &rdw, col);
        if self.rend_link {
            // BiRenderLinkRect2
            let (t1, t2) = (self.render_scale(&lup), self.render_scale(&rdw));
            self.render.draw_rect2(&t1, &t2, col);
        }
    }

    /// `BiRenderLinkPolygon2`
    fn render_link_polygon2(&mut self, s: &[PointS], col: &Color) {
        let (stk, _) = self.r.tmp.push(self.r.tmp.lay.bipoints * s.len());
        let t: Vec<PointS> = s.iter().map(|p| self.render_scale(p)).collect();
        self.render.draw_polygon2(&t, col);
        self.r.tmp.pop(stk);
    }

    fn gs_part_screen(&mut self, grd: &Color, sky: &Color) {
        let lup = PointS::new(0, 0);
        let rdw = PointS::new(self.prj.lx, self.prj.ly);
        let (s_lup, s_rdw) = self.r.get_clip_screen_frame();
        self.r.set_clip_screen_frame(&lup, &rdw);

        let l = self.gs_get_two_point();
        match self.r.clip_line_scrn(&l[0], &l[1]) {
            None => {
                if self.eye_axs.a.p > 0.0 {
                    self.gs_fill_screen(sky);
                } else {
                    self.gs_fill_screen(grd);
                }
            }
            Some((l0, l1)) => {
                let p = self.gs_get_area(&l1, &l0);
                self.r.draw_polyg_2d(&p, grd);
                if self.rend_link {
                    self.render_link_polygon2(&p, grd);
                }
                let p = self.gs_get_area(&l0, &l1);
                self.r.draw_polyg_2d(&p, sky);
                if self.rend_link {
                    self.render_link_polygon2(&p, sky);
                }
            }
        }
        self.r.set_clip_screen_frame(&s_lup, &s_rdw);
    }

    fn gs_get_two_point(&self) -> [PointS; 2] {
        let a = &self.eye_axs.a;
        let cen_vec = Point2::new(0.0, -self.prj.magy * bi_tan(a.p as f64));
        let cen_vec = rot2f(&cen_vec, -(a.b as f64));
        let cen_vec = Point2::new(self.prj.cx as f64 + cen_vec.x, self.prj.cy as f64 - cen_vec.y);
        let left_vec = rot2f(&Point2::new(16384.0, 0.0), -(a.b as f64));
        let left_vec = Point2::new(left_vec.x, -left_vec.y);
        let left = Point2::new(cen_vec.x - left_vec.x, cen_vec.y - left_vec.y);
        let right = Point2::new(cen_vec.x + left_vec.x, cen_vec.y + left_vec.y);
        [
            PointS::new(c_long(left.x), c_long(left.y)),
            PointS::new(c_long(right.x), c_long(right.y)),
        ]
    }

    fn gs_get_area(&self, right: &PointS, left: &PointS) -> Vec<PointS> {
        let (rc0, rc1) = self.r.get_clip_screen_frame();
        let mut pnt = [PointS::default(); 8];
        let mut tmp = *right;
        let mut i = 0usize;
        while i < 7 {
            pnt[i] = tmp;
            if tmp.y == rc0.y && tmp.x < rc1.x {
                if left.y == tmp.y && tmp.x < left.x {
                    break;
                }
                tmp = PointS::new(rc1.x, rc0.y);
            } else if tmp.x == rc1.x && tmp.y < rc1.y {
                if left.x == tmp.x && tmp.y < left.y {
                    break;
                }
                tmp = rc1;
            } else if tmp.y == rc1.y && rc0.x < tmp.x {
                if left.y == tmp.y && left.x < tmp.x {
                    break;
                }
                tmp = PointS::new(rc0.x, rc1.y);
            } else if tmp.x == rc0.x && rc0.y < tmp.y {
                if left.x == tmp.x && left.y < tmp.y {
                    break;
                }
                tmp = rc0;
            }
            i += 1;
        }
        i += 1;
        pnt[i] = *left;
        pnt[..=i].to_vec()
    }
}
