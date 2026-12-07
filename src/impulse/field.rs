//! Field scenes (`.FLD`).  Loading follows Aurora's `ArLoadFldFromString`
//! (`aurora/src/afldfile.c` + the packed-object store in `ashare.c`), which is
//! what the screensaver uses for its embedded data; drawing follows
//! `impulse/src/ifield.c`.

use std::rc::Rc;

use super::calc::*;
use super::gfx::Gfx;
use super::pc2::Pc2;
use super::srf::Srf;
use super::terrain::Ter;
use super::text::*;
use super::types::*;
use crate::vfs::{constrain_file_name, separate_path_file, Vfs};

pub struct FldSrf {
    pub pos: PosAtt,
    pub srf: Rc<Srf>,
    pub fn_: String,
    pub id: i32,
    pub tag: String,
    pub lod_dist: f64,
}

pub struct FldTer {
    pub pos: PosAtt,
    pub ter: Rc<Ter>,
    pub fn_: String,
    pub id: i32,
    pub tag: String,
    pub lod_dist: f64,
}

pub struct FldPc2 {
    pub pos: PosAtt,
    pub pc2: Rc<Pc2>,
    pub fn_: String,
    pub lod_dist: f64,
}

pub struct FldRgn {
    pub pos: PosAtt,
    pub min: Point2,
    pub max: Point2,
    pub id: i32,
    pub tag: String,
}

pub struct Field {
    pub sky: Color,
    pub gnd: Color,
    pub srf: Vec<FldSrf>,
    pub ter: Vec<FldTer>,
    pub pc2: Vec<FldPc2>,
    pub rgn: Vec<FldRgn>,
    pub plt: Vec<FldPc2>,
    pub fld: Vec<FldFld>,
}

pub struct FldFld {
    pub pos: PosAtt,
    pub fld: Rc<Field>,
    pub fn_: String,
    pub lod_dist: f64,
}

/// Where `FIL` references are resolved.
enum Loader<'v> {
    /// Aurora's packed objects (`PCK name nLine`), the screensaver's data.
    Pack(PackGroup),
    /// Files next to the field file (`sprintf(ful,"%s%s",pth,av[1])`).
    Files { vfs: &'v Vfs, pth: String },
}

impl Loader<'_> {
    fn srf(&mut self, name: &str) -> Option<Rc<Srf>> {
        match self {
            Loader::Pack(g) => load_srf_from_pack(g, name),
            Loader::Files { vfs, pth } => Srf::load_file(vfs, &format!("{pth}{name}")).map(Rc::new),
        }
    }
    fn pc2(&mut self, name: &str) -> Option<Rc<Pc2>> {
        match self {
            Loader::Pack(g) => load_pc2_from_pack(g, name),
            Loader::Files { vfs, pth } => Pc2::load_file(vfs, &format!("{pth}{name}")).map(Rc::new),
        }
    }
    fn ter(&mut self, name: &str) -> Option<Rc<Ter>> {
        match self {
            Loader::Pack(g) => load_ter_from_pack(g, name),
            Loader::Files { vfs, pth } => Ter::load_file(vfs, &format!("{pth}{name}")).map(Rc::new),
        }
    }
    fn fld(&mut self, name: &str) -> Option<Field> {
        match self {
            // ArReadFld calls ArLoadFld (a file); the embedded data has none.
            Loader::Pack(_) => None,
            Loader::Files { vfs, pth } => Field::load_file(vfs, &format!("{pth}{name}")),
        }
    }
}

const TOP_CMD: &[&str] = &[
    "FIELD", "PC2", "SRF", "TER", "RGN", "FLD", "GND", "SKY", "ENDF", "PLT", "PCK",
];
const FIL_CMD: &[&str] = &["FIL", "POS", "ID", "TAG", "END", "LOD"];
const RGN_CMD: &[&str] = &["ARE", "POS", "ID", "TAG", "END"];

