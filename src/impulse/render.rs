//! The "rendering module": a z-buffered, per-pixel-lit software renderer the
//! standalone app uses for its T key (`BiRenderOpen(fn,BIRENDER_TIFF,640,480)`).
//! Ports `impulse/src/irender.c`, `irendlnk.c`, `irendplg.c`, `irendtri.c`
//! and `itiffile.c`.
//!
//! While a render is open (`BiRendLinkFlag`), every primitive the 3D library
//! receives is also forwarded here (see the `rend_link` hooks in `gfx.rs`),
//! and `BiRenderClose` writes the 24-bit TIFF.  The module keeps C's static
//! state between calls (shading mode, the last polygon normal, the scan
//! converter's polygon) because the original's results depend on it.

use super::calc::*;
use super::types::*;

/// `BI_RENDER_MAX_VTX`
const MAX_VTX: usize = 64;

#[derive(Clone, Copy, Debug)]
struct Light {
    pnt: Point,
    amb: f64,
    dif: f64,
    spe: f64,
    spe_pow: f64,
}

#[derive(Clone, Copy, Debug)]
struct Screen {
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    cx: i32,
    cy: i32,
}

/// `irendplg.c` scan-conversion state.  `crs` is a static array in C: with
/// an odd number of crossings the inside test reads a stale `crs[i+1]`.
#[derive(Clone, Debug)]
struct PolyScan {
    np: usize,
    pnt: Vec<i32>,
    ncrs: usize,
    crs_y: i32,
    crs: [i32; MAX_VTX + 2],
    lupx: i32,
    lupy: i32,
    rdwx: i32,
    rdwy: i32,
    last_dy: i32,
}

impl Default for PolyScan {
    fn default() -> Self {
        PolyScan {
            np: 0,
            pnt: Vec::new(),
            ncrs: 0,
            crs_y: 0,
            crs: [0; MAX_VTX + 2],
            lupx: 0,
            lupy: 0,
            rdwx: 0,
            rdwy: 0,
            last_dy: 0,
        }
    }
}

impl PolyScan {
    /// `BiRenderStartPolygon`
    fn start(&mut self, p: &[i32]) -> bool {
        let n = p.len() / 2;
        self.np = 0;
        self.crs_y = 0;
        self.ncrs = 0;
        if n < 3 {
            return false;
        }
        self.np = n;
        self.pnt = p.to_vec();
        self.lupx = p[0];
        self.lupy = p[1];
        self.rdwx = p[0];
        self.rdwy = p[1];
        for i in 0..n {
            self.lupx = self.lupx.min(p[i * 2]);
            self.lupy = self.lupy.min(p[i * 2 + 1]);
            self.rdwx = self.rdwx.max(p[i * 2]);
            self.rdwy = self.rdwy.max(p[i * 2 + 1]);
        }
        self.last_dy = 0;
        for i in 0..n {
            let (_, y1) = self.point(i);
            let (_, y2) = self.point(i + 1);
            if y1 != y2 {
                self.last_dy = y2.wrapping_sub(y1);
            }
        }
        true
    }

    /// `BiRenderEndPolygon`
    fn end(&mut self) {
        self.np = 0;
        self.ncrs = 0;
    }

    fn point(&self, n: usize) -> (i32, i32) {
        let n = n % self.np;
        (self.pnt[n * 2], self.pnt[n * 2 + 1])
    }

    /// `BiRenderCheckInside`
    fn check_inside(&mut self, x: i32, y: i32) -> bool {
        if x < self.lupx || y < self.lupy || x > self.rdwx || y > self.rdwy {
            return false;
        }
        if self.last_dy == 0 && y == self.lupy && self.lupx <= x && x <= self.rdwx {
            return true;
        }
        if self.ncrs == 0 || self.crs_y != y {
            self.make_cross_points(y);
        }
        let mut i = 0;
        while i < self.ncrs && i + 1 < self.crs.len() {
            let a = self.crs[i];
            let b = self.crs[i + 1];
            if (a < x && x < b) || a == x {
                return true;
            }
            i += 2;
        }
        false
    }

    /// `MakeCrossPoints`
    fn make_cross_points(&mut self, y: i32) {
        self.crs_y = y;
        self.ncrs = 0;
        let mut l_dy = self.last_dy;
        for i in 0..self.np {
            let (mut x1, mut y1) = self.point(i);
            let (mut x2, mut y2) = self.point(i + 1);
            let dy = y2.wrapping_sub(y1);
            if dy == 0 {
                continue;
            }
            if (y < y1 && y < y2) || (y > y1 && y > y2) || ((l_dy as i64 * dy as i64) >= 0 && y1 == y) {
                continue;
            }
            if y1 > y2 {
                std::mem::swap(&mut x1, &mut x2);
                std::mem::swap(&mut y1, &mut y2);
            }
            let x = c_long((x2 - x1) as f64 * (y - y1) as f64 / (y2 - y1) as f64 + x1 as f64);
            // InsertCrossPoint
            if self.ncrs + 1 >= self.crs.len() {
                continue; // beyond the C array: undefined behaviour there
            }
            let mut i = 0;
            while i < self.ncrs && x >= self.crs[i] {
                i += 1;
            }
            let mut j = self.ncrs;
            while j > i {
                self.crs[j] = self.crs[j - 1];
                j -= 1;
            }
            self.crs[i] = x;
            self.ncrs += 1;
            l_dy = dy;
        }
    }
}

