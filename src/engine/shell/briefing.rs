//! The free-flight briefing: pick the aircraft, where to start, the
//! weather and the time of day before taking off.

use super::options::*;
use super::*;
use crate::engine::game::{AIRCRAFT_CHOICES, START_POSITIONS};

/// What each `sim_aircraft` choice is, for the list.
fn aircraft_label(name: &str) -> (&'static str, &'static str) {
    match name {
        "random" => ("Random", "A different aircraft every flight"),
        "A6" => ("A-6 Intruder", "Carrier attack bomber"),
        "ANGELS" => ("F/A-18 Blue Angels", "US Navy display team"),
        "AV8B" => ("AV-8B Harrier II", "Jump-jet attack aircraft"),
        "EA6B" => ("EA-6B Prowler", "Electronic warfare"),
        "F1" => ("Mitsubishi F-1", "Support fighter"),
        "F117A" => ("F-117A Nighthawk", "Stealth attack aircraft"),
        "F14SPRD" => ("F-14 Tomcat", "Wings spread"),
        "F14SWBK" => ("F-14 Tomcat", "Wings swept back"),
        "F15" => ("F-15 Eagle", "Air-superiority fighter"),
        "F16" => ("F-16 Fighting Falcon", "Multirole fighter"),
        "F18" => ("F/A-18 Hornet", "Carrier multirole fighter"),
        "F86BLUE" => ("F-86 Sabre", "Blue Impulse colours"),
        "MIG21" => ("MiG-21", "Interceptor"),
        "MIG23SPD" => ("MiG-23", "Wings spread"),
        "MIG23WBK" => ("MiG-23", "Wings swept back"),
        "MRG2000" => ("Mirage 2000", "Delta-wing fighter"),
        "SU27" => ("Su-27 Flanker", "Air-superiority fighter"),
        "T2BLUE" => ("T-2", "Blue Impulse colours"),
        "T400" => ("T-400", "Twin-jet trainer"),
        "T4BLUE" => ("T-4", "Blue Impulse colours"),
        "THUNDER" => ("F-16 Thunderbirds", "USAF display team"),
        "TU160SPD" => ("Tu-160", "Bomber, wings spread"),
        "TU160WBK" => ("Tu-160", "Bomber, wings swept back"),
        "VIGGEN" => ("Saab Viggen", "Canard delta fighter"),
        "Swift" => ("Swift", "Single-engine jet trainer"),
        "Meridian" => ("Meridian", "Twin-engine jet trainer"),
        _ => ("", ""),
    }
}

