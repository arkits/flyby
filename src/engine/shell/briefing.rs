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

const START_NAMES: &[&str] = &["Airborne", "Runway", "Approach", "Mountains"];
const START_HINTS: &[&str] = &[
    "350 m over the airfield at display speed.",
    "Lined up on the runway, engines idle: full throttle, rotate at 80 m/s.",
    "4 km out on final, on the glide path: land on the main runway.",
    "Low up the valley, heading for the Grand Teton.",
];
const WEATHER_NAMES: &[&str] = &["Dynamic", "Clear", "Scattered", "Overcast", "Rain", "Fog"];

impl Shell {
    /// Open the briefing (from the main menu's FREE FLIGHT).
    pub(crate) fn open_briefing(&mut self, mut o: OptionsDialog) {
        // start with the chosen aircraft in view
        o.scroll = ((o.get("sim_aircraft") as f32 - 3.0) * BRIEF_ROW).max(0.0);
        self.briefing = Some(o);
    }

    pub(super) fn draw_briefing(&mut self, ui: &mut Ui, e: &Engine, cmds: &mut Vec<String>) {
        let Some(mut o) = self.briefing.take() else { return };
        let (w, h) = ui.c.size();
        ui.c.fill(Rect::new(0.0, 0.0, w, h), INK.with_alpha(215));
        let pw = (w - 32.0).min(900.0);
        let ph = (h - 32.0).min(560.0);
        let r = Rect::new(((w - pw) / 2.0).round(), ((h - ph) / 2.0).round(), pw, ph);
        ui.c.fill(r, PAGE_BG);
        ui.c.outline(r, ORANGE);

        // header
        let head = Rect::new(r.x, r.y, r.w, 40.0);
        ui.c.fill(head, ORANGE);
        let jw = ui.c.text(r.x + 14.0, r.y + 9.0, "飛行設定", Face::Mincho, 19.0, INK);
        ui.c.text(
            r.x + 28.0 + jw,
            r.y + 8.0,
            "FREE FLIGHT BRIEFING",
            Face::Bold,
            21.0,
            INK,
        );
        ui.stripes(Rect::new(r.right() - 160.0, r.y + 9.0, 144.0, 22.0), INK);

        let body = Rect::new(r.x + 18.0, head.bottom() + 16.0, r.w - 36.0, r.h - 40.0 - 16.0 - 64.0);
        let lw = (body.w * 0.4).round().clamp(220.0, 340.0);

        // aircraft list
        let lg = Rect::new(body.x, body.y, lw, body.h);
        group(ui, lg, "Aircraft");
        let list = Rect::new(lg.x + 10.0, lg.y + 22.0, lg.w - 20.0 - 16.0, lg.h - 32.0);
        ui.sunken(list, Rgba(20, 14, 14, 255));
        let inner = list.inset(1.0);
        let content = AIRCRAFT_CHOICES.len() as f32 * BRIEF_ROW;
        let p = ui.s.ptr;
        if inner.contains(p.pos) && p.wheel != 0.0 {
            o.scroll += p.wheel * BRIEF_ROW * 2.0;
        }
        ui.scrollbar(
            id("brief-sb"),
            Rect::new(list.right() + 2.0, list.y, 14.0, list.h),
            content,
            inner.h,
            &mut o.scroll,
        );
        let chosen = o.get("sim_aircraft") as usize;
        ui.c.set_clip(Some(inner));
        for (i, name) in AIRCRAFT_CHOICES.iter().enumerate() {
            let y = inner.y + i as f32 * BRIEF_ROW - o.scroll;
            if y + BRIEF_ROW < inner.y || y > inner.bottom() {
                continue;
            }
            let rr = Rect::new(inner.x, y, inner.w, BRIEF_ROW);
            let (hover, clicked) = if inner.contains(p.pos) {
                ui.interact(id(name), rr)
            } else {
                (false, false)
            };
            let sel = i == chosen;
            if sel {
                ui.c.fill(rr, SELECTION);
            } else if hover {
                ui.c.fill(rr, Rgba(255, 255, 255, 16));
            }
            let (title, sub) = aircraft_label(name);
            let (tc, sc) = if sel { (INK, INK) } else { (OFF_WHITE, DULL_WHITE) };
            ui.c.text(rr.x + 10.0, rr.y + 3.0, title, Face::Bold, 15.0, tc);
            ui.c.text(rr.x + 10.0, rr.y + 20.0, sub, Face::Regular, 11.5, sc);
            if clicked {
                o.set("sim_aircraft", i as f64);
            }
        }
        ui.c.set_clip(None);

        // the settings column
        let cx = body.x + lw + 18.0;
        let cw = body.right() - cx;
        let mut y = body.y;

        let g = Rect::new(cx, y, cw, 86.0);
        group(ui, g, "Start position");
        let start = (o.get("sim_start") as usize).min(START_POSITIONS.len() - 1);
        if let Some(i) = ui.segmented(
            id("brief-start"),
            Rect::new(g.x + 14.0, g.y + 24.0, g.w - 28.0, 28.0),
            START_NAMES,
            Some(start),
            true,
        ) {
            o.set("sim_start", i as f64);
        }
        ui.text(g.x + 14.0, g.y + 60.0, START_HINTS[start], FONT_SMALL, DULL_WHITE);
        y = g.bottom() + 12.0;

        let g = Rect::new(cx, y, cw, 104.0);
        group(ui, g, "Weather and time");
        let weather = o.get("env_weather") as usize;
        if let Some(i) = ui.segmented(
            id("brief-wx"),
            Rect::new(g.x + 14.0, g.y + 24.0, g.w - 28.0, 28.0),
            WEATHER_NAMES,
            Some(weather),
            true,
        ) {
            o.set("env_weather", i as f64);
        }
        let ir = Rect::new(g.x + 14.0, g.y, g.w - 28.0, 24.0);
        slider_row(
            ui,
            &mut o,
            ir,
            g.y + 64.0,
            "Time of day",
            "env_time",
            0.0,
            24.0,
            0.25,
            &|v| format!("{:02}:{:02}", v as i32 % 24, (v.fract() * 60.0) as i32),
        );
        y = g.bottom() + 12.0;

        let g = Rect::new(cx, y, cw, 88.0);
        group(ui, g, "Flight");
        check_row(
            ui,
            &mut o,
            g.x + 14.0,
            g.y + 26.0,
            "Flight assist (gentle controls, self-levelling wings)",
            "sim_assist",
        );
        check_row(
            ui,
            &mut o,
            g.x + 14.0,
            g.y + 54.0,
            "Mountains around the airfield (GPU renderer)",
            "sim_terrain",
        );
        y = g.bottom() + 14.0;

        // the chosen aircraft, large
        let (title, sub) = aircraft_label(AIRCRAFT_CHOICES[chosen.min(AIRCRAFT_CHOICES.len() - 1)]);
        if y + 60.0 < body.bottom() {
            ui.c.text(cx, y, title, Face::Display, 44.0, OFF_WHITE);
            ui.c.text(cx + 2.0, y + 46.0, sub, Face::Bold, 14.0, ORANGE);
        }

        // footer
        let fy = r.bottom() - 52.0;
        ui.c.hline(r.x + 18.0, fy - 10.0, r.w - 36.0, ORANGE.with_alpha(120));
        ui.c.text(
            r.x + 18.0,
            fy + 12.0,
            "ENTER  FLY      ESC  BACK",
            Face::Mono,
            14.0,
            DULL_WHITE,
        );
        let fly = Rect::new(r.right() - 18.0 - 160.0, fy, 160.0, 38.0);
        let back = Rect::new(fly.x - 12.0 - 110.0, fy + 6.0, 110.0, 28.0);
        let mut close = ui.button(id("brief-back"), back, "Back", true);
        let (hover, clicked) = ui.interact(id("brief-fly"), fly);
        let t = ui.s.anim(id("brief-fly"), hover, 10.0);
        ui.c.fill(fly, ORANGE.lerp(WHITE, t * 0.25));
        ui.c.outline(fly, WHITE.with_alpha((120.0 + 135.0 * t) as u8));
        let tw = ui.c.measure("FLY", Face::Bold, 22.0);
        let tx = fly.x + (fly.w - tw - 22.0) / 2.0;
        let lh = ui.c.line_height(Face::Bold, 22.0);
        ui.c.text(tx, fly.y + (fly.h - lh) / 2.0, "FLY", Face::Bold, 22.0, INK);
        let (ax, ay) = (tx + tw + 10.0, fly.y + fly.h / 2.0);
        ui.c.fill_poly(&[(ax, ay - 7.0), (ax + 12.0, ay), (ax, ay + 7.0)], INK);
        if clicked || std::mem::take(&mut self.briefing_go) {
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

/// Height of a row in the aircraft list.
pub(super) const BRIEF_ROW: f32 = 38.0;