/// The renderer's state (`info`, `shadMode`, the static work variables of
/// `irender.c`, `BiZBuffer`) and its output buffer (`irendlnk.c`).
pub struct Render {
    lit: Light,
    scr: Screen,
    eye_pos: PosAtt,
    eye_trg: Trigon,
    mag: f64,
    cpz: f64,
    shad_mode: bool,
    z_buffer: bool,
    // static work variables
    loc_pnt: Vec<Point>,
    loc_nom: Vec<Point>,
    loc_light: Point,
    nom_vec: Point,
    loc_pln_o: Point,
    loc_pln_n: Point,
    loc_cen: Point,
    dif: [f64; 3],
    spe: [f64; 3],
    scan: PolyScan,
    // irendlnk.c
    pub open: bool,
    pub file_name: String,
    r_wid: i32,
    r_hei: i32,
    z: Vec<f64>,
    buf: Vec<[u8; 3]>,
}

impl Render {
    /// `BiRenderInitialize`
    pub fn new() -> Self {
        let eye_pos = PosAtt::default();
        Render {
            lit: Light {
                pnt: Point::new(0.0, 10000.0, 0.0),
                amb: 0.3,
                dif: 0.8,
                spe: 0.8,
                spe_pow: flt(60.0),
            },
            scr: Screen {
                x1: 0,
                y1: 0,
                x2: 639,
                y2: 479,
                cx: 320,
                cy: 240,
            },
            eye_trg: Trigon::from_angle(&eye_pos.a),
            eye_pos,
            mag: flt(64.0),
            cpz: flt(5.0),
            shad_mode: true,
            z_buffer: false,
            loc_pnt: vec![Point::default(); 3],
            loc_nom: vec![Point::default(); 3],
            loc_light: Point::default(),
            nom_vec: Point::default(),
            loc_pln_o: Point::default(),
            loc_pln_n: Point::default(),
            loc_cen: Point::default(),
            dif: [0.0; 3],
            spe: [0.0; 3],
            scan: PolyScan::default(),
            open: false,
            file_name: String::new(),
            r_wid: 0,
            r_hei: 0,
            z: Vec::new(),
            buf: Vec::new(),
        }
    }

    /// `BiRenderOpen`: allocates the colour and z buffers (with the
    /// "defensive" extra row/column).
    pub fn open(&mut self, file_name: &str, wid: i32, hei: i32, farz: f64) {
        let n = ((wid + 1) * (hei + 1)) as usize;
        self.z = vec![farz; n];
        self.buf = vec![[0, 0, 0]; n];
        self.r_wid = wid;
        self.r_hei = hei;
        self.file_name = file_name.to_string();
        self.open = true;
    }

    #[inline]
    fn idx(&self, x: i32, y: i32) -> Option<usize> {
        if x >= 0 && y >= 0 && x <= self.r_wid && y <= self.r_hei {
            Some((y * (self.r_wid + 1) + x) as usize)
        } else {
            None
        }
    }

    /// `BiRenderDrawFunc`
    fn draw(&mut self, x: i32, y: i32, r: i32, g: i32, b: i32, z: f64) {
        let Some(i) = self.idx(x, y) else { return };
        if !self.z_buffer || z < self.z[i] {
            if self.z_buffer {
                self.z[i] = z;
            }
            self.buf[i] = [r as u8, g as u8, b as u8];
        }
    }

    /// `BiRender2DDrawFunc`
    fn draw_2d(&mut self, x: i32, y: i32, r: i32, g: i32, b: i32) {
        if let Some(i) = self.idx(x, y) {
            self.buf[i] = [r as u8, g as u8, b as u8];
        }
    }

    /// `BiRenderClearZBuffer`
    pub fn clear_z_buffer(&mut self, farz: f64) {
        for y in 0..self.r_hei {
            for x in 0..self.r_wid {
                let i = (y * (self.r_wid + 1) + x) as usize;
                self.z[i] = farz;
            }
        }
    }

    /// `BiRenderResetProjection` (`wid`,`hei` from `BiGetWindowSize`)
    pub fn reset_projection(&mut self, prj: &Proj, wid: i32, hei: i32) {
        let mag = if wid > hei {
            c_long(prj.magx * self.r_wid as f64 / wid as f64)
        } else {
            c_long(prj.magy * self.r_hei as f64 / hei as f64)
        };
        let cx = prj.cx.wrapping_mul(self.r_wid) / wid;
        let cy = prj.cy.wrapping_mul(self.r_hei) / hei;
        self.scr = Screen {
            x1: 0,
            y1: 0,
            x2: self.r_wid - 1,
            y2: self.r_hei - 1,
            cx,
            cy,
        };
        self.mag = mag as f64;
        self.cpz = prj.nearz;
    }

