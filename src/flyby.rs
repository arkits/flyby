//! The two FLYBY2 programs: the screensaver (`flyby2_s/flyby2_s.c`) and the
//! standalone window app (`flyby2/FLYBY.C`).  They share everything except
//! data loading, `PassedTime`, keyboard handling and the smoke code.
//!
//! The C program is a set of nested blocking loops (`FlyByMain` ->
//! `FlyByShow` -> `FlyByStraight`/... -> `FlyByAhead`/`FlyByPitch`/...), each
//! iteration of the innermost loop drawing exactly one frame.  Browsers and
//! window event loops need control back after every frame, so the same
//! sequence is expressed here as a state machine whose [`FlyBy::frame`] runs
//! precisely one innermost-loop iteration (plus any non-drawing work that the
//! C code performs between two `DrawScreen` calls).

use std::collections::VecDeque;
use std::rc::Rc;

use crate::assets;
use crate::aurora::smoke::*;
use crate::impulse::calc::pitch_up;
use crate::impulse::calc::vector_to_head_pitch;
use crate::impulse::field::Field;
use crate::impulse::gfx::Gfx;
use crate::impulse::raster::Backend;
use crate::impulse::srf::Srf;
use crate::impulse::text::{arguments, atof, command_number, LineSource};
use crate::impulse::types::*;
use crate::rng::MsvcRand;
use crate::vfs::Vfs;

/// Which original program is being run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    /// `flyby2_s.scr`
    ScreenSaver,
    /// `FLYBY2.exe` (software DIB build)
    Standalone,
}

/// Blue Impulse key codes (`BIKEY_*`) used by `FLYBY.C`.
pub const BIKEY_NULL: i32 = 0;
pub const BIKEY_T: i32 = 42;
pub const BIKEY_X: i32 = 46;

/// `BiDeviceInitialize` (`win32dib/iwinapi.c`): `BiDeviceMatchKey(kc,vk)`
/// pairs in call order; a later pair for the same virtual key wins.
const KEY_MATCH: &[(i32, u8)] = &[
    (1, 0x23),
    (2, 0),
    (3, 0x70),
    (4, 0x71),
    (5, 0x72),
    (6, 0x73),
    (7, 0x74),
    (8, 0x75),
    (9, 0x76),
    (10, 0x77),
    (11, 0x78),
    (12, 0x79),
    (13, b'0'),
    (14, b'1'),
    (15, b'2'),
    (16, b'3'),
    (17, b'4'),
    (18, b'5'),
    (19, b'6'),
    (20, b'7'),
    (21, b'8'),
    (22, b'9'),
    (23, b'A'),
    (24, b'B'),
    (25, b'C'),
    (26, b'D'),
    (27, b'E'),
    (28, b'F'),
    (29, b'G'),
    (30, b'H'),
    (31, b'I'),
    (32, b'J'),
    (33, b'K'),
    (34, b'L'),
    (35, b'M'),
    (36, b'N'),
    (37, b'O'),
    (38, b'P'),
    (39, b'Q'),
    (40, b'R'),
    (41, b'S'),
    (42, b'T'),
    (43, b'U'),
    (44, b'V'),
    (45, b'W'),
    (46, b'X'),
    (47, b'Y'),
    (48, b'Z'),
    (49, 0x20),
    (50, 0x1B),
    (51, 0x09),
    (52, 0x11),
    (53, 0x10),
    (54, 0),
    (55, 0x08),
    (56, 0x0D),
    (57, 0x24),
    (58, 0x2E),
    (59, 0x26),
    (60, 0x28),
    (61, 0x25),
    (62, 0x27),
    (63, 0x60),
    (64, 0x61),
    (65, 0x62),
    (66, 0x63),
    (67, 0x64),
    (68, 0x65),
    (69, 0x66),
    (70, 0x67),
    (71, 0x68),
    (72, 0x69),
    (73, 0x6A),
    (74, 0x6F),
    (75, 0x6B),
    (76, 0x6D),
    (77, b'='),
    (78, 0x6E),
    (79, 0x2D),
    (80, 0x23),
    (81, 0x21),
    (82, 0x22),
    (83, 0),
    (84, 0),
    (85, 0),
    (86, 0),
    (87, 0),
    (88, 0),
];

/// `VkToKc[vk]`
pub fn vk_to_kc(vk: u32) -> i32 {
    let mut kc = 0;
    for &(k, v) in KEY_MATCH {
        if v as u32 == vk {
            kc = k;
        }
    }
    kc
}

/// Source of `clock()` in milliseconds (`CLOCKS_PER_SEC` is 1000 with MSVC).
pub trait Clock {
    fn clock_ms(&mut self) -> i64;

