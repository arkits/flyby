//! Terrain meshes (`.TER`): loader, construction and insertion from
//! `impulse/src/iterrain.c`.

use super::calc::*;
use super::gfx::Gfx;
use super::text::*;
use super::types::*;

#[derive(Clone, Debug, Default)]
pub struct TerBlock {
    pub y: f64,
    pub lup: bool,
    pub vis: [bool; 2],
    pub col: [Color; 2],
    pub n: [Point; 2],
    pub c: [Point; 2],
    pub tr0: [Point; 3],
    pub tr1: [Point; 3],
}

#[derive(Clone, Debug, Default)]
pub struct Ter {
    pub x_siz: i32,
    pub z_siz: i32,
    pub x_wid: f64,
    pub z_wid: f64,
    pub blk: Vec<TerBlock>,
    pub side: [bool; 4],
    pub sd_col: [Color; 4],
    pub bbox: [Point; 8],
    pub sd_plg: [Vec<Point>; 4],
}

const TM_CMD: &[&str] = &["NBL", "TMS", "BOT", "RIG", "LEF", "TOP", "BLO", "END", "REM"];

impl Ter {
    fn seek_blk(&self, x: i32, z: i32) -> &TerBlock {
        &self.blk[(z * (self.x_siz + 1) + x) as usize]
    }

    fn blk_point(&self, x: i32, z: i32) -> Point {
        Point::new(self.x_wid * x as f64, self.seek_blk(x, z).y, self.z_wid * z as f64)
    }

    /// `BiTmGetBlkTrgs`
    fn blk_trgs(&self, x: i32, z: i32) -> [Point; 6] {
        let ed = [
            self.blk_point(x, z),
            self.blk_point(x + 1, z),
            self.blk_point(x, z + 1),
            self.blk_point(x + 1, z + 1),
        ];
        if self.seek_blk(x, z).lup {
            [ed[1], ed[3], ed[2], ed[0], ed[1], ed[2]]
        } else {
            [ed[0], ed[3], ed[2], ed[0], ed[1], ed[3]]
        }
    }

    /// `BiLoadTer`: the same parser fed from a file.
    pub fn load_file(vfs: &crate::vfs::Vfs, fn_org: &str) -> Option<Ter> {
        Self::load_from_lines(&vfs.lines(&crate::vfs::constrain_file_name(fn_org))?)
    }

    /// `BiLoadTerFromString`
    pub fn load_from_lines(lines: &[String]) -> Option<Ter> {
        let mut src = LineSource::new(lines);
        let head = src.get().unwrap_or_default();
        if !capitalize(&head).starts_with("TERRMESH") {
            return None;
        }
        let mut tm = Ter {
            x_wid: 100.0,
            z_wid: 100.0,
            ..Default::default()
        };
        let mut blk = 0usize;
        while let Some(line) = src.get() {
            let av = arguments(&line);
            if av.is_empty() {
                continue;
            }
            let cmd = command_number(&av[0], TM_CMD)?;
            match cmd {
                0 => {
                    if av.len() < 3 {
                        return None;
                    }
                    tm.x_siz = atoi(&av[1]);
                    tm.z_siz = atoi(&av[2]);
                    let nblk = (atoi(&av[1]) + 1) * (atoi(&av[2]) + 1);
                    if nblk <= 0 {
                        return None;
                    }
                    tm.blk = vec![TerBlock::default(); nblk as usize];
                }
                1 => {
                    if av.len() < 3 {
                        return None;
                    }
                    tm.x_wid = atof(&av[1]);
                    tm.z_wid = atof(&av[2]);
                }
                2..=5 => {
                    if av.len() < 4 {
                        return None;
                    }
                    let k = cmd - 2;
                    tm.side[k] = true;
                    tm.sd_col[k] = Color::rgb(atoi(&av[1]), atoi(&av[2]), atoi(&av[3]));
                }
                6 => {
                    if av.len() < 2 || tm.x_siz < 0 || tm.z_siz < 0 || blk >= tm.blk.len() {
                        return None;
                    }
                    let b = &mut tm.blk[blk];
                    b.y = atof(&av[1]);
                    b.lup = false;
                    b.vis = [false, false];
                    b.col = [Color::rgb(0, 0, 0), Color::rgb(0, 0, 0)];
                    if av.len() >= 3 {
                        let l = av[2].as_bytes().first().copied().unwrap_or(0);
                        b.lup = l == b'L' || l == b'l';
                        if av.len() >= 11 {
                            b.vis[0] = av[3] == "ON";
                            b.col[0] = Color::rgb(atoi(&av[4]), atoi(&av[5]), atoi(&av[6]));
                            b.vis[1] = av[7] == "ON";
                            b.col[1] = Color::rgb(atoi(&av[8]), atoi(&av[9]), atoi(&av[10]));
                        }
                    }
                    blk += 1;
                }
                7 => {
                    tm.construct();
                    return Some(tm);
                }
                8 => {}
                _ => unreachable!(),
            }
        }
        None
    }