    /// `BiRenderSetLightPosition` (via `BiRenderResetLightPosition`)
    pub fn set_light_position(&mut self, p: &Point) {
        self.lit.pnt = *p;
    }

    /// `BiRenderSetShadMode`
    pub fn set_shad_mode(&mut self, on: bool) {
        self.shad_mode = on;
    }

    pub fn set_z_buffer(&mut self, on: bool) {
        self.z_buffer = on;
    }

    /// The rendered image as a 24-bit big-endian TIFF (`BiRendSaveTiff`).
    pub fn tiff(&self) -> Vec<u8> {
        write_tiff24(self.r_wid, self.r_hei, |x, y| {
            self.buf[(y * (self.r_wid + 1) + x) as usize]
        })
    }

    /// `BiRenderClose`
    pub fn close(&mut self) -> Option<(String, Vec<u8>)> {
        if !self.open {
            return None;
        }
        let out = (self.file_name.clone(), self.tiff());
        self.open = false;
        self.z = Vec::new();
        self.buf = Vec::new();
        Some(out)
    }

    /* ------------------------------------------------------- irender.c */

    /// `RnTransformPoints`
    fn transform(&self, src: &[Point]) -> Vec<Point> {
        src.iter()
            .map(|p| rot_fast_g2l(&sub(p, &self.eye_pos.p), &self.eye_trg))
            .collect()
    }

    /// `BiRenderDrawPolygonOneSide`
    pub fn draw_polygon_one_side(&mut self, p: &[Point], nom: &Point, c: &Color) {
        let np = p.len();
        let ev1 = sub(&p[0], &self.eye_pos.p);
        let ev2 = sub(&p[np / 2], &self.eye_pos.p);
        if inner(nom, &ev1) > 0.0 || inner(nom, &ev2) > 0.0 {
            return;
        }
        self.draw_polygon_two_side(p, c);
    }

    /// `BiRenderDrawPolygonTwoSide`
    pub fn draw_polygon_two_side(&mut self, p: &[Point], c: &Color) {
        let np = p.len();
        if np > MAX_VTX {
            return;
        }
        self.loc_pnt = self.transform(p);
        let cut = near_clip_polyg(&self.loc_pnt, self.cpz);
        if cut.is_empty() {
            return;
        }
        self.loc_light = rot_fast_g2l(&sub(&self.lit.pnt, &self.eye_pos.p), &self.eye_trg);
        if let Some(n) = average_normal_vector(&self.loc_pnt) {
            self.nom_vec = n;
        }
        self.loc_pln_o = self.loc_pnt[0];
        self.loc_pln_n = self.nom_vec;
        self.loc_cen = centroid(&cut);
        let scr = self.project_to_screen(&cut);
        self.polygon_paint(&scr, c.r as i32, c.g as i32, c.b as i32, false);
    }

    /// `BiRenderDrawRoundPolygonOneSide`
    pub fn draw_round_polygon_one_side(&mut self, p: &[Point], n: &[Point], avg_nom: &Point, c: &Color) {
        let np = p.len();
        let ev1 = sub(&p[0], &self.eye_pos.p);
        let ev2 = sub(&p[np / 2], &self.eye_pos.p);
        if inner(avg_nom, &ev1) > 0.0 || inner(avg_nom, &ev2) > 0.0 {
            return;
        }
        self.draw_round_polygon_two_side(p, n, c);
    }

    /// `BiRenderDrawRoundPolygonTwoSide`
    pub fn draw_round_polygon_two_side(&mut self, p: &[Point], n: &[Point], c: &Color) {
        if p.len() == 3 {
            self.draw_round_polygon3(p, n, c);
        } else if let Some(tri) = self.trianglize(p) {
            for t in tri.chunks(3) {
                let pnt = [p[t[0]], p[t[1]], p[t[2]]];
                let nom = [n[t[0]], n[t[1]], n[t[2]]];
                self.draw_round_polygon3(&pnt, &nom, c);
            }
        }
    }

    /// `BiRenderDrawRoundPolygon3`
    fn draw_round_polygon3(&mut self, p: &[Point], n: &[Point], c: &Color) {
        self.loc_pnt = self.transform(&p[..3]);
        let cut = near_clip_polyg(&self.loc_pnt, self.cpz);
        if cut.is_empty() {
            return;
        }
        self.loc_light = rot_fast_g2l(&sub(&self.lit.pnt, &self.eye_pos.p), &self.eye_trg);
        if let Some(v) = average_normal_vector(&self.loc_pnt) {
            self.nom_vec = v;
        }
        self.loc_pln_o = self.loc_pnt[0];
        self.loc_pln_n = self.nom_vec;
        self.loc_cen = centroid(&cut);
        self.loc_nom = n[..3].iter().map(|v| rot_fast_g2l(v, &self.eye_trg)).collect();
        // RnMakeTable
        for i in 0..3 {
            let lv = normalize(&sub(&self.loc_light, &self.loc_pnt[i]));
            let ev = normalize(&self.loc_pnt[i]);
            let nv = self.loc_nom[i];
            if front_face(&nv, &ev, &lv) {
                self.dif[i] = diffuse(&nv, &lv);
                self.spe[i] = self.specular(&nv, &ev, &lv);
            } else {
                self.dif[i] = 0.0;
                self.spe[i] = 0.0;
            }
        }
        let scr = self.project_to_screen(&cut);
        self.polygon_paint(&scr, c.r as i32, c.g as i32, c.b as i32, true);
    }