    /// Milliseconds with a fractional part, for the engine's high-resolution
    /// clock option.  Defaults to [`Clock::clock_ms`].
    fn clock_ms_f64(&mut self) -> f64 {
        self.clock_ms() as f64
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Ahead(f64),
    Pitch(i32, i32),
    Bank(i32, i32),
    Turn(i32, i32),
}

use Step::*;

const STRAIGHT: &[Step] = &[Ahead(1000.0)];
const ROLL: &[Step] = &[Ahead(300.0), Bank(65536, 1), Ahead(300.0)];
const LOOP: &[Step] = &[Ahead(500.0), Pitch(65536, 1), Ahead(500.0)];
const CLIMB: &[Step] = &[Ahead(450.0), Pitch(12800, 1), Ahead(500.0)];
const EIGHT: &[Step] = &[
    Ahead(400.0),
    Pitch(0x4000, 1),
    Ahead(50.0),
    Pitch(0x6000, 1),
    Bank(0x18000, 1),
    Pitch(0x6000, 1),
    Ahead(50.0),
    Pitch(0x6000, 1),
    Bank(0x18000, 1),
    Pitch(0x2000, 1),
    Ahead(400.0),
];
const FLY360: &[Step] = &[
    Ahead(450.0),
    Bank(12800, 1),
    Turn(65536, 1),
    Bank(12800, -1),
    Ahead(500.0),
];

/// `acro=rand()%6` selects one of these (FlyByStraight, FlyByRoll, FlyByLoop,
/// FlyByClimb, FlyByEight, FlyBy360).
const MANEUVERS: [&[Step]; 6] = [STRAIGHT, ROLL, LOOP, CLIMB, EIGHT, FLY360];
pub const MANEUVER_NAMES: [&str; 6] = ["Straight", "Roll", "Loop", "Climb", "Eight", "360"];

/// The in-progress innermost loop with its live counter (`dist` or `ctr`).
#[derive(Clone, Copy, Debug)]
struct Active {
    step: Step,
}

pub struct FlyBy {
    pub program: Program,
    pub gfx: Gfx,
    rng: MsvcRand,
    fld: Option<Field>,
    air: Vec<Rc<Srf>>,
    altitude: f64,

    smoke_class: SmokeClass,
    vapor_class: SmokeClass,
    smoke_inst: SmokeInst,
    vapor_inst: SmokeInst,

    current_time: f64,
    time_scale: f64,
    /// `static long last` in `PassedTime`
    last_clock: i64,
    /// Engine option: the screensaver's `PassedTime` reads a fractional
    /// millisecond clock instead of `clock()`'s whole milliseconds.
    pub hires_clock: bool,
    last_clock_f: f64,

    obj: PosAtt,
    eye: PosAtt,
    aircraft: usize,
    maneuver: usize,
    step_idx: usize,
    active: Option<Active>,
    in_show: bool,
    layout: crate::impulse::raster::Layout,
    /// Frames drawn since start (diagnostics only).
    pub frames: u64,

    /* standalone app only */
    /// `keyBuf` of `iwinapi.c` (already converted to key codes).
    key_buf: VecDeque<i32>,
    help_count: i32,
    quit_flag: bool,
    exited: bool,
    /// `SkPrintf` / `HtMessageBox` messages not yet shown by the host.
    messages: Vec<String>,
    /// What `HtSaveFileDialog("TIFF FILE NAME",...)` returns when T is
    /// pressed: `None` is Cancel.  Set by the host.
    pub save_dialog_answer: Option<String>,
    /// TIFF files written by `BiRenderClose`, not yet collected.
    rendered: Vec<(String, Vec<u8>)>,
    /// Engine toggles for what `DrawScreen` draws (all on = the original).
    pub draw: DrawFlags,
    /// Engine option: run the software rasteriser in `DrawScreen`.  Off
    /// when the GPU back end draws the scene; the simulation, the eye
    /// orientation, keys and the T key's TIFF render are unaffected.
    pub draw_raster: bool,
    /// The aircraft pose as of the last `DrawScreen` (the simulation moves
    /// it on right after drawing).
    drawn_obj: PosAtt,
    /// Engine camera: draw from this eye instead of the original's (which
    /// is still computed, so switching back is seamless).
    pub eye_override: Option<PosAtt>,
    /// Engine camera: `tan(horizontal fov / 2)` instead of the original's.
    pub fov_tan: Option<f64>,
    /// Engine camera: inside the aircraft, so do not draw it.
    pub hide_aircraft: bool,
}

/// Borrowed simulation state for the GPU scene builder.
pub struct SceneParts<'a> {
    pub field: Option<&'a Field>,
    /// Each aircraft model and its pose.
    pub aircraft: Vec<(&'a Srf, PosAtt)>,
    pub eye: PosAtt,
    /// `tan(horizontal fov / 2)`; None = the original projection.
    pub fov_tan: Option<f64>,
    /// Smoke and vapour trails (`true` = vapour).
    pub smokes: Vec<(&'a SmokeClass, &'a SmokeInst, bool)>,
    pub time: f64,
    pub draw: DrawFlags,
    /// What the lens focuses on.
    pub focus: Point,
}

/// What [`FlyBy::frame`] draws.  These are engine options, not part of
/// either original program; the default (everything on) is the original
/// `DrawScreen`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawFlags {
    /// Ground and sky (`BiDrawGroundSky`).
    pub sky: bool,
    /// The field: runway, buildings, terrain.
    pub field: bool,
    /// The blue 1000-unit ground grid.
    pub grid: bool,
    /// The aircraft model.
    pub aircraft: bool,
    /// The smoke trail.
    pub smoke: bool,
    /// The wing-tip vapour trails.
    pub vapor: bool,
}