    /// `BiConstTer`
    fn construct(&mut self) {
        let mut min = Point::new(0.0, 0.0, 0.0);
        // The original uses zWid*zWid (not zWid*zSiz) for the box depth.
        let mut max = Point::new(self.x_wid * self.x_siz as f64, self.blk[0].y, self.z_wid * self.z_wid);
        for z in 0..=self.z_siz {
            for x in 0..=self.x_siz {
                let by = self.seek_blk(x, z).y;
                min.y = if by < min.y { by } else { min.y };
                max.y = if by > max.y { by } else { max.y };
                if z != self.z_siz && x != self.x_siz {
                    let tri = self.blk_trgs(x, z);
                    let idx = (z * (self.x_siz + 1) + x) as usize;
                    let b = &mut self.blk[idx];
                    b.tr0 = [tri[0], tri[1], tri[2]];
                    b.tr1 = [tri[3], tri[4], tri[5]];
                    b.n[0] = trg_norm(&b.tr0);
                    b.n[1] = trg_norm(&b.tr1);
                    b.c[0] = trg_cntr(&b.tr0);
                    b.c[1] = trg_cntr(&b.tr1);
                }
            }
        }

        let (xs, zs) = (self.x_siz, self.z_siz);
        let (xw, zw) = (self.x_wid, self.z_wid);
        if self.side[0] {
            let mut t = Vec::new();
            for i in 0..xs {
                let (y0, y1) = (self.seek_blk(i, 0).y, self.seek_blk(i + 1, 0).y);
                t.extend_from_slice(&[
                    Point::new(i as f64 * xw, 0.0, 0.0),
                    Point::new((i + 1) as f64 * xw, 0.0, 0.0),
                    Point::new((i + 1) as f64 * xw, y1, 0.0),
                    Point::new(i as f64 * xw, y0, 0.0),
                ]);
            }
            self.sd_plg[0] = t;
        }
        if self.side[1] {
            let mut t = Vec::new();
            for i in 0..zs {
                let (y0, y1) = (self.seek_blk(xs, i).y, self.seek_blk(xs, i + 1).y);
                let x = xw * xs as f64;
                t.extend_from_slice(&[
                    Point::new(x, 0.0, i as f64 * zw),
                    Point::new(x, 0.0, (i + 1) as f64 * zw),
                    Point::new(x, y1, (i + 1) as f64 * zw),
                    Point::new(x, y0, i as f64 * zw),
                ]);
            }
            self.sd_plg[1] = t;
        }
        if self.side[2] {
            let mut t = Vec::new();
            for i in 0..xs {
                let (y0, y1) = (self.seek_blk(i, zs).y, self.seek_blk(i + 1, zs).y);
                let z = zw * zs as f64;
                t.extend_from_slice(&[
                    Point::new(i as f64 * xw, 0.0, z),
                    Point::new((i + 1) as f64 * xw, 0.0, z),
                    Point::new((i + 1) as f64 * xw, y1, z),
                    Point::new(i as f64 * xw, y0, z),
                ]);
            }
            self.sd_plg[2] = t;
        }
        if self.side[3] {
            let mut t = Vec::new();
            for i in 0..zs {
                let (y0, y1) = (self.seek_blk(0, i).y, self.seek_blk(0, i + 1).y);
                t.extend_from_slice(&[
                    Point::new(0.0, 0.0, i as f64 * zw),
                    Point::new(0.0, 0.0, (i + 1) as f64 * zw),
                    Point::new(0.0, y1, (i + 1) as f64 * zw),
                    Point::new(0.0, y0, i as f64 * zw),
                ]);
            }
            self.sd_plg[3] = t;
        }

        self.bbox = [
            Point::new(min.x, min.y, min.z),
            Point::new(max.x, min.y, min.z),
            Point::new(min.x, max.y, min.z),
            Point::new(max.x, max.y, min.z),
            Point::new(min.x, min.y, max.z),
            Point::new(max.x, min.y, max.z),
            Point::new(min.x, max.y, max.z),
            Point::new(max.x, max.y, max.z),
        ];
    }
}