    /// `RnSpecularReflectionLight`
    fn specular(&self, nv: &Point, ev: &Point, lv: &Point) -> f64 {
        let unv = normalize(nv);
        let uev = normalize(ev);
        let ulv = normalize(lv);
        let uhv = normalize(&sub(&ulv, &uev));
        let co = bi_abs(inner(&unv, &uhv));
        libm::pow(co, self.lit.spe_pow)
    }

    /// `RnProjectToScreen`
    fn project_to_screen(&self, p: &[Point]) -> Vec<Point2> {
        p.iter()
            .map(|q| {
                Point2::new(
                    self.scr.cx as f64 + q.x * self.mag / q.z,
                    self.scr.cy as f64 - q.y * self.mag / q.z,
                )
            })
            .collect()
    }

    /// `RnPolygonPaint` / `RnRoundPolygon3Paint`
    fn polygon_paint(&mut self, p: &[Point2], r: i32, g: i32, b: i32, round: bool) {
        let ip: Vec<i32> = p.iter().flat_map(|q| [c_long(q.x), c_long(q.y)]).collect();
        let (mut xmin, mut xmax, mut ymin, mut ymax) = min_max(&ip);
        if xmax < self.scr.x1 || self.scr.x2 < xmin || ymax < self.scr.y1 || self.scr.y2 < ymin {
            return;
        }
        xmin = xmin.max(self.scr.x1);
        ymin = ymin.max(self.scr.y1);
        xmax = xmax.min(self.scr.x2);
        ymax = ymax.min(self.scr.y2);
        self.scan.start(&ip);
        for y in ymin..=ymax {
            for x in xmin..=xmax {
                if self.scan.check_inside(x, y) {
                    if round {
                        self.round_pset(x, y, r, g, b);
                    } else {
                        self.polyg_pset(x, y, r, g, b);
                    }
                }
            }
        }
        self.scan.end();
    }

    /// `BiCrossPoint` of the eye ray through pixel (x,y) with the polygon's
    /// plane, falling back to the cut polygon's centre.
    fn eye_cross(&self, x: i32, y: i32) -> (Point, Point) {
        let eye_vec = Point::new((x - self.scr.cx) as f64, (self.scr.cy - y) as f64, self.mag);
        let crs = cross_point(&Point::default(), &eye_vec, &self.loc_pln_o, &self.loc_pln_n).unwrap_or(self.loc_cen);
        (eye_vec, crs)
    }

    fn shade(&self, r: i32, g: i32, b: i32, pnt_dif: f64, pnt_spe: f64) -> (i32, i32, i32) {
        let dr = r as f64 / 255.0;
        let dg = g as f64 / 255.0;
        let db = b as f64 / 255.0;
        let pg = c_long((dg * (self.lit.amb + pnt_dif) + pnt_spe) * 255.0);
        let pr = c_long((dr * (self.lit.amb + pnt_dif) + pnt_spe) * 255.0);
        let pb = c_long((db * (self.lit.amb + pnt_dif) + pnt_spe) * 255.0);
        (cutoff(pr), cutoff(pg), cutoff(pb))
    }

    /// `RnPolygPaintPset`
    fn polyg_pset(&mut self, x: i32, y: i32, r: i32, g: i32, b: i32) {
        let (eye_vec, eye_crs) = self.eye_cross(x, y);
        let pnt_z = eye_crs.z;
        if self.shad_mode && self.z_buffer {
            let lit = rot_fast_g2l(&sub(&self.lit.pnt, &self.eye_pos.p), &self.eye_trg);
            let lit_vec = sub(&lit, &eye_crs);
            let (mut pnt_dif, mut pnt_spe) = if front_face(&self.nom_vec, &eye_vec, &lit_vec) {
                (
                    diffuse(&self.nom_vec, &lit_vec),
                    self.specular(&self.nom_vec, &eye_vec, &lit_vec),
                )
            } else {
                (0.0, 0.0)
            };
            pnt_dif *= self.lit.dif;
            pnt_spe *= self.lit.spe;
            let (pr, pg, pb) = self.shade(r, g, b, pnt_dif, pnt_spe);
            self.draw(x, y, pr, pg, pb, pnt_z);
        } else {
            self.draw(x, y, r, g, b, pnt_z);
        }
    }