impl Default for DrawFlags {
    fn default() -> Self {
        DrawFlags {
            sky: true,
            field: true,
            grid: true,
            aircraft: true,
            smoke: true,
            vapor: true,
        }
    }
}

/// A snapshot of the flight for HUDs and diagnostics.
#[derive(Clone, Debug)]
pub struct Telemetry {
    pub aircraft: String,
    pub maneuver: String,
    pub position: Point,
    /// Heading, pitch and bank in degrees.
    pub heading: f64,
    pub pitch: f64,
    pub bank: f64,
    /// Distance from the eye to the aircraft.
    pub range: f64,
    /// Seconds since the show started (simulation time).
    pub show_time: f64,
    pub smoke_nodes: i32,
}

impl FlyBy {
    /// `ScSvInitialize` + the setup half of `FlyByMain`.  `win_x`/`win_y` are
    /// the screensaver's `winX`/`winY`; see [`window_size_for_screen`].
    pub fn new(win_x: i32, win_y: i32, seed: u32) -> Self {
        let mut gfx = Gfx::new(win_x, win_y);
        let prj = gfx.std_projection();
        gfx.set_projection(&prj);
        gfx.set_shad_mode(true);

        let mut rng = MsvcRand::new();
        rng.srand(seed);

        // LoadEmbeddedFile()
        let fld = Field::load_from_lines(&assets::lines(assets::AIRPORT));
        let air: Vec<Rc<Srf>> = assets::AIRCRAFT
            .iter()
            .filter_map(|(_, text)| Srf::load_from_lines(&assets::lines(text)).map(Rc::new))
            .collect();
        let def_smoke_type = ARS_RIBBONSMOKE;
        let altitude = 120.0;

        // FlyByMain()
        let mut smoke_class = SmokeClass::new();
        let mut vapor_class = SmokeClass::new();
        let stp = [1, 2, 4];
        let bbx = [Point::new(200.0, 200.0, 200.0), Point::new(500.0, 500.0, 500.0)];
        smoke_class.set_bounding_box(stp, bbx);
        vapor_class.set_bounding_box(stp, bbx);
        smoke_class.set_type(def_smoke_type);
        vapor_class.set_type(ARS_TRAILSMOKE);
        smoke_class.set_life(def_smoke_type, flt(0.2), flt(30.0));
        vapor_class.set_life(ARS_TRAILSMOKE, flt(0.1), flt(1.0));
        smoke_class.set_width(def_smoke_type, flt(0.0), flt(10.0), flt(3.0));
        vapor_class.set_width(ARS_TRAILSMOKE, flt(10.0), flt(10.0), flt(0.0));
        let smoke_inst = SmokeInst::new(1000, 100);
        let vapor_inst = SmokeInst::new(100, 10);

        FlyBy {
            gfx,
            rng,
            fld,
            air,
            altitude,
            smoke_class,
            vapor_class,
            smoke_inst,
            vapor_inst,
            current_time: 0.0,
            time_scale: 1.0,
            last_clock: 0,
            hires_clock: false,
            last_clock_f: 0.0,
            obj: PosAtt::default(),
            eye: PosAtt::default(),
            aircraft: 0,
            maneuver: 0,
            step_idx: 0,
            active: None,
            in_show: false,
            layout: crate::impulse::raster::Layout::MSVC_X64,
            frames: 0,
            key_buf: VecDeque::new(),
            help_count: 0,
            quit_flag: false,
            exited: false,
            messages: Vec::new(),
            save_dialog_answer: None,
            rendered: Vec::new(),
            program: Program::ScreenSaver,
            draw: DrawFlags::default(),
            draw_raster: true,
            drawn_obj: PosAtt::default(),
            eye_override: None,
            fov_tan: None,
            hide_aircraft: false,
        }
    }