/// `BiTmConstTrgNorm`
fn trg_norm(tri: &[Point; 3]) -> Point {
    let v1 = sub(&tri[2], &tri[1]);
    let v2 = sub(&tri[1], &tri[0]);
    normalize(&outer_product(&v1, &v2))
}

/// `BiTmConstTrgCntr`
fn trg_cntr(tri: &[Point; 3]) -> Point {
    let sum = add(&add(&tri[0], &tri[1]), &tri[2]);
    div(&sum, 3.0)
}

const SIDE_NOM: [Point; 4] = [
    Point {
        x: 0.0,
        y: 0.0,
        z: -1.0,
    },
    Point { x: 1.0, y: 0.0, z: 0.0 },
    Point { x: 0.0, y: 0.0, z: 1.0 },
    Point {
        x: -1.0,
        y: 0.0,
        z: 0.0,
    },
];

impl Gfx {
    /// `BiTmGetCenter`: the vertex farthest from the viewer.
    fn tm_get_center(&self, tri: &[Point; 3]) -> Point {
        let trs = [
            conv_l2g(&tri[0], &self.cnv_axs),
            conv_l2g(&tri[1], &self.cnv_axs),
            conv_l2g(&tri[2], &self.cnv_axs),
        ];
        if trs[0].z > trs[1].z && trs[0].z > trs[2].z {
            tri[0]
        } else if trs[1].z > trs[2].z {
            tri[1]
        } else {
            tri[2]
        }
    }

    /// `BiInsTer`
    pub fn ins_ter(&mut self, ter: &Ter, pos: &PosAtt) {
        self.push_matrix(pos);
        let bbx: Vec<Point> = ter.bbox.iter().map(|b| conv_l2g(b, &self.cnv_axs)).collect();
        if !self.check_inside_viewport(&bbx).0 {
            self.pop_matrix();
            return;
        }
        for z in 0..ter.z_siz {
            for x in 0..ter.x_siz {
                let blk = ter.seek_blk(x, z);
                if blk.vis[0] {
                    let cen = self.tm_get_center(&blk.tr0);
                    self.ins_polyg_fast(&blk.tr0, Some(&cen), &blk.n[0], &blk.col[0]);
                }
                if blk.vis[1] {
                    let cen = self.tm_get_center(&blk.tr1);
                    self.ins_polyg_fast(&blk.tr1, Some(&cen), &blk.n[1], &blk.col[1]);
                }
            }
        }
        for i in 0..4 {
            if ter.side[i] {
                let siz = if i % 2 == 0 { ter.x_siz } else { ter.z_siz };
                for j in 0..siz.max(0) as usize {
                    self.ins_polyg_fast(&ter.sd_plg[i][j * 4..j * 4 + 4], None, &SIDE_NOM[i], &ter.sd_col[i]);
                }
            }
        }
        self.pop_matrix();
    }
}