    /// `RnRoundPolyg3PaintPset`: Gouraud-style interpolation of the
    /// per-vertex lighting by barycentric area weights.
    fn round_pset(&mut self, x: i32, y: i32, r: i32, g: i32, b: i32) {
        let (_, eye_crs) = self.eye_cross(x, y);
        let pnt_z = eye_crs.z;
        if self.shad_mode {
            let lp = &self.loc_pnt;
            let mut t = [
                outer_length(&eye_crs, &lp[1], &lp[2]),
                outer_length(&eye_crs, &lp[0], &lp[2]),
                outer_length(&eye_crs, &lp[0], &lp[1]),
            ];
            let t_sum = t[0] + t[1] + t[2];
            t[0] /= t_sum;
            t[1] /= t_sum;
            t[2] /= t_sum;
            let pnt_dif = self.lit.dif * (t[0] * self.dif[0] + t[1] * self.dif[1] + t[2] * self.dif[2]);
            let pnt_spe = self.lit.spe * (t[0] * self.spe[0] + t[1] * self.spe[1] + t[2] * self.spe[2]);
            let (pr, pg, pb) = self.shade(r, g, b, pnt_dif, pnt_spe);
            self.draw(x, y, pr, pg, pb, pnt_z);
        } else {
            self.draw(x, y, r, g, b, pnt_z);
        }
    }

    /* ------------------------------------------------------- lines etc. */

    /// `RnClipLineScreen`: clip against (x1,y1)-(x2-1,y2-1) with the shared
    /// `iscrn.c` frame.
    fn clip_line_screen(&self, raster: &mut super::raster::Raster, b: &[Point2; 2]) -> Option<(PointS, PointS)> {
        let c = PointS::new(c_long(b[0].x), c_long(b[0].y));
        let d = PointS::new(c_long(b[1].x), c_long(b[1].y));
        let org = raster.get_clip_screen_frame();
        raster.set_clip_screen_frame(
            &PointS::new(self.scr.x1, self.scr.y1),
            &PointS::new(self.scr.x2 - 1, self.scr.y2 - 1),
        );
        let r = raster.clip_line_scrn(&c, &d);
        raster.set_clip_screen_frame(&org.0, &org.1);
        r
    }

    /// `RnParametalizeLine`: depth along the line at pixel (x,y).
    fn parametalize_line(&self, a: &[Point; 2], x: i32, y: i32) -> f64 {
        let dx = a[1].x - a[0].x;
        let dy = a[1].y - a[0].y;
        if bi_abs(dx) < YSEPS && bi_abs(dy) < YSEPS {
            0.0
        } else if bi_abs(dx) > bi_abs(dy) {
            let l1o = Point2::new(0.0, 0.0);
            let l1v = Point2::new((x - self.scr.cx) as f64, self.mag);
            let l2o = Point2::new(a[0].x, a[0].z);
            let l2v = Point2::new(a[1].x - a[0].x, a[1].z - a[0].z);
            line2_cross_point(&l1o, &l1v, &l2o, &l2v).map(|p| p.y).unwrap_or(0.0)
        } else {
            let l1o = Point2::new(0.0, 0.0);
            let l1v = Point2::new((self.scr.cy - y) as f64, self.mag);
            let l2o = Point2::new(a[0].y, a[0].z);
            let l2v = Point2::new(a[1].y - a[0].y, a[1].z - a[0].z);
            line2_cross_point(&l1o, &l1v, &l2o, &l2v).map(|p| p.y).unwrap_or(0.0)
        }
    }

    /// `BiRenderDrawLine`
    pub fn draw_line(&mut self, raster: &mut super::raster::Raster, p1: &Point, p2: &Point, col: &Color) {
        let t = self.transform(&[*p1, *p2]);
        let a = near_clip_line(&[t[0], t[1]], self.cpz);
        let bv = self.project_to_screen(&a);
        let b = [bv[0], bv[1]];
        let Some((c0, c1)) = self.clip_line_screen(raster, &b) else {
            return;
        };
        let (r, g, bl) = (col.r as i32, col.g as i32, col.b as i32);
        let (x1, y1, x2, y2) = (c0.x, c0.y, c1.x, c1.y);
        let (mut x, mut y) = (x1, y1);
        let mut dx = (x2 - x1).abs();
        let mut dy = (y2 - y1).abs();
        let vx = if x2 - x1 >= 0 { 1 } else { -1 };
        let vy = if y2 - y1 >= 0 { 1 } else { -1 };
        let mut sum = 0i32;
        let mut guard = dx as i64 + dy as i64 + 4;
        if dx == 0 {
            while dy >= 0 {
                let z = self.parametalize_line(&a, x, y);
                self.draw(x, y, r, g, bl, z);
                y += vy;
                dy -= 1;
            }
        } else if dy == 0 {
            while dx >= 0 {
                let z = self.parametalize_line(&a, x, y);
                self.draw(x, y, r, g, bl, z);
                x += vx;
                dx -= 1;
            }
        } else if dx > dy {
            while (x != x2 || y != y2) && guard > 0 {
                guard -= 1;
                let z = self.parametalize_line(&a, x, y);
                self.draw(x, y, r, g, bl, z);
                if sum >= 0 {
                    x += vx;
                    sum -= dy;
                } else {
                    x += vx;
                    y += vy;
                    sum = sum - dy + dx;
                }
            }
        } else if dx < dy {
            while (x != x2 || y != y2) && guard > 0 {
                guard -= 1;
                let z = self.parametalize_line(&a, x, y);
                self.draw(x, y, r, g, bl, z);
                if sum <= 0 {
                    y += vy;
                    sum += dx;
                } else {
                    x += vx;
                    y += vy;
                    sum = sum + dx - dy;
                }
            }
        } else {
            while x != x2 && guard > 0 {
                guard -= 1;
                let z = self.parametalize_line(&a, x, y);
                self.draw(x, y, r, g, bl, z);
                x += vx;
                y += vy;
            }
        }
    }