    /// `main()` of `FLYBY.C`: the standalone app reading `flyby.inf` and its
    /// data files from `vfs`.  `win_x`/`win_y` is the window's client size
    /// (`BiOpenWindow(640,480)` unless resized); `time_scale_arg` is
    /// `av[1]`; `seed` is `srand((long)time(NULL))`.
    pub fn new_standalone(win_x: i32, win_y: i32, seed: u32, time_scale_arg: Option<&str>, vfs: &Vfs) -> Self {
        let mut fb = FlyBy::new(win_x, win_y, seed);
        fb.program = Program::Standalone;
        fb.gfx.r.backend = Backend::Dib;
        fb.fld = None;
        fb.air.clear();
        if let Some(a) = time_scale_arg {
            let v = atof(a);
            fb.time_scale = if 1.0 > v { 1.0 } else { v };
        }
        match fb.load_file(vfs) {
            Ok(def_smoke_type) => fb.setup_smoke(def_smoke_type, SmokeFlavor::Flyby2),
            Err(()) => fb.exited = true,
        }
        if !fb.exited && fb.air.is_empty() {
            fb.messages.push("No Aircraft is specified.".to_string());
            fb.exited = true;
        }
        fb
    }

    /// Switch the standalone app to the OpenGL build (`FLYBY2GL.exe`), which
    /// differs only in its 2D drawing back end.
    pub fn use_opengl(&mut self) {
        self.gfx.r.backend = Backend::OpenGl;
    }

    /// `LoadFile()` of `FLYBY.C`.  Returns `DefSmokeType`.
    fn load_file(&mut self, vfs: &Vfs) -> Result<i32, ()> {
        const SCRIPT: &[&str] = &[
            "AIRCRAFT",
            "FIELD",
            "ALTITUDE",
            "SOLIDSMOKE",
            "WIRESMOKE",
            "TRAILSMOKE",
            "RIBBONSMOKE",
        ];
        const MAX_N_AIRCRAFT: usize = 64;
        let mut def_smoke_type = ARS_SOLIDSMOKE;
        let Some(lines) = vfs.lines("flyby.inf") else {
            self.messages.push("Can't Open [flyby.inf].".to_string());
            return Err(());
        };
        let mut first_warning = false;
        let mut src = LineSource::new(&lines);
        // fgets(str,128,fp)
        while let Some(line) = src.get_n(127) {
            let av = arguments(&line);
            if av.is_empty() {
                continue;
            }
            let arg1 = av.get(1).map(|s| s.as_str()).unwrap_or("");
            match command_number(&av[0], SCRIPT) {
                Some(0) => {
                    if self.air.len() >= MAX_N_AIRCRAFT {
                        if !first_warning {
                            self.messages.push("WARNING : Too Many Aircrafts.".to_string());
                            first_warning = true;
                        }
                    } else if let Some(srf) = Srf::load_file(vfs, arg1) {
                        self.air.push(Rc::new(srf));
                    } else {
                        self.messages.push(format!("Can't Open {arg1}"));
                        return Err(());
                    }
                }
                Some(1) => match Field::load_file(vfs, arg1) {
                    Some(f) => self.fld = Some(f),
                    None => self.messages.push(format!("Can't Open {arg1}\n")),
                },
                Some(2) => self.altitude = atof(arg1),
                Some(3) => def_smoke_type = ARS_SOLIDSMOKE,
                Some(4) => def_smoke_type = ARS_WIRESMOKE,
                Some(5) => def_smoke_type = ARS_TRAILSMOKE,
                Some(6) => def_smoke_type = ARS_RIBBONSMOKE,
                _ => {
                    self.messages.push(format!("Script Error = {}", av[0]));
                    return Err(());
                }
            }
        }
        Ok(def_smoke_type)
    }

    /// The smoke set-up at the top of `FlyByMain` (identical in both
    /// programs apart from `DefSmokeType` and which smoke code is linked).
    fn setup_smoke(&mut self, def_smoke_type: i32, flavor: SmokeFlavor) {
        let mut smoke_class = SmokeClass::new();
        let mut vapor_class = SmokeClass::new();
        smoke_class.flavor = flavor;
        vapor_class.flavor = flavor;
        let stp = [1, 2, 4];
        let bbx = [Point::new(200.0, 200.0, 200.0), Point::new(500.0, 500.0, 500.0)];
        smoke_class.set_bounding_box(stp, bbx);
        vapor_class.set_bounding_box(stp, bbx);
        smoke_class.set_type(def_smoke_type);
        vapor_class.set_type(ARS_TRAILSMOKE);
        smoke_class.set_life(def_smoke_type, flt(0.2), flt(30.0));
        vapor_class.set_life(ARS_TRAILSMOKE, flt(0.1), flt(1.0));
        smoke_class.set_width(def_smoke_type, flt(0.0), flt(10.0), flt(3.0));
        vapor_class.set_width(ARS_TRAILSMOKE, flt(10.0), flt(10.0), flt(0.0));
        self.smoke_class = smoke_class;
        self.vapor_class = vapor_class;
    }