/// One `ARPACKED` entry: lines stored by a `PCK name nLine` directive, plus
/// the object they were parsed into on first use (shared afterwards).
struct Packed {
    fn_: String,
    lines: Vec<String>,
    srf: Option<Rc<Srf>>,
    pc2: Option<Rc<Pc2>>,
    ter: Option<Rc<Ter>>,
}

struct PackGroup {
    lst: Vec<Packed>,
}

impl PackGroup {
    fn find(&mut self, name: &str) -> Option<&mut Packed> {
        // ArNewPackedObject prepends; lookups walk from the newest entry.
        self.lst.iter_mut().rev().find(|p| p.fn_ == name)
    }
}

fn parse_pos(av: &[String]) -> PosAtt {
    PosAtt {
        p: Point::new(atof(arg(av, 1)), atof(arg(av, 2)), atof(arg(av, 3))),
        a: Angle::new(atoi(arg(av, 4)), atoi(arg(av, 5)), atoi(arg(av, 6))),
    }
}

fn parse_tag(av: &[String]) -> String {
    if av.len() >= 2 {
        av[1].chars().take(79).collect()
    } else {
        String::new()
    }
}

impl Field {
    /// `ArLoadFldFromString`.  External files (non-packed) are not supported
    /// because the screensaver only uses embedded data.
    pub fn load_from_lines(lines: &[String]) -> Option<Field> {
        Self::parse(lines, &mut Loader::Pack(PackGroup { lst: Vec::new() }))
    }

    /// `BiLoadFld` (`impulse/src/ifield.c`): the standalone app's loader.
    /// Referenced files are looked up relative to the field file's
    /// directory in `vfs`.  There is no `PCK` support in this loader.
    pub fn load_file(vfs: &Vfs, fn_org: &str) -> Option<Field> {
        let fn_ = constrain_file_name(fn_org);
        let lines = vfs.lines(&fn_)?;
        let (pth, _) = separate_path_file(&fn_);
        Self::parse(&lines, &mut Loader::Files { vfs, pth })
    }

    fn parse(lines: &[String], loader: &mut Loader) -> Option<Field> {
        let mut src = LineSource::new(lines);
        let mut fld = Field {
            sky: Color::rgb(32, 180, 180),
            gnd: Color::rgb(32, 128, 32),
            srf: Vec::new(),
            ter: Vec::new(),
            pc2: Vec::new(),
            rgn: Vec::new(),
            plt: Vec::new(),
            fld: Vec::new(),
        };
        let first = src.get()?;
        if !first.starts_with("FIELD") {
            return None;
        }
        // impulse/src/ifield.c's command table has no PCK.
        let top: &[&str] = if matches!(loader, Loader::Pack(_)) {
            TOP_CMD
        } else {
            &TOP_CMD[..10]
        };
        while let Some(str_) = src.get() {
            let av = arguments(&str_);
            if av.is_empty() {
                continue;
            }
            let Some(cmd) = command_number(&av[0], top) else {
                continue;
            };
            match cmd {
                1 | 9 => {
                    let (fn_, pos, lod) = read_pc2_block(&mut src)?;
                    let list = if cmd == 1 { &fld.pc2 } else { &fld.plt };
                    let pc2 = match list.iter().find(|e| e.fn_ == fn_) {
                        Some(e) => e.pc2.clone(),
                        None => loader.pc2(&fn_)?,
                    };
                    let e = FldPc2 {
                        pos,
                        pc2,
                        fn_,
                        lod_dist: lod,
                    };
                    if cmd == 1 {
                        fld.pc2.push(e);
                    } else {
                        fld.plt.push(e);
                    }
                }
                2 => {
                    let b = read_obj_block(&mut src)?;
                    let srf = match fld.srf.iter().find(|e| e.fn_ == b.fn_) {
                        Some(e) => e.srf.clone(),
                        None => loader.srf(&b.fn_)?,
                    };
                    fld.srf.push(FldSrf {
                        pos: b.pos,
                        srf,
                        fn_: b.fn_,
                        id: b.id,
                        tag: b.tag,
                        lod_dist: b.lod,
                    });
                }
                3 => {
                    let b = read_obj_block(&mut src)?;
                    let ter = match fld.ter.iter().find(|e| e.fn_ == b.fn_) {
                        Some(e) => e.ter.clone(),
                        None => loader.ter(&b.fn_)?,
                    };
                    fld.ter.push(FldTer {
                        pos: b.pos,
                        ter,
                        fn_: b.fn_,
                        id: b.id,
                        tag: b.tag,
                        lod_dist: b.lod,
                    });
                }
                4 => fld.rgn.push(read_rgn(&mut src)?),
                5 => {
                    let b = read_obj_block(&mut src)?;
                    let sub = match fld.fld.iter().find(|e| e.fn_ == b.fn_) {
                        Some(e) => e.fld.clone(),
                        None => Rc::new(loader.fld(&b.fn_)?),
                    };
                    fld.fld.push(FldFld {
                        pos: b.pos,
                        fld: sub,
                        fn_: b.fn_,
                        lod_dist: b.lod,
                    });
                }
                6 => fld.gnd = Color::rgb(atoi(arg(&av, 1)), atoi(arg(&av, 2)), atoi(arg(&av, 3))),
                7 => fld.sky = Color::rgb(atoi(arg(&av, 1)), atoi(arg(&av, 2)), atoi(arg(&av, 3))),
                8 => return Some(fld),
                10 => {
                    // ArInsertPackedObject(av[1],atoi(av[2]))
                    let nl = atoi(arg(&av, 2)).max(0) as usize;
                    let mut pl = Vec::with_capacity(nl);
                    for _ in 0..nl {
                        pl.push(src.get_n(128).unwrap_or_default());
                    }
                    if let Loader::Pack(grp) = loader {
                        grp.lst.push(Packed {
                            fn_: arg(&av, 1).to_string(),
                            lines: pl,
                            srf: None,
                            pc2: None,
                            ter: None,
                        });
                    }
                }
                _ => {}
            }
        }
        Some(fld)
    }