    /// `BiRenderDrawPset`
    pub fn draw_pset(&mut self, p: &Point, col: &Color) {
        let a = self.transform(&[*p])[0];
        if a.z > self.cpz {
            let b = self.project_to_screen(&[a])[0];
            let (bx, by) = (c_long(b.x), c_long(b.y));
            if self.scr.x1 <= bx && bx < self.scr.x2 - 1 && self.scr.y1 <= by && by < self.scr.y2 - 1 {
                let (r, g, bl) = (col.r as i32, col.g as i32, col.b as i32);
                self.draw(bx, by, r, g, bl, a.z);
                self.draw(bx + 1, by, r, g, bl, a.z);
                self.draw(bx, by + 1, r, g, bl, a.z);
                self.draw(bx + 1, by + 1, r, g, bl, a.z);
            }
        }
    }

    /// `BiRenderDrawPolygon2` (unlit 2D polygon, e.g. ground and sky)
    pub fn draw_polygon2(&mut self, s: &[PointS], c: &Color) {
        let ip: Vec<i32> = s.iter().flat_map(|p| [p.x, p.y]).collect();
        if ip.is_empty() {
            return;
        }
        let (mut xmin, mut xmax, mut ymin, mut ymax) = min_max(&ip);
        if xmax < self.scr.x1 || self.scr.x2 < xmin || ymax < self.scr.y1 || self.scr.y2 < ymin {
            return;
        }
        xmin = xmin.max(self.scr.x1);
        ymin = ymin.max(self.scr.y1);
        xmax = xmax.min(self.scr.x2);
        ymax = ymax.min(self.scr.y2);
        self.scan.start(&ip);
        let (r, g, b) = (c.r as i32, c.g as i32, c.b as i32);
        for y in ymin..=ymax {
            for x in xmin..=xmax {
                if self.scan.check_inside(x, y) {
                    self.draw_2d(x, y, r, g, b);
                }
            }
        }
        self.scan.end();
    }

    /// `BiRenderDrawRect2`
    pub fn draw_rect2(&mut self, s1: &PointS, s2: &PointS, c: &Color) {
        let mut a = PointS::new(s1.x.min(s2.x), s1.y.min(s2.y));
        let mut b = PointS::new(s1.x.max(s2.x), s1.y.max(s2.y));
        a.x = a.x.max(self.scr.x1);
        a.y = a.y.max(self.scr.y1);
        b.x = b.x.min(self.scr.x2);
        b.y = b.y.min(self.scr.y2);
        if a.x <= b.x && a.y <= b.y {
            for y in a.y..=b.y {
                for x in a.x..=b.x {
                    self.draw_2d(x, y, c.r as i32, c.g as i32, c.b as i32);
                }
            }
        }
    }

    /// Window coordinates to render-buffer coordinates (`BiRenderLink*2`).
    pub fn scale_2d(&self, s: &PointS, wid: i32, hei: i32) -> PointS {
        PointS::new(s.x.wrapping_mul(self.r_wid) / wid, s.y.wrapping_mul(self.r_hei) / hei)
    }

    /* ------------------------------------------------------ irendtri.c */

    /// `BiRenderTrianglize`: split a convex-or-concave polygon into
    /// triangles (indices into `p`).
    fn trianglize(&mut self, p: &[Point]) -> Option<Vec<usize>> {
        let np = p.len();
        if np < 3 || MAX_VTX < np {
            return None;
        }
        // An unwritten (uninitialised) normal in C when degenerate.
        let nom = average_normal_vector(p).unwrap_or_default();
        let eye = sub(&p[1], &p[0]);
        let ang = vector_to_angle(&eye, &nom);
        let mut cen = Point::default();
        for q in p {
            cen = add(&cen, q);
        }
        let cen = div(&cen, np as f64);
        let axs = make_axis(&PosAtt { p: cen, a: ang });
        let tmp = conv_g2l(&p[0], &axs);
        let mut min = Point2::new(tmp.x, tmp.z);
        let mut max = Point2::new(tmp.x, tmp.z);
        let mut pnt2 = Vec::with_capacity(np);
        for q in p {
            let tmp = conv_g2l(q, &axs);
            pnt2.push(Point2::new(tmp.x, tmp.z));
            // Note: compares tmp.y, not tmp.z, exactly as the original.
            min = Point2::new(smaller(min.x, tmp.x), smaller(min.y, tmp.y));
            max = Point2::new(larger(max.x, tmp.x), larger(max.y, tmp.y));
        }
        if min.x == max.x || min.y == max.y {
            return None;
        }
        if max.x - min.x < 256.0 {
            let mulx = 256.0 / (max.x - min.x);
            for q in pnt2.iter_mut() {
                q.x *= mulx;
            }
        }
        if max.y - min.y < 256.0 {
            let muly = 256.0 / (max.y - min.y);
            for q in pnt2.iter_mut() {
                q.y *= muly;
            }
        }
        let mut tri = Vec::new();
        let idx: Vec<usize> = (0..np).collect();
        if self.ts_main_loop(&pnt2, &idx, &mut tri) {
            Some(tri)
        } else {
            // The triangles found before the failure are still returned
            // (nTri) but the caller treats failure as "Separation Error".
            None
        }
    }