    /// A `WM_KEYDOWN` for virtual key `vk` (`AddKeyToBuffer`).  Only the
    /// standalone app's window receives keys.
    pub fn key_down(&mut self, vk: u32) {
        if self.key_buf.len() >= 256 || vk >= 0x80 {
            return;
        }
        match self.program {
            Program::Standalone => self.key_buf.push_back(vk_to_kc(vk)),
            // The app: the screensaver plus the standalone app's T key (render
            // to TIFF).  Other keys are ignored.
            Program::ScreenSaver => {
                if vk_to_kc(vk) == BIKEY_T {
                    self.key_buf.push_back(BIKEY_T);
                }
            }
        }
    }

    /// Smoke style, as `FLYBY.INF`'s `RIBBONSMOKE`/`SOLIDSMOKE`/`WIRESMOKE`/
    /// `TRAILSMOKE` selects it in the standalone app (`ARS_*SMOKE`).
    pub fn set_smoke_type(&mut self, ty: i32) {
        self.setup_smoke(ty, self.smoke_class.flavor);
    }

    /// The standalone app's time-scale argument: `max(1, x)`.
    pub fn set_time_scale(&mut self, x: f64) {
        self.time_scale = if 1.0 > x { 1.0 } else { x };
    }

    /// True once the program has ended (X key, or a start-up error).
    pub fn exited(&self) -> bool {
        self.exited
    }

    /// TIFF renders (file name, contents) produced by the T key.
    pub fn take_rendered(&mut self) -> Vec<(String, Vec<u8>)> {
        std::mem::take(&mut self.rendered)
    }

