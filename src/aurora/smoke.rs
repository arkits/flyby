//! Smoke trails from `aurora/src/asmoke.c` (the version linked into the
//! screensaver, which differs from `flyby2/ASMOKE.C`: it has the
//! "anti smoke trembling" ribbon walk and the `rt<tc` colour test).
//!
//! The same module also implements `flyby2/ASMOKE.C`, the copy linked into
//! the standalone app, selected by [`SmokeFlavor`].  Ribbon, wire, trail and
//! solid smoke are ported; net smoke exists only in the Aurora copy and is
//! never selected.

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

/// Which copy of the smoke code is in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmokeFlavor {
    /// `aurora/src/asmoke.c` (screensaver): "anti smoke trembling" walk for
    /// ribbon and solid smoke, colour interpolation only while `rt<tc`.
    Aurora,
    /// `flyby2/ASMOKE.C` (standalone app): every kind walks back from the
    /// newest node, and the colour test is `tc<rt`.  With the default
    /// `tc=0` that evaluates `(int)(0*rt/0)` = `(int)NaN`, which on x64 is
    /// 0x80000000 and is added to every colour component.
    Flyby2,
}

pub struct SmokeClass {
    pub flavor: SmokeFlavor,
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
            flavor: SmokeFlavor::Aurora,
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
fn current_smoke_color(att: &SmokeAttr, rt: f64, flavor: SmokeFlavor) -> Color {
    let interpolate = match flavor {
        SmokeFlavor::Aurora => rt < att.tc,
        SmokeFlavor::Flyby2 => att.tc < rt,
    };
    if interpolate {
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
    fn ins_ribbon_smoke(
        &mut self,
        att: &SmokeAttr,
        flavor: SmokeFlavor,
        node: &[SmokeNode],
        n0: usize,
        n1: usize,
        t: f64,
    ) {
        let rt0 = t - node[n0].t;
        let rt1 = t - node[n1].t;
        if att.t0 <= rt0 && rt1 <= att.t1 {
            let c = current_smoke_color(att, rt0, flavor);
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
    fn ins_wire_smoke(
        &mut self,
        att: &SmokeAttr,
        flavor: SmokeFlavor,
        node: &[SmokeNode],
        n0: usize,
        n1: usize,
        t: f64,
    ) {
        let rt0 = t - node[n0].t;
        let rt1 = t - node[n1].t;
        if att.t0 <= rt0 && rt1 <= att.t1 {
            let c = current_smoke_color(att, rt0, flavor);
            self.ins_line(&node[n0].axs.p, &node[n1].axs.p, &c);
        }
    }

    /// `ArInsTrailSmoke`
    fn ins_trail_smoke(
        &mut self,
        att: &SmokeAttr,
        flavor: SmokeFlavor,
        node: &[SmokeNode],
        n0: usize,
        n1: usize,
        t: f64,
    ) {
        let rt0 = t - node[n0].t;
        let rt1 = t - node[n1].t;
        if att.t0 <= rt0 && rt1 <= att.t1 {
            let c = current_smoke_color(att, rt0, flavor);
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

    /// `ArInsSolidSmoke`: four round quads (two triangles each) around the
    /// path, using the node's left/up vectors as normals.
    fn ins_solid_smoke(
        &mut self,
        att: &SmokeAttr,
        flavor: SmokeFlavor,
        node: &[SmokeNode],
        n0: usize,
        n1: usize,
        t: f64,
    ) {
        let rt0 = t - node[n0].t;
        let rt1 = t - node[n1].t;
        if att.t0 <= rt0 && rt1 <= att.t1 {
            let c = current_smoke_color(att, rt0, flavor);
            let w0 = smaller(att.iniw + att.dw * rt0, att.maxw);
            let w1 = smaller(att.iniw + att.dw * rt1, att.maxw);
            let lv1 = mul(&node[n0].left, w0 / 2.0);
            let lv2 = mul(&node[n1].left, w1 / 2.0);
            let uv1 = mul(&node[n0].up, w0 / 2.0);
            let uv2 = mul(&node[n1].up, w1 / 2.0);
            let (p0, p1) = (&node[n0].axs.p, &node[n1].axs.p);
            let vtx = [
                add(p0, &lv1),
                sub(p0, &lv1),
                add(p1, &lv2),
                sub(p1, &lv2),
                add(p0, &uv1),
                sub(p0, &uv1),
                add(p1, &uv2),
                sub(p1, &uv2),
            ];
            let nom = [
                node[n0].left,
                sub(&BI_ORG_P, &node[n0].left),
                node[n1].left,
                sub(&BI_ORG_P, &node[n1].left),
                node[n0].up,
                sub(&BI_ORG_P, &node[n0].up),
                node[n1].up,
                sub(&BI_ORG_P, &node[n1].up),
            ];
            for (i1, i2, i3, i4) in [(0, 2, 6, 4), (4, 6, 3, 1), (1, 3, 7, 5), (5, 7, 2, 0)] {
                // ArInsSolidSmokePolyg
                self.ins_round_polyg(&[vtx[i1], vtx[i2], vtx[i3]], &[nom[i1], nom[i2], nom[i3]], &c);
                self.ins_round_polyg(&[vtx[i1], vtx[i3], vtx[i4]], &[nom[i1], nom[i3], nom[i4]], &c);
            }
        }
    }

    fn ins_segment(
        &mut self,
        kind: i32,
        att: &SmokeAttr,
        flavor: SmokeFlavor,
        pth: &[SmokeNode],
        n: usize,
        m: usize,
        t: f64,
    ) {
        match kind {
            ARS_RIBBONSMOKE => self.ins_ribbon_smoke(att, flavor, pth, n, m, t),
            ARS_WIRESMOKE => self.ins_wire_smoke(att, flavor, pth, n, m, t),
            ARS_TRAILSMOKE => self.ins_trail_smoke(att, flavor, pth, n, m, t),
            ARS_SOLIDSMOKE => self.ins_solid_smoke(att, flavor, pth, n, m, t),
            _ => {}
        }
    }

    /// The "anti smoke trembling" walk (Aurora, ribbon and solid smoke):
    /// oldest to newest, stepping by the level-of-detail step.
    fn walk_forward(
        &mut self,
        kind: i32,
        cla: &SmokeClass,
        att: &SmokeAttr,
        inst: &SmokeInst,
        n_end: i32,
        n_sta: i32,
        ctim: f64,
        eye: &PosAtt,
    ) {
        let pth = &inst.pth;
        let mut m = n_end;
        while m < n_sta {
            let Some(mp) = pth.get(m as usize).filter(|_| m >= 0) else {
                break;
            };
            let stp = cla.step(&mp.axs.p, &eye.p);
            let n = if n_sta < m + stp { n_sta } else { m + stp };
            let n = inst.walk_young(n, att.t0, ctim);
            if m < n {
                self.ins_segment(kind, att, cla.flavor, pth, n as usize, m as usize, ctim);
            }
            m += stp;
        }
    }

    /// The original walk: skip nodes younger than `t0`, then newest to
    /// oldest.
    fn walk_backward(
        &mut self,
        kind: i32,
        cla: &SmokeClass,
        att: &SmokeAttr,
        inst: &SmokeInst,
        n_end: i32,
        n_sta: i32,
        ctim: f64,
        eye: &PosAtt,
    ) {
        let pth = &inst.pth;
        let mut n = inst.walk_young(n_sta, att.t0, ctim);
        while n > n_end {
            let Some(np) = pth.get(n as usize).filter(|_| n >= 0) else {
                break;
            };
            let stp = cla.step(&np.axs.p, &eye.p);
            let m = if n_end > n - stp { n_end } else { n - stp };
            self.ins_segment(kind, att, cla.flavor, pth, n as usize, m as usize, ctim);
            n -= stp;
        }
    }

    /// `ArInsSmokeTips`
    fn ins_smoke_tips(&mut self, cla: &SmokeClass, inst: &SmokeInst, n_end: i32, n_sta: i32, ctim: f64, eye: &PosAtt) {
        match cla.flavor {
            SmokeFlavor::Aurora => {
                if cla.sw & ARS_RIBBONSMOKE != 0 {
                    self.walk_forward(ARS_RIBBONSMOKE, cla, &cla.rbn, inst, n_end, n_sta, ctim, eye);
                }
                if cla.sw & ARS_SOLIDSMOKE != 0 {
                    self.walk_forward(ARS_SOLIDSMOKE, cla, &cla.sld, inst, n_end, n_sta, ctim, eye);
                }
                if cla.sw & ARS_WIRESMOKE != 0 {
                    self.walk_backward(ARS_WIRESMOKE, cla, &cla.wir, inst, n_end, n_sta, ctim, eye);
                }
                if cla.sw & ARS_TRAILSMOKE != 0 {
                    self.walk_backward(ARS_TRAILSMOKE, cla, &cla.trl, inst, n_end, n_sta, ctim, eye);
                }
                // ARS_NETSMOKE is never selected by either program.
            }
            SmokeFlavor::Flyby2 => {
                if cla.sw & ARS_RIBBONSMOKE != 0 {
                    self.walk_backward(ARS_RIBBONSMOKE, cla, &cla.rbn, inst, n_end, n_sta, ctim, eye);
                }
                if cla.sw & ARS_WIRESMOKE != 0 {
                    self.walk_backward(ARS_WIRESMOKE, cla, &cla.wir, inst, n_end, n_sta, ctim, eye);
                }
                if cla.sw & ARS_TRAILSMOKE != 0 {
                    self.walk_backward(ARS_TRAILSMOKE, cla, &cla.trl, inst, n_end, n_sta, ctim, eye);
                }
                if cla.sw & ARS_SOLIDSMOKE != 0 {
                    self.walk_backward(ARS_SOLIDSMOKE, cla, &cla.sld, inst, n_end, n_sta, ctim, eye);
                }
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