    fn ts_main_loop(&mut self, pnt: &[Point2], idx: &[usize], tri: &mut Vec<usize>) -> bool {
        let np = idx.len();
        if np >= 1 && idx[0] == idx[np - 1] {
            return self.ts_main_loop(pnt, &idx[..np - 1], tri);
        }
        if np < 3 {
            return false;
        }
        if np == 3 {
            tri.extend_from_slice(&idx[..3]);
            return true;
        }
        let mut sp: Option<(usize, usize, f64)> = None;
        for i in 0..np {
            for j in i + 2..np {
                if self.check_separatability(pnt, idx, i, j) {
                    let v = Point2::new(pnt[idx[i]].x - pnt[idx[j]].x, pnt[idx[i]].y - pnt[idx[j]].y);
                    let l = length2(v.x, v.y);
                    if sp.is_none() || l < sp.unwrap().2 {
                        sp = Some((i, j, l));
                    }
                }
            }
        }
        let Some((a, b, _)) = sp else { return false };
        let (Some(idx1), Some(idx2)) = (make_separation(idx, a, b), make_separation(idx, b, a)) else {
            return false;
        };
        self.ts_main_loop(pnt, &idx1, tri) && self.ts_main_loop(pnt, &idx2, tri)
    }

    fn check_separatability(&mut self, pnt: &[Point2], idx: &[usize], a: usize, b: usize) -> bool {
        let np = idx.len();
        let p1 = pnt[idx[a]];
        let p2 = pnt[idx[b]];
        if (a as i64 - b as i64).abs() <= 1 || (a == 0 && b == np - 1) || (a == np - 1 && b == 0) {
            return false;
        }
        for i in 0..np {
            let i1 = i;
            let i2 = (i + 1) % np;
            if a == i1 || b == i1 || a == i2 || b == i2 {
                continue;
            }
            if two_line_cross(&p1, &p2, &pnt[idx[i1]], &pnt[idx[i2]]) {
                return false;
            }
        }
        let c = Point2::new((p1.x + p2.x) / 2.0, (p1.y + p2.y) / 2.0);
        // PolygonInside
        let ip: Vec<i32> = idx.iter().flat_map(|&k| [c_long(pnt[k].x), c_long(pnt[k].y)]).collect();
        self.scan.start(&ip);
        let sw = self.scan.check_inside(c_long(c.x), c_long(c.y));
        self.scan.end();
        sw
    }
}

impl Default for Render {
    fn default() -> Self {
        Self::new()
    }
}

fn make_separation(idx: &[usize], a: usize, b: usize) -> Option<Vec<usize>> {
    let np = idx.len();
    let sta = idx.iter().position(|&v| v == idx[a])?;
    let mut out = Vec::new();
    for i in sta..sta + np {
        let n = i % np;
        out.push(idx[n]);
        if idx[n] == idx[b] {
            return Some(out);
        }
    }
    None
}

fn two_line_cross(a1: &Point2, a2: &Point2, b1: &Point2, b2: &Point2) -> bool {
    let c = Point2::new(b1.x - a1.x, b1.y - a1.y);
    let p = Point2::new(a2.x - a1.x, a2.y - a1.y);
    let q = Point2::new(b2.x - b1.x, b2.y - b1.y);
    let fra = c.x * p.y - c.y * p.x;
    let frb = q.y * p.x - q.x * p.y;
    if frb == 0.0 {
        return false;
    }
    let r = Point2::new(b1.x + q.x * fra / frb, b1.y + q.y * fra / frb);
    !((r.x < a1.x && r.x < a2.x)
        || (r.x > a1.x && r.x > a2.x)
        || (r.y < a1.y && r.y < a2.y)
        || (r.y > a1.y && r.y > a2.y)
        || (r.x < b1.x && r.x < b2.x)
        || (r.x > b1.x && r.x > b2.x)
        || (r.y < b1.y && r.y < b2.y)
        || (r.y > b1.y && r.y > b2.y))
}

#[inline]
fn smaller(a: f64, b: f64) -> f64 {
    if a < b {
        a
    } else {
        b
    }
}

#[inline]
fn larger(a: f64, b: f64) -> f64 {
    if a > b {
        a
    } else {
        b
    }
}

/// `cutoff(a,0,255)`
#[inline]
fn cutoff(a: i32) -> i32 {
    if 0 <= a && a <= 255 {
        a
    } else if a < 0 {
        0
    } else {
        255
    }
}

fn centroid(p: &[Point]) -> Point {
    let mut c = Point::new(0.0, 0.0, 0.0);
    for q in p {
        c = add(&c, q);
    }
    div(&c, p.len() as f64)
}

