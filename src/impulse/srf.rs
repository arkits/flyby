//! `.SRF` polygon models: loader and software renderer from
//! `impulse/src/imodel.c`.

use std::rc::Rc;

use super::calc::*;
use super::gfx::{Gfx, ObjKind};
use super::text::*;
use super::types::*;

#[derive(Clone, Debug, Default)]
pub struct SrfVertex {
    pub p: Point,
    /// Vertex normal (used only by the TIFF renderer, `BiRenderSrf`).
    pub n: Point,
    pub r: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SrfPolygon {
    pub back_face_remove: bool,
    pub col: Color,
    pub normal: Point,
    pub center: Point,
    pub vt: Vec<usize>,
    pub bright: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Srf {
    pub bbox: [Point; 8],
    pub v: Vec<SrfVertex>,
    pub p: Vec<SrfPolygon>,
}

const SRF_CMD: &[&str] = &["BLK", "EBK", "R", "V", "F", "B", "E"];
const PLG_CMD: &[&str] = &["BLK", "EBK", "C", "N", "V", "B", "E"];

impl Srf {
    /// `BiLoadSrf`: the same parser fed from a file.
    pub fn load_file(vfs: &crate::vfs::Vfs, fn_org: &str) -> Option<Srf> {
        Self::load_from_lines(&vfs.lines(&crate::vfs::constrain_file_name(fn_org))?)
    }

    /// `BiLoadSrfFromString`
    pub fn load_from_lines(lines: &[String]) -> Option<Srf> {
        let mut src = LineSourceEx::new(lines);
        let mut mdl = load_main_loop(&mut src)?;
        mdl.set_normal();
        mdl.constrain_twist();
        mdl.sort_by_color();
        Some(mdl)
    }

    /// `BiLoadSrfSetNormal`: face normals of two-sided faces, then vertex
    /// normals (`BiLoadSrfSetVertexNorm`).
    fn set_normal(&mut self) {
        for i in 0..self.p.len() {
            if !self.p[i].back_face_remove {
                let tmp: Vec<Point> = self.p[i].vt.iter().map(|&k| self.v[k].p).collect();
                if let Some(n) = average_normal_vector(&tmp) {
                    self.p[i].normal = n;
                }
                self.p[i].normal = normalize(&self.p[i].normal);
            }
        }
        for vt_id in 0..self.v.len() {
            let mut lst: Vec<Point> = Vec::new();
            for plg in &self.p {
                // 2002/10/26 Anti-shadow: bright faces are ignored.
                if !plg.bright && plg.back_face_remove && plg.vt.contains(&vt_id) {
                    let p_nom = plg.normal;
                    let dup = lst.iter().any(|l| {
                        (same(l.x, p_nom.x) && same(l.y, p_nom.y) && same(l.z, p_nom.z)) || inner(l, &p_nom) < 0.0
                    });
                    if !dup {
                        lst.push(p_nom);
                    }
                }
            }
            let mut nom = BI_ORG_P;
            if !lst.is_empty() {
                for l in &lst {
                    nom = add(&nom, l);
                }
                nom = normalize(&nom);
            }
            self.v[vt_id].n = nom;
        }
    }

    /// `BiLoadSrfConstrainTwist`
    fn constrain_twist(&mut self) {
        for plg in self.p.iter_mut() {
            if !plg.back_face_remove {
                continue;
            }
            let tmp: Vec<Point> = plg.vt.iter().map(|&k| self.v[k].p).collect();
            if twist3(&tmp, &plg.normal) == BITWIST_RIGHT {
                plg.vt.reverse();
            }
        }
    }

    /// `BiLoadSrfSortByColor` (compares the low 8 bits, as the original
    /// copies the components into `unsigned char`).
    fn sort_by_color(&mut self) {
        let np = self.p.len();
        if np < 2 {
            return;
        }
        let key = |c: &Color| (c.r as u8, c.g as u8, c.b as u8);
        for i in 0..np - 1 {
            let k = key(&self.p[i].col);
            if k != key(&self.p[i + 1].col) {
                let mut j = np - 1;
                while j > i + 1 {
                    if k == key(&self.p[j].col) {
                        self.p.swap(i + 1, j);
                        break;
                    }
                    j -= 1;
                }
            }
        }
    }
}

fn load_main_loop(src: &mut LineSourceEx) -> Option<Srf> {
    let first = src.get().unwrap_or_default();
    if !capitalize(&first).starts_with("SURF") {
        return None;
    }
    let mut verts: Vec<SrfVertex> = Vec::new();
    let mut faces: Vec<SrfPolygon> = Vec::new();
    while let Some(line) = src.get() {
        let av = arguments(&line);
        if av.is_empty() || line.starts_with('#') {
            continue;
        }
        let cmd = command_number(&av[0], SRF_CMD)?;
        match cmd {
            0..=2 => {}
            3 => {
                let p = Point::new(atof(arg(&av, 1)), atof(arg(&av, 2)), atof(arg(&av, 3)));
                let r = av.len() >= 5 && av[4].starts_with('R');
                verts.push(SrfVertex { p, n: BI_ORG_P, r });
            }
            4 => faces.push(read_face(src)?),
            5 => {}
            6 => {
                let mut mdl = Srf {
                    bbox: [Point::default(); 8],
                    v: verts,
                    p: faces,
                };
                for f in &mdl.p {
                    if f.vt.iter().any(|&k| k >= mdl.v.len()) {
                        return None;
                    }
                }
                if mdl.v.is_empty() {
                    return None;
                }
                mdl.bbox = make_bounding_box(&mdl.v);
                return Some(mdl);
            }
            _ => unreachable!(),
        }
    }
    // "Missing END": the original returns BI_OK with an unset model.
    None
}

/// `BiSrfInsPlg`
fn read_face(src: &mut LineSourceEx) -> Option<SrfPolygon> {
    let mut bri = false;
    let mut bfr = false;
    let mut col = Color::default();
    let mut nom = Point::default();
    let mut cen = Point::default();
    let mut vt: Vec<usize> = Vec::new();
    while let Some(line) = src.get() {
        let av = arguments(&line);
        if av.is_empty() || line.starts_with('#') {
            continue;
        }
        let cmd = command_number(&av[0], PLG_CMD)?;
        match cmd {
            0 | 1 => {}
            2 => {
                let col15 = atoi(arg(&av, 1));
                col.g = ((((col15 >> 10) & 31) * 255) / 31) as u32;
                col.r = ((((col15 >> 5) & 31) * 255) / 31) as u32;
                col.b = (((col15 & 31) * 255) / 31) as u32;
            }
            3 => {
                cen = Point::new(atof(arg(&av, 1)), atof(arg(&av, 2)), atof(arg(&av, 3)));
                nom = Point::new(atof(arg(&av, 4)), atof(arg(&av, 5)), atof(arg(&av, 6)));
                if bi_abs(nom.x) > YSEPS || bi_abs(nom.y) > YSEPS || bi_abs(nom.z) > YSEPS {
                    nom = normalize(&nom);
                    bfr = true;
                }
            }
            4 => {
                for a in &av[1..] {
                    let id = atoi(a);
                    if id < 0 {
                        return None;
                    }
                    vt.push(id as usize);
                }
            }
            5 => bri = true,
            6 => {
                // BiSrfSetVtxId
                if vt.is_empty() {
                    return None;
                }
                if vt[0] == vt[vt.len() - 1] {
                    vt.pop();
                }
                return Some(SrfPolygon {
                    back_face_remove: bfr,
                    col,
                    normal: nom,
                    center: cen,
                    vt,
                    bright: bri,
                });
            }
            _ => unreachable!(),
        }
    }
    None
}

/// `BiMakeBoundingBox`
fn make_bounding_box(vt: &[SrfVertex]) -> [Point; 8] {
    let mut min = vt[0].p;
    let mut max = vt[0].p;
    for v in &vt[1..] {
        min.x = if min.x < v.p.x { min.x } else { v.p.x };
        min.y = if min.y < v.p.y { min.y } else { v.p.y };
        min.z = if min.z < v.p.z { min.z } else { v.p.z };
        max.x = if max.x > v.p.x { max.x } else { v.p.x };
        max.y = if max.y > v.p.y { max.y } else { v.p.y };
        max.z = if max.z > v.p.z { max.z } else { v.p.z };
    }
    [
        Point::new(min.x, min.y, min.z),
        Point::new(max.x, min.y, min.z),
        Point::new(min.x, max.y, min.z),
        Point::new(max.x, max.y, min.z),
        Point::new(min.x, min.y, max.z),
        Point::new(max.x, min.y, max.z),
        Point::new(min.x, max.y, max.z),
        Point::new(max.x, max.y, max.z),
    ]
}

/// `BISRFPOLYGLIST`
struct PolygList {
    next: Option<usize>,
    prev: Option<usize>,
    drw_next: Option<usize>,
    drw_prev: Option<usize>,
    ptr: usize,
    cen: Point,
    nom: Point,
    z: f64,
}

impl Gfx {
    /// `BiInsSrf`
    pub fn ins_srf(&mut self, mdl: &Rc<Srf>, pos: &PosAtt) {
        if self.rend_link {
            self.render_srf(mdl, pos);
        }
        let axs = make_axisf(pos);
        let byp = conv_axis_l2g_f(&axs, &self.cnv_axs);
        let bbox: Vec<Point> = mdl.bbox.iter().map(|b| conv_l2g(b, &byp)).collect();
        let (inside, clip) = self.check_inside_viewport(&bbox);
        if !inside {
            return;
        }
        self.new_3d_object(
            self.r.tmp.lay.obj_srfmodel,
            byp.p.z,
            Color::default(),
            ObjKind::SrfModel {
                clip,
                axs: byp,
                mdl: mdl.clone(),
            },
        );
    }

    /// `BiRenderSrf`: forwards a model to the TIFF renderer with vertex
    /// normals ("round" polygons when any vertex is flagged `R` and no two
    /// vertex normals oppose).
    fn render_srf(&mut self, mdl: &Srf, pos: &PosAtt) {
        let axs = make_axisf(pos);
        let byp = conv_axis_l2g_f(&axs, &self.cnv_axs);
        let bbox: Vec<Point> = mdl.bbox.iter().map(|b| conv_l2g(b, &byp)).collect();
        if !self.check_inside_viewport(&bbox).0 {
            return;
        }
        let tp: Vec<Point> = mdl.v.iter().map(|v| conv_l2g(&v.p, &byp)).collect();
        let tn: Vec<Point> = mdl.v.iter().map(|v| rot_fast_l2g(&v.n, &byp.t)).collect();
        for plg in &mdl.p {
            let nvt = plg.vt.len();
            let (stk, vok) = self.r.tmp.push(self.r.tmp.lay.bipoint * nvt);
            let nok = self.r.tmp.get(self.r.tmp.lay.bipoint * nvt);
            if !vok || !nok {
                return;
            }
            let n = rot_fast_l2g(&plg.normal, &byp.t);
            let c = conv_l2g(&plg.center, &byp);
            if !plg.back_face_remove || inner(&c, &n) <= 0.0 {
                self.render.set_shad_mode(!plg.bright);
                let vtx: Vec<Point> = plg.vt.iter().map(|&k| tp[k]).collect();
                let nom: Vec<Point> = plg.vt.iter().map(|&k| tn[k]).collect();
                let mut round = plg.vt.iter().any(|&k| mdl.v[k].r);
                // Not treated as smooth shaded if the polygon has opposing
                // normals.
                for j in 0..nvt {
                    for k in j..nvt {
                        if inner(&nom[j], &nom[k]) < 0.0 {
                            round = false;
                            break;
                        }
                    }
                }
                self.render.set_z_buffer(true);
                if plg.back_face_remove {
                    if round {
                        self.render.draw_round_polygon_one_side(&vtx, &nom, &n, &plg.col);
                    } else {
                        self.render.draw_polygon_one_side(&vtx, &n, &plg.col);
                    }
                } else {
                    self.render.draw_polygon_two_side(&vtx, &plg.col);
                }
            }
            self.r.tmp.pop(stk);
        }
    }

    /// `BiFlushDrawSrf` (software version)
    pub fn flush_draw_srf(&mut self, mdl: &Srf, mdl_ax: &AxisF, clip: bool) {
        let nv = mdl.v.len();
        let np = mdl.p.len();
        let (stk, vok) = self.r.tmp.push(self.r.tmp.lay.bipoint * nv);
        let bok = self.r.tmp.get(self.r.tmp.lay.bisrfpolyglist * np);
        if !vok || !bok {
            self.r.tmp.pop(stk);
            return;
        }

        let mut vtx: Vec<Point> = mdl.v.iter().map(|v| conv_l2g(&v.p, mdl_ax)).collect();

        // Make Z-Sort Table (binary tree + linear chain, `BiDrwSrfAttach`).
        let mut lst: Vec<PolygList> = Vec::with_capacity(np);
        let mut top: Option<usize> = None;
        let mut max_ed = 0usize;
        for (i, ptr) in mdl.p.iter().enumerate() {
            max_ed = max_ed.max(ptr.vt.len());
            let cen = conv_l2g(&ptr.center, mdl_ax);
            let mut nom = rot_fast_l2g(&ptr.normal, &mdl_ax.t);
            let inp = inner(&cen, &nom);
            if ptr.back_face_remove && inp > 0.0 {
                continue;
            }
            if inp > 0.0 {
                nom = sub(&BI_ORG_P, &nom);
            }
            let buf = lst.len();
            lst.push(PolygList {
                next: None,
                prev: None,
                drw_next: None,
                drw_prev: None,
                ptr: i,
                cen,
                nom,
                z: cen.z,
            });
            if buf == 0 {
                top = Some(0);
            } else {
                drw_srf_attach(&mut lst, 0, buf, &mut top);
            }
        }

        let sa = self.r.tmp.get(self.r.tmp.lay.bipoints * nv);
        let sb = self.r.tmp.get(self.r.tmp.lay.bipoints * max_ed);
        if !sa || !sb {
            self.r.tmp.pop(stk);
            return;
        }

        let nearz = self.prj.nearz;
        if !clip {
            let scr_all: Vec<PointS> = vtx.iter().map(|v| project(v, &self.prj)).collect();
            let mut seek = top;
            while let Some(li) = seek {
                let e = &lst[li];
                let ptr = &mdl.p[e.ptr];
                let col = if !ptr.bright && self.shad_mode {
                    self.shad_color(&ptr.col, &e.cen, &e.nom)
                } else {
                    ptr.col
                };
                let scr: Vec<PointS> = ptr.vt.iter().map(|&k| scr_all[k]).collect();
                self.r.draw_polyg_2d(&scr, &col);
                seek = e.drw_next;
            }
        } else {
            let ta = self.r.tmp.get(self.r.tmp.lay.bipoint * max_ed);
            let tb = self.r.tmp.get(self.r.tmp.lay.bipoint * max_ed * 2);
            if !ta || !tb {
                self.r.tmp.pop(stk);
                return;
            }
            let mut scr_all = vec![PointS::default(); nv];
            for i in 0..nv {
                if vtx[i].z > nearz {
                    scr_all[i] = project(&vtx[i], &self.prj);
                }
            }
            let mut seek = top;
            while let Some(li) = seek {
                let e = &lst[li];
                let ptr = &mdl.p[e.ptr];
                let col = if !ptr.bright && self.shad_mode && ptr.back_face_remove {
                    self.shad_color(&ptr.col, &e.cen, &e.nom)
                } else {
                    ptr.col
                };
                if ptr.vt.iter().all(|&k| vtx[k].z > nearz) {
                    let scr: Vec<PointS> = ptr.vt.iter().map(|&k| scr_all[k]).collect();
                    self.r.draw_polyg_2d(&scr, &col);
                } else {
                    let tab: Vec<Point> = ptr.vt.iter().map(|&k| vtx[k]).collect();
                    let clp = near_clip_polyg(&tab, nearz);
                    let scr: Vec<PointS> = clp.iter().map(|v| project(v, &self.prj)).collect();
                    self.r.draw_polyg_2d(&scr, &col);
                }
                seek = e.drw_next;
            }
        }
        vtx.clear();
        self.r.tmp.pop(stk);
    }
}

/// `BiDrwSrfAttach`: strictly-greater z goes after, otherwise before.
fn drw_srf_attach(lst: &mut [PolygList], root: usize, buf: usize, top: &mut Option<usize>) {
    let bz = lst[buf].z;
    let mut t = root;
    loop {
        if lst[t].z > bz {
            if let Some(n) = lst[t].next {
                t = n;
                continue;
            }
            lst[t].next = Some(buf);
            let dn = lst[t].drw_next;
            lst[buf].drw_prev = Some(t);
            lst[buf].drw_next = dn;
            lst[t].drw_next = Some(buf);
            if let Some(n) = dn {
                lst[n].drw_prev = Some(buf);
            }
            break;
        } else {
            if let Some(p) = lst[t].prev {
                t = p;
                continue;
            }
            lst[t].prev = Some(buf);
            let dp = lst[t].drw_prev;
            lst[buf].drw_prev = dp;
            lst[buf].drw_next = Some(t);
            lst[t].drw_prev = Some(buf);
            match dp {
                Some(p) => lst[p].drw_next = Some(buf),
                None => *top = Some(buf),
            }
            break;
        }
    }
}