    /// Messages the original would show with `HtMessageBox`.
    pub fn take_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.messages)
    }

    pub fn aircraft_count(&self) -> usize {
        self.air.len()
    }

    pub fn current_aircraft(&self) -> usize {
        self.aircraft
    }

    /// Replace aircraft model `i` (the engine's imported models; the
    /// original never changes its models).
    pub fn set_model(&mut self, i: usize, m: Rc<Srf>) {
        if let Some(s) = self.air.get_mut(i) {
            *s = m;
        }
    }

    pub fn current_maneuver(&self) -> usize {
        self.maneuver
    }

    /// What the GPU scene builder needs (`None` before the first show).
    pub fn scene_parts(&self) -> Option<SceneParts<'_>> {
        let aircraft = self.air.get(self.aircraft)?;
        if !self.in_show {
            return None;
        }
        let aircraft = if self.hide_aircraft {
            Vec::new()
        } else {
            vec![(&**aircraft, self.drawn_obj)]
        };
        Some(SceneParts {
            field: self.fld.as_ref(),
            aircraft,
            eye: self.eye_override.unwrap_or(self.eye),
            fov_tan: self.fov_tan,
            smokes: vec![
                (&self.smoke_class, &self.smoke_inst, false),
                (&self.vapor_class, &self.vapor_inst, true),
            ],
            time: self.current_time,
            draw: self.draw,
            focus: self.drawn_obj.p,
        })
    }

    /// The aircraft pose the next `frame` draws, and its model (engine
    /// cameras; `None` before the first show).
    pub fn pose(&self) -> Option<(PosAtt, &Srf)> {
        if !self.in_show {
            return None;
        }
        self.air.get(self.aircraft).map(|m| (self.obj, &**m))
    }

    /// The aircraft pose last drawn (engine cameras).
    pub fn drawn_pose(&self) -> Option<(PosAtt, &Srf)> {
        if !self.in_show {
            return None;
        }
        self.air.get(self.aircraft).map(|m| (self.drawn_obj, &**m))
    }

    /// The original's eye (the tower camera).
    pub fn eye(&self) -> PosAtt {
        self.eye
    }

    /// The loaded aircraft models (`assets::AIRCRAFT` order) and the field.
    pub fn models(&self) -> (&[Rc<Srf>], Option<&Field>) {
        (&self.air, self.fld.as_ref())
    }

    /// The smoke and vapour styles (shared by every trail).
    pub fn smoke_classes(&self) -> (&SmokeClass, &SmokeClass) {
        (&self.smoke_class, &self.vapor_class)
    }

    /// Draw an engine scene with the original renderer (the simulator's
    /// world in the software back end): the field, `objects` (model index
    /// and pose) and trails (`true` = vapour), seen from `eye` with
    /// `tan(horizontal fov / 2)` = `fov_tan`.
    pub fn draw_external(
        &mut self,
        eye: &PosAtt,
        fov_tan: f64,
        objects: &[(usize, PosAtt)],
        trails: &[(&SmokeInst, bool)],
        time: f64,
    ) {
        let g = &mut self.gfx;
        let mut prj = g.std_projection();
        prj.magx = (prj.lx as f64 / 2.0) / fov_tan;
        prj.magy = prj.magx;
        prj.farz = 40000.0;
        g.set_projection(&prj);
        let mut light = eye.p;
        light.y += 1000.0;
        g.set_light_position(&light);
        g.clear_screen();
        g.start_buffer(eye);
        let draw = self.draw;
        if let Some(fld) = &self.fld {
            let (grd, sky) = fld.ground_sky();
            if draw.sky {
                g.draw_ground_sky(&grd, &sky);
            }
            if draw.field {
                g.ovw_fld(fld, &BI_ORG_PA);
            }
        }
        let mut x: i32 = -20000;
        while draw.grid && x <= 20000 {
            let p1 = Point::new(x as f64, 0.0, -20000.0);
            let p2 = Point::new(x as f64, 0.0, 20000.0);
            g.ovw_line(&p1, &p2, &BI_BLUE);
            let p1 = Point::new(-20000.0, 0.0, x as f64);
            let p2 = Point::new(20000.0, 0.0, x as f64);
            g.ovw_line(&p1, &p2, &BI_BLUE);
            x += 1000;
        }
        if let Some(fld) = &self.fld {
            if draw.field {
                g.ins_fld(fld, &BI_ORG_PA);
            }
        }
        if draw.aircraft {
            for (m, pa) in objects {
                if let Some(mdl) = self.air.get(*m) {
                    g.ins_srf(mdl, pa);
                }
            }
        }
        for (inst, vapor) in trails {
            if (*vapor && draw.vapor) || (!*vapor && draw.smoke) {
                let cla = if *vapor { &self.vapor_class } else { &self.smoke_class };
                g.ins_smoke(cla, inst, time, eye);
            }
        }
        g.flush_buffer();
    }

    /// Smoke style currently in use (`ARS_*SMOKE`).
    pub fn smoke_type(&self) -> i32 {
        self.smoke_class.sw
    }

    /// Abandon the current show; the next [`FlyBy::frame`] starts a new one
    /// (engine addition).
    pub fn skip_show(&mut self) {
        if let Some(Active { step }) = self.active {
            self.end_step(step);
        }
        self.step_idx = MANEUVERS[self.maneuver].len();
    }

    /// Where the aircraft is and what it is doing (engine addition).
    pub fn telemetry(&self) -> Telemetry {
        let deg = |a: i32| a as f64 * 360.0 / 65536.0;
        let wrap = |d: f64| {
            let d = d % 360.0;
            if d < 0.0 {
                d + 360.0
            } else {
                d
            }
        };
        let signed = |d: f64| {
            let d = wrap(d);
            if d > 180.0 {
                d - 360.0
            } else {
                d
            }
        };
        let name = match self.program {
            Program::ScreenSaver => crate::assets::AIRCRAFT
                .get(self.aircraft)
                .map(|(n, _)| n.to_string())
                .unwrap_or_default(),
            Program::Standalone => format!("#{}", self.aircraft + 1),
        };
        let v = sub(&self.obj.p, &self.eye.p);
        Telemetry {
            aircraft: name,
            maneuver: MANEUVER_NAMES.get(self.maneuver).copied().unwrap_or("").to_string(),
            position: self.obj.p,
            heading: wrap(-deg(self.obj.a.h)),
            pitch: signed(deg(self.obj.a.p)),
            bank: signed(deg(self.obj.a.b)),
            range: libm::sqrt(v.x * v.x + v.y * v.y + v.z * v.z),
            show_time: self.current_time,
            smoke_nodes: self.smoke_inst.n_pth,
        }
    }

    /// Select the scratch-memory struct layout (default: x64 MSVC, the
    /// layout of the shipped screensaver).
    pub fn set_layout(&mut self, lay: crate::impulse::raster::Layout) {
        self.layout = lay;
        self.gfx.r.tmp.lay = lay;
    }

    /// Recreate the drawing surface for a new window size (the screensaver
    /// never resizes; this is the browser/desktop adaptation).
    pub fn resize(&mut self, win_x: i32, win_y: i32) {
        let mut g = Gfx::new(win_x, win_y);
        let prj = g.std_projection();
        g.set_projection(&prj);
        g.set_shad_mode(true);
        g.r.tmp.lay = self.layout;
        g.r.backend = self.gfx.r.backend;
        g.r.truecolor = self.gfx.r.truecolor;
        std::mem::swap(&mut g.render, &mut self.gfx.render);
        g.rend_link = self.gfx.rend_link;
        self.gfx = g;
    }

    /// `PassedTime()`.  The screensaver reads the clock once; `FLYBY.C`
    /// busy-waits until at least 0.02 s have passed.
    fn passed_time(&mut self, clock: &mut dyn Clock) -> f64 {
        if self.hires_clock && self.program == Program::ScreenSaver {
            let current = clock.clock_ms_f64();
            let pass = (current - self.last_clock_f) / 1000.0;
            self.last_clock_f = current;
            self.last_clock = current.floor() as i64;
            return pass * self.time_scale;
        }
        let (current, pass) = match self.program {
            Program::ScreenSaver => {
                let current = clock.clock_ms();
                (current, (current - self.last_clock) as f64 / 1000.0)
            }
            Program::Standalone => {
                let mut current = self.last_clock;
                let mut pass = 0.0;
                while pass < 0.02 {
                    current = clock.clock_ms();
                    pass = (current - self.last_clock) as f64 / 1000.0;
                }
                (current, pass)
            }
        };
        self.last_clock = current;
        self.last_clock_f = current as f64;
        pass * self.time_scale
    }

    /// The body of `FlyByMain`'s `while(QuitFlag==BI_OFF)` loop, followed by
    /// `FlyByShow` up to the maneuver's leading `PassedTime()`.
    fn start_show(&mut self, clock: &mut dyn Clock) {
        let distance = (self.rng.rand() % 150 + 50) as f64;
        self.aircraft = (self.rng.rand() % self.air.len() as i32) as usize;

        let dir = self.rng.rand() % 0x10000;
        self.obj.p.x = -500.0 * bi_sin(dir as f64);
        self.obj.p.y = self.altitude;
        self.obj.p.z = 500.0 * bi_cos(dir as f64);
        self.obj.a.h = dir + 0x8000;
        self.obj.a.p = 0;
        self.obj.a.b = 0;

        let dir = self.rng.rand() % 0x10000;
        self.eye.p.x = -distance * bi_sin(dir as f64);
        self.eye.p.y = self.altitude + (self.rng.rand() % 50) as f64 - 25.0;
        self.eye.p.z = distance * bi_cos(dir as f64);
        self.eye.a.b = 0;

        // FlyByShow
        self.current_time = 0.0;
        self.smoke_inst.clear();
        self.vapor_inst.clear();
        self.maneuver = (self.rng.rand() % 6) as usize;

        // FlyByStraight/... all start with PassedTime();
        self.passed_time(clock);
        self.step_idx = 0;
    }

    /// Enter step `step_idx` (the code before its `while`).
    fn begin_step(&mut self) {
        let step = MANEUVERS[self.maneuver][self.step_idx];
        match step {
            Ahead(_) => {}
            Pitch(..) | Turn(..) => {
                self.smoke_inst.begin_append();
                self.vapor_inst.begin_append();
            }
            Bank(..) => self.vapor_inst.begin_append(),
        }
        self.active = Some(Active { step });
    }

    /// Leave the current step (the code after its `while`).
    fn end_step(&mut self, step: Step) {
        match step {
            Ahead(_) => {}
            Pitch(..) | Turn(..) => {
                self.smoke_inst.end_append();
                self.vapor_inst.end_append();
            }
            Bank(..) => self.vapor_inst.end_append(),
        }
        self.active = None;
        self.step_idx += 1;
    }

    /// Runs exactly one `DrawScreen` and the simulation update that follows
    /// it in the C loop.  The frame is left in `self.gfx.r.fb`.
    pub fn frame(&mut self, clock: &mut dyn Clock) {
        if self.air.is_empty() || self.exited {
            // "No Aircraft is specified." – FlyByMain returns immediately.
            return;
        }
        if self.quit_flag {
            // Every loop checks QuitFlag first, so nothing more is drawn;
            // FlyByMain returns and main() closes the window.
            self.exited = true;
            return;
        }
        // Advance through any finished loops / shows until one is ready to
        // run another iteration.
        loop {
            match self.active {
                None => {
                    if !self.in_show || self.step_idx >= MANEUVERS[self.maneuver].len() {
                        self.start_show(clock);
                        self.in_show = true;
                    }
                    self.begin_step();
                }
                Some(Active { step }) => {
                    let running = match step {
                        Ahead(dist) => dist > 0.0,
                        Pitch(ctr, _) | Bank(ctr, _) | Turn(ctr, _) => ctr > 0,
                    };
                    if running {
                        break;
                    }
                    self.end_step(step);
                }
            }
        }

        let step = self.active.unwrap().step;
        if let Turn(..) = step {
            self.smoke_inst.append(&self.obj, self.current_time);
            self.vapor_inst.append(&self.obj, self.current_time);
        }

        self.draw_screen(clock);
        self.frames += 1;

        let t = self.passed_time(clock);
        self.current_time += t;
        let vel = t * 100.0;
        proceed(&mut self.obj, vel);

        let new_step = match step {
            Ahead(dist) => Ahead(dist - vel),
            Pitch(ctr, sgn) => {
                let d = c_long(t * 8192.0);
                self.obj.a = pitch_up(&self.obj.a, sgn.wrapping_mul(d), 0);
                self.smoke_inst.append(&self.obj, self.current_time);
                self.vapor_inst.append(&self.obj, self.current_time);
                Pitch(ctr.wrapping_sub(d), sgn)
            }
            Bank(ctr, sgn) => {
                let d = c_long(t * 32768.0);
                self.obj.a.b = self.obj.a.b.wrapping_add(sgn.wrapping_mul(d));
                self.vapor_inst.append(&self.obj, self.current_time);
                Bank(ctr.wrapping_sub(d), sgn)
            }
            Turn(ctr, sgn) => {
                let d = c_long(t * 8192.0);
                self.obj.a.h = self.obj.a.h.wrapping_add(sgn.wrapping_mul(d));
                Turn(ctr.wrapping_sub(d), sgn)
            }
        };
        self.active = Some(Active { step: new_step });
    }

    /// `DrawScreen`.  In the screensaver build `BiUpdateDevice` runs on the
    /// worker thread, which owns no window, so `BiInkey` never returns a key
    /// there; the key buffer is only fed for the standalone app.
    fn draw_screen(&mut self, clock: &mut dyn Clock) {
        // BiUpdateDevice + BiInkey
        let mut rdr = false;
        match self.key_buf.pop_front().unwrap_or(BIKEY_NULL) {
            BIKEY_NULL => {}
            BIKEY_T => rdr = true,
            BIKEY_X => self.quit_flag = true,
            _ => self.help_count = 30,
        }

        let g = &mut self.gfx;
        let mut prj = g.std_projection();
        prj.magx *= 2.0;
        prj.magy *= 2.0;
        if let Some(t) = self.fov_tan {
            prj.magx = (prj.lx as f64 / 2.0) / t;
            prj.magy = prj.magx;
        }
        g.set_projection(&prj);

        let vec = sub(&self.obj.p, &self.eye.p);
        vector_to_head_pitch(&mut self.eye.a, &vec);
        let eye = self.eye_override.unwrap_or(self.eye);

        let mut light = eye.p;
        light.y += 1000.0;
        g.set_light_position(&light);

        if rdr {
            match self.save_dialog_answer.clone() {
                Some(name) => self.gfx.render_open(&name, 640, 480),
                None => rdr = false,
            }
            self.passed_time(clock);
        }
        self.drawn_obj = self.obj;
        if !self.draw_raster && !rdr {
            // The GPU back end draws the scene; nothing else in DrawScreen
            // affects the simulation.
            return;
        }
        let g = &mut self.gfx;

        g.clear_screen();
        g.start_buffer(&eye);

        let draw = self.draw;
        if let Some(fld) = &self.fld {
            let (grd, sky) = fld.ground_sky();
            if draw.sky {
                g.draw_ground_sky(&grd, &sky);
            }
            if draw.field {
                g.ovw_fld(fld, &BI_ORG_PA);
            }
        }

        let mut x: i32 = -20000;
        while draw.grid && x <= 20000 {
            let p1 = Point::new(x as f64, 0.0, -20000.0);
            let p2 = Point::new(x as f64, 0.0, 20000.0);
            g.ovw_line(&p1, &p2, &BI_BLUE);
            let p1 = Point::new(-20000.0, 0.0, x as f64);
            let p2 = Point::new(20000.0, 0.0, x as f64);
            g.ovw_line(&p1, &p2, &BI_BLUE);
            x += 1000;
        }

        if let Some(fld) = &self.fld {
            if draw.field {
                g.ins_fld(fld, &BI_ORG_PA);
            }
        }

        if draw.aircraft && !self.hide_aircraft {
            let mdl = self.air[self.aircraft].clone();
            g.ins_srf(&mdl, &self.obj);
        }

        if draw.smoke {
            g.ins_smoke(&self.smoke_class, &self.smoke_inst, self.current_time, &eye);
        }
        if draw.vapor {
            g.ins_smoke(&self.vapor_class, &self.vapor_inst, self.current_time, &eye);
        }

        g.flush_buffer();

        if self.help_count > 0 {
            g.r.draw_string_2d(&PointS::new(48, 48), "PRESS X-KEY TO EXIT", &BI_WHITE);
            self.help_count -= 1;
        }

        // BiSwapBuffers: the caller presents `gfx.r.fb`.
        if rdr {
            if let Some(out) = self.gfx.render_close() {
                self.rendered.push(out);
            }
            self.passed_time(clock);
        }
    }
}

/// `Proceed`
fn proceed(obj: &mut PosAtt, dist: f64) {
    let vec = rot_l2g(&Point::new(0.0, 0.0, dist), &obj.a);
    obj.p = add(&obj.p, &vec);
}

/// `BiOpenWindowForScreenSaver`: `sizX=right-left+1`, `sizY=bottom-top+1`
/// (one pixel larger than the client area) limited to 4096 by
/// `GetSizeLimit`.  `BiSwapBuffers` blits that buffer at (0,0), so the last
/// row and column fall outside the window.
pub fn window_size_for_screen(width: i32, height: i32) -> (i32, i32) {
    ((width + 1).min(4096), (height + 1).min(4096))
}