/// `RnPolygPaintMinMax`: (xmin, xmax, ymin, ymax)
fn min_max(p: &[i32]) -> (i32, i32, i32, i32) {
    let (mut xmin, mut ymin) = (p[0], p[1]);
    let (mut xmax, mut ymax) = (xmin, ymin);
    for i in 1..p.len() / 2 {
        if p[i * 2] < xmin {
            xmin = p[i * 2];
        }
        if xmax < p[i * 2] {
            xmax = p[i * 2];
        }
        if p[i * 2 + 1] < ymin {
            ymin = p[i * 2 + 1];
        }
        if ymax < p[i * 2 + 1] {
            ymax = p[i * 2 + 1];
        }
    }
    (xmin, xmax, ymin, ymax)
}

/// `RnFrontFace`
fn front_face(nv: &Point, ev: &Point, lv: &Point) -> bool {
    let col = nv.x * lv.x + nv.y * lv.y + nv.z * lv.z;
    let coe = nv.x * ev.x + nv.y * ev.y + nv.z * ev.z;
    !(col * coe >= 0.0)
}

/// `RnDiffuseReflectionLight`
fn diffuse(nv: &Point, lv: &Point) -> f64 {
    bi_abs(inner(&normalize(nv), &normalize(lv)))
}

/// `OuterLength`
fn outer_length(p1: &Point, p2: &Point, p3: &Point) -> f64 {
    let o = outer_product(&sub(p2, p1), &sub(p3, p1));
    length_point3(&o)
}

/// `BiCrossPoint` (line `o + t*v` against plane through `po` with normal `pn`)
fn cross_point(o: &Point, v: &Point, po: &Point, pn: &Point) -> Option<Point> {
    let fa = -pn.x * (o.x - po.x) - pn.y * (o.y - po.y) - pn.z * (o.z - po.z);
    let fb = pn.x * v.x + pn.y * v.y + pn.z * v.z;
    if bi_abs(fb) < YSEPS {
        return None;
    }
    Some(Point::new(
        o.x + v.x * fa / fb,
        o.y + v.y * fa / fb,
        o.z + v.z * fa / fb,
    ))
}

/// `BiLine2CrossPoint` (`ilncross.c`): the crossing as `l2o + s*l2v`.
fn line2_cross_point(l1o: &Point2, l1v: &Point2, l2o: &Point2, l2v: &Point2) -> Option<Point2> {
    let (x1, y1, x2, y2) = (l1o.x, l1o.y, l2o.x, l2o.y);
    let (ax, ay, bx, by) = (l1v.x, l1v.y, l2v.x, l2v.y);
    let fr = bx * ay - by * ax;
    if bi_abs(fr) <= YSEPS {
        return None;
    }
    let s = (ay * (x1 - x2) + ax * (y2 - y1)) / fr;
    Some(Point2::new(l2o.x + l2v.x * s, l2o.y + l2v.y * s))
}

/// `BiOpenTiff24` + `BiWriteLineTiff24`: big-endian ("MM") baseline RGB TIFF
/// with the original's fixed header layout (pixel data at offset 0x200).
pub fn write_tiff24(wid: i32, hei: i32, px: impl Fn(i32, i32) -> [u8; 3]) -> Vec<u8> {
    let mut f: Vec<u8> = vec![b'M', b'M', 0, 0x2a, 0, 0, 0, 8, 0, 0x0f];
    let mut tag = |tag: u16, ty: u16, lng: u32, value: u32| {
        f.extend_from_slice(&tag.to_be_bytes());
        f.extend_from_slice(&ty.to_be_bytes());
        f.extend_from_slice(&lng.to_be_bytes());
        f.extend_from_slice(&value.to_be_bytes());
    };
    let (w, h) = (wid as u32, hei as u32);
    tag(0x0fe, 4, 1, 0);
    tag(0x100, 3, 1, w << 16);
    tag(0x101, 3, 1, h << 16);
    tag(0x102, 3, 3, 0x1e4);
    tag(0x103, 3, 1, 1 << 16);
    tag(0x106, 3, 1, 2 << 16);
    tag(0x10A, 3, 1, 1 << 16);
    tag(0x111, 4, 1, 0x200);
    tag(0x115, 3, 1, 3 << 16);
    tag(0x116, 4, 1, h);
    tag(0x117, 4, 1, w.wrapping_mul(h).wrapping_mul(3));
    tag(0x119, 3, 3, 0x1ea);
    tag(0x11a, 5, 1, 0x1f0);
    tag(0x11b, 5, 1, 0x1f8);
    tag(0x11c, 3, 1, 1 << 16);
    f.extend_from_slice(&[0, 0, 0, 0]);
    f.extend_from_slice(&[0u8; 290]);
    f.extend_from_slice(&[0, 8, 0, 8, 0, 8, 0, 255, 0, 255, 0, 255]);
    for v in [0x4bu32, 1, 0x4b, 1] {
        f.extend_from_slice(&v.to_be_bytes());
    }
    for y in 0..hei {
        for x in 0..wid {
            f.extend_from_slice(&px(x, y));
        }
    }
    f
}
