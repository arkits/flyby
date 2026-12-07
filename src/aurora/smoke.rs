//! Smoke trails from `aurora/src/asmoke.c` (the version linked into the
//! screensaver, which differs from `flyby2/ASMOKE.C`: it has the
//! "anti smoke trembling" ribbon walk and the `rt<tc` colour test).
//!
//! Only the smoke kinds the screensaver can reach are drawn: the ribbon smoke
//! (`DefSmokeType=ARS_RIBBONSMOKE` in `LoadEmbeddedFile`) and the trail used
//! for the vapour.  Wire smoke is ported too since it only needs lines.

use crate::impulse::gfx::Gfx;
use crate::impulse::types::*;

pub const ARS_RIBBONSMOKE: i32 = 1;
pub const ARS_WIRESMOKE: i32 = 2;
pub const ARS_TRAILSMOKE: i32 = 4;
pub const ARS_SOLIDSMOKE: i32 = 8;
pub const ARS_NETSMOKE: i32 = 16;

pub const ARS_MAX_TIP_PER_INST: usize = 8;

#[derive(Clone, Copy, Debug, Default)]
pub struct SmokeAttr {
    pub t0: f64,
    pub t1: f64,
    pub iniw: f64,
    pub maxw: f64,
    pub dw: f64,
    pub inic: Color,
    pub endc: Color,
    pub tc: f64,
}