    /// `BiGetFldGroundSky`
    pub fn ground_sky(&self) -> (Color, Color) {
        (self.gnd, self.sky)
    }
}

fn load_srf_from_pack(grp: &mut PackGroup, name: &str) -> Option<Rc<Srf>> {
    let p = grp.find(name)?;
    if let Some(s) = &p.srf {
        return Some(s.clone());
    }
    let s = Rc::new(Srf::load_from_lines(&p.lines)?);
    p.srf = Some(s.clone());
    Some(s)
}

fn load_pc2_from_pack(grp: &mut PackGroup, name: &str) -> Option<Rc<Pc2>> {
    let p = grp.find(name)?;
    if let Some(s) = &p.pc2 {
        return Some(s.clone());
    }
    let s = Rc::new(Pc2::load_from_lines(&p.lines)?);
    p.pc2 = Some(s.clone());
    Some(s)
}

fn load_ter_from_pack(grp: &mut PackGroup, name: &str) -> Option<Rc<Ter>> {
    let p = grp.find(name)?;
    if let Some(s) = &p.ter {
        return Some(s.clone());
    }
    let s = Rc::new(Ter::load_from_lines(&p.lines)?);
    p.ter = Some(s.clone());
    Some(s)
}

/// `ArReadPc2` (PC2 and PLT entries)
fn read_pc2_block(src: &mut LineSource) -> Option<(String, PosAtt, f64)> {
    let mut fn_ = String::new();
    let mut pos = PosAtt::default();
    let mut lod = 10000000.0;
    while let Some(s) = src.get() {
        let av = arguments(&s);
        if av.is_empty() {
            continue;
        }
        match command_number(&av[0], FIL_CMD) {
            Some(0) => fn_ = arg(&av, 1).to_string(),
            Some(1) => pos = parse_pos(&av),
            Some(4) => return Some((fn_, pos, lod)),
            Some(5) => lod = atof(arg(&av, 1)),
            _ => {}
        }
    }
    None
}

struct ObjBlock {
    fn_: String,
    pos: PosAtt,
    id: i32,
    tag: String,
    lod: f64,
}