/// Labels and hints by `sim_start` index.
const START_NAMES: &[&str] = &["Airborne", "Runway", "Approach", "Mountains", "Runway · engine off"];
const START_HINTS: &[&str] = &[
    "350 m over the airfield at display speed.",
    "Lined up on the runway, engines idle: full throttle, rotate at 80 m/s.",
    "4 km out on final, on the glide path: land on the main runway.",
    "Low up the valley, heading for the Grand Teton.",
    "Lined up on the runway, engine shut down: press I to start it (about 12 s), then full throttle.",
];
/// How the start buttons are laid out: rows of `sim_start` indices.
const START_ROWS: &[&[usize]] = &[&[0, 2, 3], &[1, 4]];
/// A few lines about each aircraft, for the showroom.
fn aircraft_blurb(name: &str) -> &'static str {
    match name {
        "random" => "Leave it to chance: a different aircraft is rolled out of the hangar for every flight.",
        "A6" => "A subsonic, all-weather carrier bomber with side-by-side seats. Heavy and steady rather than nimble.",
        "ANGELS" => "The Hornet in display-team blue and gold, tuned for tight formation work and crisp rolls.",
        "AV8B" => "The jump jet: a small, thrust-vectoring attack aircraft. Slow for a jet, but light on its feet.",
        "EA6B" => "A stretched Intruder packed with jamming gear and four seats. Big, slow and very stable.",
        "F1" => "A compact twin-engine support fighter with short wings: quick in a straight line, wide in a turn.",
        "F117A" => "Faceted for stealth, not speed. Draggy and reluctant to turn; fly it gently and plan ahead.",
        "F14SPRD" => "A heavy twin-tail interceptor with its swing wings forward: plenty of lift for slow flight.",
        "F14SWBK" => "The Tomcat with its wings swept back for the dash: fast and stable, less eager to turn.",
        "F15" => "A big, powerful air-superiority fighter. Thrust to spare: it climbs like a rocket.",
        "F16" => "The light, agile fighter: a blended body, a bubble canopy and a quick roll. Easy to love.",
        "F18" => "A twin-engine carrier fighter with big leading-edge extensions: it keeps its nose up at slow speed.",
        "F86BLUE" => {
            "A classic swept-wing jet in display-team blue. Light and graceful, best below the speed of sound."
        }
        "MIG21" => "A slim delta interceptor: fast, simple and light, at its best going straight and level.",
        "MIG23SPD" => "A variable-sweep fighter with its wings spread for take-off, landing and slow turns.",
        "MIG23WBK" => "The MiG-23 swept back for speed: a dart at low level, wide in the turns.",
        "MRG2000" => "A tailless delta with fly-by-wire: a high roll rate and a big wing for hard turns.",
        "SU27" => "A long-range heavy fighter with a huge wing and twin engines: powerful and surprisingly agile.",
        "T2BLUE" => "A supersonic trainer in display-team colours, a small twin-engine jet with a quick roll.",
        "T400" => "A business-jet trainer for navigation and tanker crews: smooth, stable and forgiving.",
        "T4BLUE" => "A nimble subsonic trainer flown by a display team: light, tight-turning and easy to fly.",
        "THUNDER" => "The F-16 in display-team red, white and blue: agile and quick to roll.",
        "TU160SPD" => "A huge swing-wing bomber with its wings spread wide. Ponderous, but it climbs well when light.",
        "TU160WBK" => "The bomber swept back for its dash: very fast in a straight line, slow to change its mind.",
        "VIGGEN" => "A canard delta built to fly from roads: strong short-field manners and a fast dash.",
        "Swift" => "A single-engine jet trainer built for this simulator: light, honest and easy to fly.",
        "Meridian" => "A twin-engine jet trainer built for this simulator: smooth, stable and roomy.",
        _ => "",
    }
}

const WEATHER_NAMES: &[&str] = &["Dynamic", "Clear", "Scattered", "Overcast", "Rain", "Fog"];

impl Shell {
    /// The aircraft chosen on the open briefing (a `sim_aircraft` index).
    pub(crate) fn briefing_aircraft(&self) -> Option<usize> {
        self.briefing.as_ref().map(|o| o.get("sim_aircraft") as usize)
    }

    /// Open the briefing (from the main menu's FREE FLIGHT).
    pub(crate) fn open_briefing(&mut self, mut o: OptionsDialog) {
        o.tab = 0;
        o.scroll = ((o.get("sim_aircraft") as f32 - 4.0) * LIST_ROW).max(0.0);
        self.briefing = Some(o);
        self.briefing_keys.clear();
    }