impl SmokeAttr {
    fn init(t0: f64, t1: f64, wid: f64, c: &Color) -> Self {
        SmokeAttr {
            t0,
            t1,
            iniw: wid,
            maxw: wid,
            dw: 0.0,
            inic: *c,
            endc: *c,
            tc: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SmokeNode {
    pub axs: Axis,
    pub left: Point,
    pub up: Point,
    pub t: f64,
}

pub struct SmokeInst {
    pub n_max: i32,
    pub n_del: i32,
    pub n_pth: i32,
    pub n_tip: i32,
    pub tip: [i32; ARS_MAX_TIP_PER_INST * 2],
    pub pth: Vec<SmokeNode>,
}

pub struct SmokeClass {
    pub stp: [i32; 3],
    pub bbx: [Point; 3],
    pub sw: i32,
    pub rbn: SmokeAttr,
    pub wir: SmokeAttr,
    pub trl: SmokeAttr,
    pub sld: SmokeAttr,
    pub net: SmokeAttr,
}

impl SmokeClass {
    /// `ArInitSmokeClass`
    pub fn new() -> Self {
        let a = SmokeAttr::init(0.0, 1.0, 1.0, &BI_WHITE);
        SmokeClass {
            stp: [1; 3],
            bbx: [BI_ORG_P; 3],
            sw: 0,
            rbn: a,
            wir: a,
            trl: a,
            sld: a,
            net: a,
        }
    }

    /// `ArSetSmokeBoundingBox`.  FLYBY2 passes a two-element `bbx` array, so
    /// `bbx[2]` is whatever follows on the stack; it is never read.
    pub fn set_bounding_box(&mut self, stp: [i32; 3], bbx: [Point; 2]) {
        for i in 0..3 {
            self.stp[i] = if 1 > stp[i] { 1 } else { stp[i] };
        }
        self.bbx[0] = bbx[0];
        self.bbx[1] = bbx[1];
    }

    pub fn set_type(&mut self, attr: i32) {
        self.sw = attr;
    }

    fn for_each_attr(&mut self, ty: i32, mut f: impl FnMut(&mut SmokeAttr)) {
        if ty & ARS_RIBBONSMOKE != 0 {
            f(&mut self.rbn);
        }
        if ty & ARS_WIRESMOKE != 0 {
            f(&mut self.wir);
        }
        if ty & ARS_TRAILSMOKE != 0 {
            f(&mut self.trl);
        }
        if ty & ARS_SOLIDSMOKE != 0 {
            f(&mut self.sld);
        }
        if ty & ARS_NETSMOKE != 0 {
            f(&mut self.net);
        }
    }

    /// `ArSetSmokeLife`
    pub fn set_life(&mut self, ty: i32, t0: f64, t1: f64) {
        self.for_each_attr(ty, |a| {
            a.t0 = t0;
            a.t1 = t1;
        });
    }

    /// `ArSetSmokeWidth`
    pub fn set_width(&mut self, ty: i32, w0: f64, w1: f64, dw: f64) {
        self.for_each_attr(ty, |a| {
            a.iniw = w0;
            a.maxw = w1;
            a.dw = dw;
        });
    }

    /// `ArInsSmokeStep`
    fn step(&self, ndp: &Point, eye: &Point) -> i32 {
        let mut dif = sub(eye, ndp);
        let mut i = 0usize;
        while i < 2 {
            dif.x = crate::impulse::calc::bi_abs(dif.x);
            dif.y = crate::impulse::calc::bi_abs(dif.y);
            dif.z = crate::impulse::calc::bi_abs(dif.z);
            if dif.x < self.bbx[i].x && dif.y < self.bbx[i].y && dif.z < self.bbx[i].z {
                break;
            }
            i += 1;
        }
        self.stp[i]
    }
}

impl Default for SmokeClass {
    fn default() -> Self {
        Self::new()
    }
}

impl SmokeInst {
    /// `ArInitSmokeInstance`
    pub fn new(n_node: i32, n_del_when_overflow: i32) -> Self {
        SmokeInst {
            n_max: n_node,
            n_del: n_del_when_overflow,
            n_pth: 0,
            n_tip: 0,
            tip: [0; ARS_MAX_TIP_PER_INST * 2],
            pth: vec![SmokeNode::default(); n_node.max(0) as usize],
        }
    }

    /// `ArBeginAppendSmokeNode`
    pub fn begin_append(&mut self) {
        if self.n_tip as usize >= ARS_MAX_TIP_PER_INST {
            for i in 0..ARS_MAX_TIP_PER_INST - 1 {
                self.tip[i * 2] = self.tip[i * 2 + 2];
                self.tip[i * 2 + 1] = self.tip[i * 2 + 3];
            }
            self.n_tip = ARS_MAX_TIP_PER_INST as i32 - 1;
        }
        let k = self.n_tip as usize * 2;
        self.tip[k] = self.n_pth;
        self.tip[k + 1] = self.n_pth;
        self.n_tip += 1;
    }

    /// `ArAppendSmokeNode`
    pub fn append(&mut self, pos: &PosAtt, t: f64) -> bool {
        if self.n_tip <= 0 {
            return false;
        }
        if self.n_pth >= self.n_max {
            if self.n_del > 0 {
                for i in 0..(self.n_max - self.n_del) as usize {
                    self.pth[i] = self.pth[i + self.n_del as usize];
                }
                for v in self.tip.iter_mut() {
                    let d = *v - self.n_del;
                    *v = if 0 > d { 0 } else { d };
                }
                self.n_pth = self.n_max - self.n_del;
            } else {
                return false;
            }
        }
        let axs = make_axis(pos);
        let node = SmokeNode {
            left: rot_fast_l2g(&BI_VEC_X, &axs.t),
            up: rot_fast_l2g(&BI_VEC_Y, &axs.t),
            axs,
            t,
        };
        self.pth[self.n_pth as usize] = node;
        self.tip[self.n_tip as usize * 2 - 1] = self.n_pth;
        self.n_pth += 1;
        true
    }

    /// `ArEndAppendSmokeNode`
    pub fn end_append(&mut self) {
        if self.n_tip > 0 {
            self.tip[self.n_tip as usize * 2 - 1] = self.n_pth - 1;
        }
    }

    /// `ArClearSmokeInstance`
    pub fn clear(&mut self) {
        self.n_pth = 0;
        self.n_tip = 0;
    }

    /// Node time for the tip walks.  The C code can index one slot past the
    /// written nodes (or before index 0) and read stale memory; every such
    /// case ends the walk without drawing, which `None` reproduces.
    fn node_t(&self, n: i32) -> Option<f64> {
        if n >= 0 && (n as usize) < self.pth.len() {
            Some(self.pth[n as usize].t)
        } else {
            None
        }
    }

    /// `while(t0>ctim-inst->pth[n].t) n--;`
    fn walk_young(&self, mut n: i32, t0: f64, ctim: f64) -> i32 {
        while let Some(t) = self.node_t(n) {
            if t0 > ctim - t {
                n -= 1;
            } else {
                break;
            }
        }
        n
    }
}

/// `ArGetCurrentSmokeColor` (Aurora version)
fn current_smoke_color(att: &SmokeAttr, rt: f64) -> Color {
    if rt < att.tc {
        let f = |i: u32, e: u32| -> u32 {
            // (real)(endc-inic) is an *unsigned* difference in C.
            let d = e.wrapping_sub(i) as f64;
            i.wrapping_add(crate::impulse::types::c_long(d * rt / att.tc) as u32)
        };
        Color {
            r: f(att.inic.r, att.endc.r),
            g: f(att.inic.g, att.endc.g),
            b: f(att.inic.b, att.endc.b),
        }
    } else {
        att.endc
    }
}

#[inline]
fn smaller(a: f64, b: f64) -> f64 {
    if a < b {
        a
    } else {
        b
    }
}

impl Gfx {
    /// `ArInsRibbonSmoke`
    fn ins_ribbon_smoke(&mut self, att: &SmokeAttr, node: &[SmokeNode], n0: usize, n1: usize, t: f64) {
        let rt0 = t - node[n0].t;
        let rt1 = t - node[n1].t;
        if att.t0 <= rt0 && rt1 <= att.t1 {
            let c = current_smoke_color(att, rt0);
            let w0 = smaller(att.iniw + att.dw * rt0, att.maxw);
            let w1 = smaller(att.iniw + att.dw * rt1, att.maxw);
            let v1 = mul(&node[n0].left, w0 / 2.0);
            let v2 = mul(&node[n1].left, w1 / 2.0);
            let sq = [
                add(&node[n0].axs.p, &v1),
                sub(&node[n0].axs.p, &v1),
                add(&node[n1].axs.p, &v2),
                sub(&node[n1].axs.p, &v2),
            ];
            self.ins_polyg(&[sq[0], sq[1], sq[2]], &c);
            self.ins_polyg(&[sq[2], sq[1], sq[3]], &c);
        }
    }

    /// `ArInsWireSmoke`
    fn ins_wire_smoke(&mut self, att: &SmokeAttr, node: &[SmokeNode], n0: usize, n1: usize, t: f64) {
        let rt0 = t - node[n0].t;
        let rt1 = t - node[n1].t;
        if att.t0 <= rt0 && rt1 <= att.t1 {
            let c = current_smoke_color(att, rt0);
            self.ins_line(&node[n0].axs.p, &node[n1].axs.p, &c);
        }
    }

    /// `ArInsTrailSmoke`
    fn ins_trail_smoke(&mut self, att: &SmokeAttr, node: &[SmokeNode], n0: usize, n1: usize, t: f64) {
        let rt0 = t - node[n0].t;
        let rt1 = t - node[n1].t;
        if att.t0 <= rt0 && rt1 <= att.t1 {
            let c = current_smoke_color(att, rt0);
            let w0 = smaller(att.iniw + att.dw * rt0, att.maxw);
            let w1 = smaller(att.iniw + att.dw * rt1, att.maxw);
            let v1 = mul(&node[n0].left, w0 / 2.0);
            let v2 = mul(&node[n1].left, w1 / 2.0);
            let sq = [
                add(&node[n0].axs.p, &v1),
                sub(&node[n0].axs.p, &v1),
                add(&node[n1].axs.p, &v2),
                sub(&node[n1].axs.p, &v2),
            ];
            self.ins_line(&sq[0], &sq[2], &c);
            self.ins_line(&sq[1], &sq[3], &c);
        }
    }

    /// `ArInsSmokeTips` (Aurora version)
    fn ins_smoke_tips(&mut self, cla: &SmokeClass, inst: &SmokeInst, n_end: i32, n_sta: i32, ctim: f64, eye: &PosAtt) {
        let pth = &inst.pth;

        if cla.sw & ARS_RIBBONSMOKE != 0 {
            let mut m = n_end;
            while m < n_sta {
                let Some(mp) = pth.get(m as usize).filter(|_| m >= 0) else {
                    break;
                };
                let stp = cla.step(&mp.axs.p, &eye.p);
                let n = if n_sta < m + stp { n_sta } else { m + stp };
                let n = inst.walk_young(n, cla.rbn.t0, ctim);
                if m < n {
                    self.ins_ribbon_smoke(&cla.rbn, pth, n as usize, m as usize, ctim);
                }
                m += stp;
            }
        }

        // ARS_SOLIDSMOKE / ARS_NETSMOKE are unreachable from the screensaver
        // (see module docs).

        for (bit, att, kind) in [(ARS_WIRESMOKE, &cla.wir, 0), (ARS_TRAILSMOKE, &cla.trl, 1)] {
            if cla.sw & bit == 0 {
                continue;
            }
            let mut n = inst.walk_young(n_sta, att.t0, ctim);
            while n > n_end {
                let Some(np) = pth.get(n as usize).filter(|_| n >= 0) else {
                    break;
                };
                let stp = cla.step(&np.axs.p, &eye.p);
                let m = if n_end > n - stp { n_end } else { n - stp };
                if kind == 0 {
                    self.ins_wire_smoke(att, pth, n as usize, m as usize, ctim);
                } else {
                    self.ins_trail_smoke(att, pth, n as usize, m as usize, ctim);
                }
                n -= stp;
            }
        }
    }

    /// `ArInsSmoke`
    pub fn ins_smoke(&mut self, cla: &SmokeClass, inst: &SmokeInst, ctim: f64, eye: &PosAtt) {
        for i in 0..inst.n_tip as usize {
            self.ins_smoke_tips(cla, inst, inst.tip[i * 2], inst.tip[i * 2 + 1], ctim, eye);
        }
    }
}
