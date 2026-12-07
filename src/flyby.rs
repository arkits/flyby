//! The screensaver program itself: `flyby2_s/flyby2_s.c`.
//!
//! The C program is a set of nested blocking loops (`FlyByMain` ->
//! `FlyByShow` -> `FlyByStraight`/... -> `FlyByAhead`/`FlyByPitch`/...), each
//! iteration of the innermost loop drawing exactly one frame.  Browsers and
//! window event loops need control back after every frame, so the same
//! sequence is expressed here as a state machine whose [`FlyBy::frame`] runs
//! precisely one innermost-loop iteration (plus any non-drawing work that the
//! C code performs between two `DrawScreen` calls).

use std::rc::Rc;

use crate::assets;
use crate::aurora::smoke::*;
use crate::impulse::calc::pitch_up;
use crate::impulse::calc::vector_to_head_pitch;
use crate::impulse::field::Field;
use crate::impulse::gfx::Gfx;
use crate::impulse::srf::Srf;
use crate::impulse::types::*;
use crate::rng::MsvcRand;

/// Source of `clock()` in milliseconds (`CLOCKS_PER_SEC` is 1000 with MSVC).
pub trait Clock {
    fn clock_ms(&mut self) -> i64;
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
            obj: PosAtt::default(),
            eye: PosAtt::default(),
            aircraft: 0,
            maneuver: 0,
            step_idx: 0,
            active: None,
            in_show: false,
            layout: crate::impulse::raster::Layout::WIN32,
            frames: 0,
        }
    }

    pub fn aircraft_count(&self) -> usize {
        self.air.len()
    }

    pub fn current_aircraft(&self) -> usize {
        self.aircraft
    }

    pub fn current_maneuver(&self) -> usize {
        self.maneuver
    }

    /// Select the scratch-memory struct layout (validation against the
    /// 64-bit reference build only; the default is the Win32 layout).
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
        self.gfx = g;
    }

    /// `PassedTime()` of `flyby2_s.c` (no 0.02 s minimum, unlike `FLYBY.C`).
    fn passed_time(&mut self, clock: &mut dyn Clock) -> f64 {
        let current = clock.clock_ms();
        let pass = (current - self.last_clock) as f64 / 1000.0;
        self.last_clock = current;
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
        if self.air.is_empty() {
            // "No Aircraft is specified." – FlyByMain returns immediately.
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

        self.draw_screen();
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

    /// `DrawScreen` (keyboard handling omitted: in the screensaver build
    /// `BiUpdateDevice` runs on the worker thread, which owns no window, so
    /// `BiInkey` never returns a key and the help text never appears).
    fn draw_screen(&mut self) {
        let g = &mut self.gfx;
        let mut prj = g.std_projection();
        prj.magx *= 2.0;
        prj.magy *= 2.0;
        g.set_projection(&prj);

        let vec = sub(&self.obj.p, &self.eye.p);
        vector_to_head_pitch(&mut self.eye.a, &vec);

        let mut light = self.eye.p;
        light.y += 1000.0;
        g.set_light_position(&light);

        g.clear_screen();
        g.start_buffer(&self.eye);

        if let Some(fld) = &self.fld {
            let (grd, sky) = fld.ground_sky();
            g.draw_ground_sky(&grd, &sky);
            g.ovw_fld(fld, &BI_ORG_PA);
        }

        let mut x: i32 = -20000;
        while x <= 20000 {
            let p1 = Point::new(x as f64, 0.0, -20000.0);
            let p2 = Point::new(x as f64, 0.0, 20000.0);
            g.ovw_line(&p1, &p2, &BI_BLUE);
            let p1 = Point::new(-20000.0, 0.0, x as f64);
            let p2 = Point::new(20000.0, 0.0, x as f64);
            g.ovw_line(&p1, &p2, &BI_BLUE);
            x += 1000;
        }

        if let Some(fld) = &self.fld {
            g.ins_fld(fld, &BI_ORG_PA);
        }

        let mdl = self.air[self.aircraft].clone();
        g.ins_srf(&mdl, &self.obj);

        g.ins_smoke(&self.smoke_class, &self.smoke_inst, self.current_time, &self.eye);
        g.ins_smoke(&self.vapor_class, &self.vapor_inst, self.current_time, &self.eye);

        g.flush_buffer();
        // BiSwapBuffers: the caller presents `gfx.r.fb`.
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