    pub(super) fn draw_briefing(&mut self, ui: &mut Ui, e: &Engine, cmds: &mut Vec<String>) {
        let Some(mut o) = self.briefing.take() else { return };
        let (w, h) = ui.c.size();
        let showroom = e.gpu_mode();
        let n = AIRCRAFT_CHOICES.len();

        // keys: Up / Down pick, Tab switches pages, Enter flies
        let mut go = false;
        for vk in std::mem::take(&mut self.briefing_keys) {
            let cur = o.get("sim_aircraft") as usize;
            match vk {
                0x26 if o.tab == 0 => o.set("sim_aircraft", ((cur + n - 1) % n) as f64),
                0x28 if o.tab == 0 => o.set("sim_aircraft", ((cur + 1) % n) as f64),
                0x09 | 0x51 | 0x45 => o.tab = 1 - o.tab.min(1),
                0x0D => go = true,
                _ => {}
            }
        }

        // backdrop: the hangar (GPU), else a dark screen; shade the edges
        // so the text reads over it
        if showroom {
            ui.c.gradient_h(Rect::new(0.0, 0.0, 460.0, h), INK.with_alpha(215), INK.with_alpha(0));
            ui.c.gradient_h(
                Rect::new(w - 440.0, 0.0, 440.0, h),
                INK.with_alpha(0),
                INK.with_alpha(200),
            );
            ui.c.gradient_v(
                Rect::new(0.0, h - 150.0, w, 150.0),
                INK.with_alpha(0),
                INK.with_alpha(225),
            );
        } else {
            ui.c.fill(Rect::new(0.0, 0.0, w, h), INK.with_alpha(235));
        }

        // title and page tabs
        let x = 34.0;
        let top = 28.0;
        let tag = Rect::new(x, top, 104.0, 22.0);
        ui.c.fill(tag, ORANGE);
        ui.text_in(tag, 6.0, "飛行設定", Face::Mincho, 15.0, INK);
        ui.stripes(
            Rect::new(tag.right() + 6.0, top + 3.0, 60.0, 16.0),
            ORANGE.with_alpha(200),
        );
        let title = if o.tab == 0 { "SELECT AIRCRAFT" } else { "FLIGHT SETUP" };
        ui.c.text(x - 2.0, top + 24.0, title, Face::Display, 46.0, OFF_WHITE);
        let mut tx = x;
        let ty = top + 80.0;
        for (i, name) in ["AIRCRAFT", "FLIGHT"].iter().enumerate() {
            let tw = ui.c.measure(name, Face::Bold, 15.0);
            let r = Rect::new(tx - 4.0, ty - 2.0, tw + 8.0, 24.0);
            let (hover, clicked) = ui.interact(id("brief-tab").wrapping_add(i as u64), r);
            let on = o.tab == i;
            let col = if on {
                ORANGE
            } else if hover {
                OFF_WHITE
            } else {
                DULL_WHITE
            };
            ui.c.text(tx, ty, name, Face::Bold, 15.0, col);
            if on {
                ui.c.fill(Rect::new(tx, ty + 20.0, tw, 2.0), ORANGE);
            }
            if clicked {
                o.tab = i;
            }
            tx += tw + 22.0;
        }
        keycap(ui, tx - 6.0, ty - 1.0, "TAB");

        // the aircraft list
        let chosen = (o.get("sim_aircraft") as usize).min(n - 1);
        let list = Rect::new(x - 10.0, ty + 40.0, 330.0, (h - ty - 40.0 - 170.0).max(LIST_ROW * 4.0));
        let content = n as f32 * LIST_ROW;
        let max_scroll = (content - list.h).max(0.0);
        let p = ui.s.ptr;
        if list.contains(p.pos) && p.wheel != 0.0 {
            o.scroll += p.wheel * LIST_ROW * 2.0;
        }
        // keep the chosen row in view
        let row_y = chosen as f32 * LIST_ROW;
        if row_y < o.scroll {
            o.scroll = row_y;
        } else if row_y + LIST_ROW > o.scroll + list.h {
            o.scroll = row_y + LIST_ROW - list.h;
        }
        o.scroll = o.scroll.clamp(0.0, max_scroll);
        ui.c.vline(list.x, list.y, list.h, ORANGE.with_alpha(90));
        if max_scroll > 0.0 {
            let th = list.h * list.h / content;
            let ty = list.y + (list.h - th) * o.scroll / max_scroll;
            ui.c.fill(Rect::new(list.x - 1.0, ty, 3.0, th), ORANGE);
        }
        ui.c.set_clip(Some(list));
        for (i, name) in AIRCRAFT_CHOICES.iter().enumerate() {
            let y = list.y + i as f32 * LIST_ROW - o.scroll;
            if y + LIST_ROW < list.y || y > list.bottom() {
                continue;
            }
            let rr = Rect::new(list.x + 8.0, y, list.w - 8.0, LIST_ROW);
            let (hover, clicked) = if list.contains(p.pos) {
                ui.interact(id(name), rr)
            } else {
                (false, false)
            };
            let sel = i == chosen;
            if sel {
                let a = ui.s.anim(id("brief-sel"), true, 8.0);
                ui.c.gradient_h(rr, ORANGE.with_alpha((200.0 * a) as u8), ORANGE.with_alpha(0));
                ui.c.fill(Rect::new(list.x - 2.0, y + 3.0, 5.0, LIST_ROW - 6.0), WHITE);
            } else if hover {
                ui.c.gradient_h(rr, Rgba(255, 255, 255, 30), Rgba(255, 255, 255, 0));
            }
            let (title, _) = aircraft_label(name);
            let col = if sel {
                WHITE
            } else if hover {
                OFF_WHITE
            } else {
                DULL_WHITE
            };
            let lh = ui.c.line_height(Face::Bold, 18.0);
            let tw =
                ui.c.text(rr.x + 12.0, y + (LIST_ROW - lh) / 2.0, title, Face::Bold, 18.0, col);
            if let Some(tag) = variant(name) {
                let th = ui.c.line_height(Face::Mono, 12.0);
                let c = if sel { INK } else { ORANGE.with_alpha(200) };
                ui.c.text(rr.x + 22.0 + tw, y + (LIST_ROW - th) / 2.0, tag, Face::Mono, 12.0, c);
            }
            if clicked {
                o.set("sim_aircraft", i as f64);
            }
        }
        ui.c.set_clip(None);

        // the right-hand panel: the aircraft's data, or the flight setup
        let pw = 380.0f32.min(w * 0.42);
        let px = w - pw - 34.0;
        let (title, role) = aircraft_label(AIRCRAFT_CHOICES[chosen]);
        // (below the frame-rate overlays, which stay on top in the corner)
        let ptop = top.max(super::hud::corner_overlays_bottom(e, &self.overlay_off) + 14.0);
        if o.tab == 0 {
            draw_specs(
                ui,
                Rect::new(px, ptop, pw, (h - ptop - 170.0).max(200.0)),
                chosen,
                title,
                role,
            );
        } else {
            let st = (top + 24.0).max(ptop);
            draw_setup(ui, &mut o, Rect::new(px - 40.0, st, pw + 40.0, 392.0));
        }

        // the description, bottom left
        let blurb = aircraft_blurb(AIRCRAFT_CHOICES[chosen]);
        let bw = (w - pw - 140.0).clamp(300.0, 720.0);
        let mut by = h - 132.0;
        for line in wrap(ui, blurb, Face::Regular, 16.0, bw) {
            ui.c.text(x, by, &line, Face::Regular, 16.0, OFF_WHITE);
            by += 21.0;
        }

        // the key bar and FLY
        let ky = h - 44.0;
        ui.c.hline(x - 10.0, ky - 12.0, w - 2.0 * x + 20.0, ORANGE.with_alpha(110));
        let mut kx = x;
        for (k, label) in [
            ("ENTER", "FLY"),
            ("ESC", "BACK"),
            ("UP / DOWN", "AIRCRAFT"),
            ("TAB", "FLIGHT SETUP"),
        ] {
            let kw = keycap(ui, kx, ky + 2.0, k);
            kx += kw + 8.0;
            kx += ui.c.text(kx, ky + 3.0, label, Face::Bold, 14.0, OFF_WHITE) + 24.0;
        }
        let fly = Rect::new(w - 34.0 - 170.0, ky - 6.0, 170.0, 38.0);
        let back = Rect::new(fly.x - 12.0 - 100.0, ky, 100.0, 28.0);
        let mut close = ui.button(id("brief-back"), back, "Back", true);
        let (hover, clicked) = ui.interact(id("brief-fly"), fly);
        let t = ui.s.anim(id("brief-fly"), hover, 10.0);
        ui.c.fill(fly, ORANGE.lerp(WHITE, t * 0.25));
        ui.c.outline(fly, WHITE.with_alpha((120.0 + 135.0 * t) as u8));
        let tw = ui.c.measure("FLY", Face::Bold, 22.0);
        let fx = fly.x + (fly.w - tw - 22.0) / 2.0;
        let lh = ui.c.line_height(Face::Bold, 22.0);
        ui.c.text(fx, fly.y + (fly.h - lh) / 2.0, "FLY", Face::Bold, 22.0, INK);
        let (ax, ay) = (fx + tw + 10.0, fly.y + fly.h / 2.0);
        ui.c.fill_poly(&[(ax, ay - 7.0), (ax + 12.0, ay), (ax, ay + 7.0)], INK);
        if clicked || go {
            o.apply_commands(e, cmds);
            cmds.push("sim_mode flight".into());
            cmds.push("respawn".into());
            cmds.push("resume".into());
            self.started = true;
            self.hints_from = Some(f64::MIN);
            self.card_pending = false;
            close = true;
        }
        if !close {
            self.briefing = Some(o);
        }
    }
}