/// `ArReadSrf` / `ArReadTer`
fn read_obj_block(src: &mut LineSource) -> Option<ObjBlock> {
    let mut b = ObjBlock {
        fn_: String::new(),
        pos: PosAtt::default(),
        id: 0,
        tag: String::new(),
        lod: 10000000.0,
    };
    while let Some(s) = src.get() {
        let av = arguments(&s);
        if av.is_empty() {
            continue;
        }
        match command_number(&av[0], FIL_CMD) {
            Some(0) => b.fn_ = arg(&av, 1).to_string(),
            Some(1) => b.pos = parse_pos(&av),
            Some(2) => b.id = atoi(arg(&av, 1)),
            Some(3) => b.tag = parse_tag(&av),
            Some(4) => return Some(b),
            Some(5) => b.lod = atof(arg(&av, 1)),
            _ => {}
        }
    }
    None
}

/// `ArReadRgn`
fn read_rgn(src: &mut LineSource) -> Option<FldRgn> {
    let mut r = FldRgn {
        pos: PosAtt::default(),
        min: Point2::default(),
        max: Point2::default(),
        id: 0,
        tag: String::new(),
    };
    while let Some(s) = src.get() {
        let av = arguments(&s);
        if av.is_empty() {
            continue;
        }
        match command_number(&av[0], RGN_CMD) {
            Some(0) => {
                r.min = Point2::new(atof(arg(&av, 1)), atof(arg(&av, 2)));
                r.max = Point2::new(atof(arg(&av, 3)), atof(arg(&av, 4)));
            }
            Some(1) => r.pos = parse_pos(&av),
            Some(2) => r.id = atoi(arg(&av, 1)),
            Some(3) => r.tag = parse_tag(&av),
            Some(4) => return Some(r),
            _ => {}
        }
    }
    None
}

impl Gfx {
    /// `BiCheckLod`
    fn check_lod(&self, pos: &PosAtt, lod_dist: f64) -> bool {
        let d = sub(&pos.p, &self.eye_axs.p);
        !(lod_dist * lod_dist < d.x * d.x + d.y * d.y + d.z * d.z)
    }

    /// `BiOvwFld`: PC2 pictures laid flat on the ground, drawn immediately.
    pub fn ovw_fld(&mut self, fld: &Field, pos: &PosAtt) {
        let axs = make_axis(pos);
        for e in &fld.pc2 {
            let mut obj = e.pos;
            obj.a = pitch_up(&obj.a, -16384, 0);
            let obj = conv_pos_l2g(&obj, &axs);
            if self.check_lod(&obj, e.lod_dist) {
                self.ovw_pc2(&e.pc2, &obj);
            }
        }
        for e in &fld.fld {
            let obj = conv_pos_l2g(&e.pos, &axs);
            if self.check_lod(&obj, e.lod_dist) {
                self.ovw_fld(&e.fld, &obj);
            }
        }
    }

    /// `BiInsFld`: SRF objects, terrain and PLT pictures go into the sorted
    /// buffer.
    pub fn ins_fld(&mut self, fld: &Field, pos: &PosAtt) {
        let axs = make_axis(pos);
        for e in &fld.srf {
            let obj = conv_pos_l2g(&e.pos, &axs);
            if self.check_lod(&obj, e.lod_dist) {
                self.ins_srf(&e.srf, &obj);
            }
        }
        for e in &fld.ter {
            let obj = conv_pos_l2g(&e.pos, &axs);
            if self.check_lod(&obj, e.lod_dist) {
                self.ins_ter(&e.ter, &obj);
            }
        }
        for e in &fld.plt {
            let obj = conv_pos_l2g(&e.pos, &axs);
            if self.check_lod(&obj, e.lod_dist) {
                self.ins_pc2(&e.pc2, &obj);
            }
        }
        for e in &fld.fld {
            let obj = conv_pos_l2g(&e.pos, &axs);
            if self.check_lod(&obj, e.lod_dist) {
                self.ins_fld(&e.fld, &obj);
            }
        }
    }
}