/// A tag telling apart aircraft listed under the same name.
fn variant(name: &str) -> Option<&'static str> {
    match name {
        "F14SPRD" | "MIG23SPD" | "TU160SPD" => Some("WINGS OUT"),
        "F14SWBK" | "MIG23WBK" | "TU160WBK" => Some("SWEPT"),
        "ANGELS" | "THUNDER" | "F86BLUE" | "T2BLUE" | "T4BLUE" => Some("DISPLAY"),
        _ => None,
    }
}

/// Height of a row in the aircraft list.
const LIST_ROW: f32 = 30.0;

/// Words of `text` in lines no wider than `width`.
fn wrap(ui: &mut Ui, text: &str, face: Face, size: f32, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let try_line = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && ui.c.measure(&try_line, face, size) > width {
            lines.push(std::mem::take(&mut line));
            line = word.to_string();
        } else {
            line = try_line;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The figures the spec bars compare, for every choice but "random":
/// top speed (thrust against parasite drag), roll rate, thrust to weight,
/// turn (g limit and pitch rate), and lift (low wing loading).
fn figures(choice: usize) -> [f64; 5] {
    let a = crate::engine::hangar::airframe_of(choice);
    let speed = libm::sqrt(2.0 * a.thrust / (1.225 * a.wing_area * a.cd0));
    [
        speed,
        a.roll_rate,
        a.thrust / (a.mass * 9.81),
        a.g_limit * a.pitch_rate,
        a.wing_area / a.mass,
    ]
}

fn draw_specs(ui: &mut Ui, r: Rect, chosen: usize, title: &str, role: &str) {
    let right = r.right();
    // name and role, right-aligned
    let tw = ui.c.measure(title, Face::Display, 44.0);
    ui.c.text(right - tw, r.y + 6.0, title, Face::Display, 44.0, WHITE);
    let rw = ui.c.measure(role, Face::Bold, 15.0);
    ui.c.text(right - rw, r.y + 58.0, role, Face::Bold, 15.0, ORANGE);
    let mut y = r.y + 100.0;
    if chosen == 0 {
        ui.c.text(r.x, y, "[ SPECIFICATIONS ]", Face::Mono, 13.0, DULL_WHITE);
        ui.c.text(r.x, y + 26.0, "Unknown until take-off.", Face::Regular, 15.0, OFF_WHITE);
        return;
    }
    ui.c.text(r.x, y, "[ SPECIFICATIONS ]", Face::Mono, 13.0, DULL_WHITE);
    y += 26.0;
    let all: Vec<[f64; 5]> = (1..AIRCRAFT_CHOICES.len()).map(figures).collect();
    let me = figures(chosen);
    let labels = ["SPEED", "ROLL", "CLIMB", "TURN", "LIFT"];
    let bx = r.x + 108.0;
    let bw = right - bx;
    for (k, label) in labels.iter().enumerate() {
        let lo = all.iter().map(|f| f[k]).fold(f64::MAX, f64::min);
        let hi = all.iter().map(|f| f[k]).fold(f64::MIN, f64::max);
        let v = if hi > lo { (me[k] - lo) / (hi - lo) } else { 1.0 };
        let v = (0.12 + 0.88 * v) as f32;
        ui.c.text(r.x, y, label, Face::Bold, 16.0, OFF_WHITE);
        let cells = 24;
        let cw = bw / cells as f32;
        for c in 0..cells {
            let on = (c as f32 + 0.5) / cells as f32 <= v;
            let col = if on { MINT } else { Rgba(255, 255, 255, 34) };
            ui.c.fill(Rect::new(bx + c as f32 * cw, y + 4.0, cw - 2.0, 12.0), col);
        }
        y += 30.0;
    }
    y += 10.0;
    ui.c.text(r.x, y, "[ DATA ]", Face::Mono, 13.0, DULL_WHITE);
    y += 26.0;
    let a = crate::engine::hangar::airframe_of(chosen);
    let rows = [
        ("LENGTH", format!("{:.0} m", a.size * 2.0)),
        ("WEIGHT", format!("{:.1} t", a.mass / 1000.0)),
        ("THRUST", format!("{:.0} kN", a.thrust / 1000.0)),
        ("THRUST / WEIGHT", format!("{:.2}", a.thrust / (a.mass * 9.81))),
        ("MAX LOAD", format!("{:.1} g", a.g_limit)),
        ("ROLL RATE", format!("{:.0}\u{b0}/s", a.roll_rate.to_degrees())),
    ];
    for (label, value) in rows {
        ui.c.text(r.x, y, label, Face::Bold, 15.0, OFF_WHITE);
        let vw = ui.c.measure(&value, Face::Mono, 16.0);
        ui.c.text(right - vw, y, &value, Face::Mono, 16.0, MINT);
        ui.c.hline(r.x, y + 22.0, r.w, Rgba(255, 255, 255, 24));
        y += 28.0;
    }
}

fn draw_setup(ui: &mut Ui, o: &mut OptionsDialog, r: Rect) {
    ui.c.fill(r, INK.with_alpha(170));
    ui.c.outline(r, ORANGE.with_alpha(150));
    let x = r.x + 16.0;
    let cw = r.w - 32.0;
    let mut y = r.y + 14.0;
    ui.c.text(x, y, "[ START POSITION ]", Face::Mono, 13.0, DULL_WHITE);
    y += 22.0;
    let start = (o.get("sim_start") as usize).min(START_POSITIONS.len() - 1);
    for (row, ids) in START_ROWS.iter().enumerate() {
        let names: Vec<&str> = ids.iter().map(|&i| START_NAMES[i]).collect();
        if let Some(k) = ui.segmented(
            id("brief-start").wrapping_add(row as u64 * 16),
            Rect::new(x, y, cw, 28.0),
            &names,
            ids.iter().position(|&i| i == start),
            true,
        ) {
            o.set("sim_start", ids[k] as f64);
        }
        y += 31.0;
    }
    y += 3.0;
    for line in wrap(ui, START_HINTS[start], Face::Regular, FONT_SMALL, cw) {
        ui.text(x, y, &line, FONT_SMALL, DULL_WHITE);
        y += 15.0;
    }
    y += 14.0;
    ui.c.text(x, y, "[ WEATHER ]", Face::Mono, 13.0, DULL_WHITE);
    y += 22.0;
    let weather = o.get("env_weather") as usize;
    let half = WEATHER_NAMES.len() / 2;
    for (row, names) in [&WEATHER_NAMES[..half], &WEATHER_NAMES[half..]].iter().enumerate() {
        let sel = weather.checked_sub(row * half).filter(|i| *i < names.len());
        if let Some(i) = ui.segmented(
            id("brief-wx").wrapping_add(row as u64 * 16),
            Rect::new(x, y, cw, 28.0),
            names,
            sel,
            true,
        ) {
            o.set("env_weather", (row * half + i) as f64);
        }
        y += 31.0;
    }
    y += 14.0;
    ui.c.text(x, y, "[ TIME OF DAY ]", Face::Mono, 13.0, DULL_WHITE);
    y += 22.0;
    let mut v = o.get("env_time");
    if ui.slider(
        id("brief-time"),
        Rect::new(x, y, cw - 70.0, 22.0),
        0.0,
        24.0,
        0.25,
        &mut v,
    ) {
        o.set("env_time", v);
    }
    let clock = format!("{:02}:{:02}", v as i32 % 24, (v.fract() * 60.0) as i32);
    ui.c.text(x + cw - 56.0, y + 1.0, &clock, Face::Mono, 17.0, MINT);
    y += 40.0;
    ui.c.text(x, y, "[ FLIGHT ]", Face::Mono, 13.0, DULL_WHITE);
    y += 24.0;
    check_row(
        ui,
        o,
        x,
        y,
        "Flight assist (gentle controls, self-levelling)",
        "sim_assist",
    );
    check_row(ui, o, x, y + 26.0, "Mountains around the airfield (GPU)", "sim_terrain");
}
